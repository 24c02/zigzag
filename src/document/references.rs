//! Opaque SVG image sources. Core never decodes images; the Studio
//! renderer decodes `source` lazily. Placement and inherited presentation
//! remain on ordinary SVG elements in `Document::xml`.
use anyhow::{Context, Result, bail};
use std::sync::Arc;

const SLOT: &str = "data-zigzag-source-slot";
pub const MARKER: &str = "data-zigzag-reference";

#[derive(Clone, Debug)]
pub struct ReferenceSource {
    /// Original href, shared across undo snapshots; never fetched or decoded.
    pub source: Arc<str>,
    /// Whether the URI declares a supported embedded raster format. This is
    /// not image validation; decoding belongs to Studio.
    pub embedded_raster: bool,
}

fn image(n: roxmltree::Node<'_, '_>) -> bool {
    n.is_element() && matches!(n.tag_name().name(), "image" | "feImage")
}

/// Remove all image elements, including unsupported/external images. Invalid
/// XML is an error: callers must not fall back to uploading the original.
pub fn reference_free_svg(xml: &str) -> Result<String> {
    let doc = roxmltree::Document::parse(xml).context("sanitizing SVG images")?;
    let ranges = doc
        .descendants()
        .filter(|n| image(*n))
        .filter(|n| !n.ancestors().skip(1).any(image))
        .map(|n| (n.range(), String::new()))
        .collect();
    Ok(super::apply_edits(xml, ranges))
}

pub(super) fn extract(xml: &str) -> Result<(String, Arc<[ReferenceSource]>)> {
    if !xml.contains("image") && !xml.contains("feImage") {
        return Ok((xml.to_owned(), Arc::from([])));
    }
    let doc = roxmltree::Document::parse(xml).context("reading SVG image sources")?;
    let mut sources = Vec::new();
    let mut edits = Vec::new();
    for n in doc.descendants().filter(|n| image(*n)) {
        // Private slots from an untrusted input cannot address our storage.
        if let Some(a) = n.attribute_node(SLOT) {
            edits.push((a.range(), String::new()));
        }
        let hrefs: Vec<_> = n.attributes().filter(|a| a.name() == "href").collect();
        let source = n
            .attribute("href")
            .or_else(|| n.attribute(("http://www.w3.org/1999/xlink", "href")));
        if let Some(source) = source {
            let embedded_raster = ["png", "jpeg", "gif", "webp"]
                .iter()
                .any(|kind| source.starts_with(&format!("data:image/{kind};base64,")));
            let slot = sources.len();
            sources.push(ReferenceSource {
                source: Arc::from(source),
                embedded_raster,
            });
            for (i, a) in hrefs.iter().enumerate() {
                edits.push((
                    a.range(),
                    if i == 0 {
                        format!("{SLOT}=\"{slot}\"")
                    } else {
                        String::new()
                    },
                ));
            }
        }
    }
    Ok((super::apply_edits(xml, edits), sources.into()))
}

pub(super) fn source_for_id<'a>(
    xml: &str,
    sources: &'a [ReferenceSource],
    id: &str,
) -> Result<Option<&'a ReferenceSource>> {
    let doc = roxmltree::Document::parse(xml).context("reading SVG image")?;
    Ok(doc
        .descendants()
        .find(|n| image(*n) && n.attribute("id") == Some(id))
        .and_then(|n| n.attribute(SLOT))
        .and_then(|s| s.parse::<usize>().ok())
        .and_then(|i| sources.get(i)))
}

pub(super) fn restore(xml: &str, sources: &[ReferenceSource]) -> Result<String> {
    let doc = roxmltree::Document::parse(xml).context("saving SVG image sources")?;
    let mut edits = Vec::new();
    for n in doc.descendants().filter(|n| image(*n)) {
        let Some(slot) = n.attribute_node(SLOT) else {
            continue;
        };
        let source = slot
            .value()
            .parse::<usize>()
            .ok()
            .and_then(|i| sources.get(i));
        let Some(source) = source else {
            bail!("missing SVG image source")
        };
        let marker = if source.embedded_raster && n.attribute(MARKER).is_none() {
            format!(" {MARKER}=\"true\"")
        } else {
            String::new()
        };
        edits.push((
            slot.range(),
            format!("href=\"{}\"{marker}", super::xml_escape(&source.source)),
        ));
    }
    Ok(super::apply_edits(xml, edits))
}

/// An image viewport in design coordinates. Sources stay shared and opaque.
#[derive(Clone, Debug)]
pub struct ImagePlacement {
    pub id: String,
    pub label: Option<String>,
    pub parent_start: usize,
    pub source: ReferenceSource,
    pub corners: [crate::geom::P; 4],
    pub viewport: [f64; 2],
    pub hidden: bool,
    pub locked: bool,
    pub opacity: f32,
    pub aspect: String,
}

impl ImagePlacement {
    pub fn bounds(&self) -> crate::geom::Bounds {
        let mut b = crate::geom::Bounds::empty();
        for p in self.corners {
            b.add(p);
        }
        b
    }
}

fn length(value: &str, viewport: f64) -> Option<f64> {
    use svgtypes::LengthUnit as U;
    let l = value.parse::<svgtypes::Length>().ok()?;
    Some(
        l.number
            * match l.unit {
                U::None | U::Px => 1.,
                U::In => 96.,
                U::Cm => 96. / 2.54,
                U::Mm => 96. / 25.4,
                U::Pt => 96. / 72.,
                U::Pc => 16.,
                U::Percent => viewport / 100.,
                U::Em | U::Ex => return None,
            },
    )
}

impl super::Document {
    /// Image geometry uses the SVG coordinate system, never stitch shapes.
    pub fn images(&self) -> Result<Vec<ImagePlacement>> {
        use crate::geom::{affine_apply, affine_mul, translation};
        if self.references.is_empty() {
            return Ok(Vec::new());
        }
        let doc = roxmltree::Document::parse(&self.xml)?;
        let root = affine_mul(
            translation(-self.offset),
            affine_mul(
                [
                    crate::svg::PX_TO_UNITS,
                    0.,
                    0.,
                    crate::svg::PX_TO_UNITS,
                    0.,
                    0.,
                ],
                self.root_transform()?,
            ),
        );
        let root_node = doc.root_element();
        let view_box: Vec<f64> = root_node
            .attribute("viewBox")
            .unwrap_or("")
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter_map(|v| v.parse().ok())
            .collect();
        let viewport = if view_box.len() == 4 {
            [view_box[2], view_box[3]]
        } else {
            [
                root_node
                    .attribute("width")
                    .and_then(|v| length(v, 300.))
                    .unwrap_or(300.),
                root_node
                    .attribute("height")
                    .and_then(|v| length(v, 150.))
                    .unwrap_or(150.),
            ]
        };
        let mut out = Vec::new();
        for n in doc.descendants().filter(|n| n.has_tag_name("image")) {
            if n.ancestors()
                .any(|a| a.is_element() && super::NON_RENDERED.contains(&a.tag_name().name()))
            {
                continue;
            }
            let Some(source) = n
                .attribute(SLOT)
                .and_then(|v| v.parse::<usize>().ok())
                .and_then(|i| self.references.get(i))
            else {
                continue;
            };
            let Some(id) = n.attribute("id") else {
                continue;
            };
            let number = |key, default| {
                n.attribute(key)
                    .and_then(|v| length(v, viewport[usize::from(matches!(key, "y" | "height"))]))
                    .unwrap_or(default)
            };
            let (x, y, w, h) = (
                number("x", 0.),
                number("y", 0.),
                number("width", 0.),
                number("height", 0.),
            );
            if ![x, y, w, h].iter().all(|v| v.is_finite()) || w <= 0. || h <= 0. {
                continue;
            }
            let mut m = root;
            let mut display_none = false;
            let mut hidden = false;
            let mut locked = false;
            let mut opacity = 1.;
            let chain: Vec<_> = n.ancestors().filter(|n| n.is_element()).collect();
            for (k, a) in chain.into_iter().rev().enumerate() {
                if k != 0 {
                    if let Some(t) = a.attribute("transform") {
                        m = affine_mul(m, super::edit::parse_transform(t));
                    }
                }
                let presentation = |key| {
                    a.attribute("style")
                        .and_then(|style| {
                            style
                                .split(';')
                                .filter_map(|s| s.split_once(':'))
                                .filter(|(k, _)| k.trim() == key)
                                .last()
                                .map(|(_, v)| v.trim())
                        })
                        .or_else(|| a.attribute(key))
                };
                display_none |= presentation("display") == Some("none");
                if let Some(v) = presentation("visibility") {
                    hidden = matches!(v, "hidden" | "collapse");
                }
                if let Some(v) = a.attribute("data-locked") {
                    locked = v == "true";
                }
                opacity *= presentation("opacity")
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .unwrap_or(1.)
                    .clamp(0., 1.);
            }
            out.push(ImagePlacement {
                id: id.into(),
                label: n
                    .attribute("data-name")
                    .or_else(|| {
                        n.attribute(("http://www.inkscape.org/namespaces/inkscape", "label"))
                    })
                    .or_else(|| (!id.starts_with("tl-")).then_some(id))
                    .map(str::to_owned),
                parent_start: n.parent_element().map_or(0, |p| p.range().start),
                source: source.clone(),
                corners: [
                    crate::geom::P::new(x, y),
                    crate::geom::P::new(x + w, y),
                    crate::geom::P::new(x + w, y + h),
                    crate::geom::P::new(x, y + h),
                ]
                .map(|p| affine_apply(m, p)),
                viewport: [w, h],
                hidden: hidden || display_none,
                locked,
                opacity,
                aspect: n
                    .attribute("preserveAspectRatio")
                    .unwrap_or("xMidYMid meet")
                    .into(),
            });
        }
        Ok(out)
    }

    pub fn add_reference(&mut self, source: Arc<str>, width: f64, height: f64) -> Result<String> {
        if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
            bail!("invalid image viewport")
        }
        self.sync()?;
        let slot = self.references.len();
        let mut sources = self.references.to_vec();
        sources.push(ReferenceSource {
            source,
            embedded_raster: true,
        });
        self.next_group += 1;
        let id = format!("tl-{}", self.next_group);
        let root = self.root_transform()?;
        let inv =
            crate::geom::affine_inv(root).context("image placement needs an invertible root")?;
        let units = crate::svg::PX_TO_UNITS;
        let m = crate::geom::affine_mul(
            inv,
            [
                1. / units,
                0.,
                0.,
                1. / units,
                self.offset.x / units,
                self.offset.y / units,
            ],
        );
        let tag = format!(
            r#"<image id="{id}" {SLOT}="{slot}" {MARKER}="true" x="{}" y="{}" width="{width}" height="{height}" transform="{}"/>"#,
            -width / 2.,
            -height / 2.,
            super::edit::fmt_matrix(m)
        );
        let xml = roxmltree::Document::parse(&self.xml)?;
        let root = xml.root_element();
        let end = root.range().end;
        // Imported references are backdrops in SVG editors as well as Studio.
        let at = root
            .children()
            .find(|n| {
                n.is_element()
                    && !matches!(
                        n.tag_name().name(),
                        "defs" | "title" | "desc" | "metadata" | "image"
                    )
            })
            .map(|n| n.range().start)
            .or_else(|| self.xml[..end].rfind("</"))
            .context("SVG closing tag")?;
        self.xml.insert_str(at, &tag);
        self.references = sources.into();
        self.rev = super::next_rev();
        Ok(id)
    }

    pub fn transform_images(&mut self, ids: &[String], m: crate::geom::Affine) -> Result<()> {
        use crate::geom::{affine_inv, affine_mul, translation};
        if !m.iter().all(|v| v.is_finite()) || affine_inv(m).is_none() {
            bail!("that would flatten the object to nothing")
        }
        let root = affine_mul(
            translation(-self.offset),
            affine_mul(
                [
                    crate::svg::PX_TO_UNITS,
                    0.,
                    0.,
                    crate::svg::PX_TO_UNITS,
                    0.,
                    0.,
                ],
                self.root_transform()?,
            ),
        );
        self.edit_images(ids, |n| {
            let mut parent = root;
            let chain: Vec<_> = n.ancestors().skip(1).filter(|n| n.is_element()).collect();
            for a in chain.into_iter().rev().skip(1) {
                parent = affine_mul(
                    parent,
                    a.attribute("transform")
                        .map(super::edit::parse_transform)
                        .unwrap_or(crate::geom::IDENTITY),
                );
            }
            let old = n
                .attribute("transform")
                .map(super::edit::parse_transform)
                .unwrap_or(crate::geom::IDENTITY);
            let inv = affine_inv(parent).context("image parent isn't invertible")?;
            Ok(Some((
                "transform",
                super::edit::fmt_matrix(affine_mul(inv, affine_mul(m, affine_mul(parent, old)))),
            )))
        })
    }

    pub fn image_flag(&mut self, ids: &[String], lock: bool, on: bool) -> Result<()> {
        self.edit_images(ids, |n| {
            if lock {
                return Ok(Some(("data-locked", on.to_string())));
            }
            let mut style = n
                .attribute("style")
                .unwrap_or("")
                .split(';')
                .filter(|s| {
                    let key = s.split(':').next().unwrap_or("").trim();
                    !s.trim().is_empty() && key != "visibility" && (on || key != "display")
                })
                .collect::<Vec<_>>()
                .join(";");
            style.push_str(if on {
                ";visibility:hidden"
            } else {
                ";display:inline;visibility:visible"
            });
            Ok(Some(("style", style)))
        })
    }

    /// Change stacking order among sibling images, without moving vector
    /// artwork, changing parent transforms, or copying raster bytes.
    pub fn reorder_image(&mut self, moving: &str, target: &str, above: bool) -> Result<bool> {
        if moving == target {
            return Ok(false);
        }
        self.sync()?;
        let doc = roxmltree::Document::parse(&self.xml)?;
        let find = |id: &str| {
            doc.descendants()
                .find(|n| n.has_tag_name("image") && n.attribute("id") == Some(id))
        };
        let Some(from) = find(moving) else {
            return Ok(false);
        };
        let Some(to) = find(target) else {
            return Ok(false);
        };
        let Some(parent) = from.parent_element() else {
            return Ok(false);
        };
        if to.parent_element() != Some(parent) {
            return Ok(false);
        }
        let nodes: Vec<_> = parent
            .children()
            .filter(|n| n.has_tag_name("image"))
            .collect();
        let mut order: Vec<_> = (0..nodes.len()).collect();
        let i = nodes.iter().position(|n| *n == from).unwrap();
        let j = nodes.iter().position(|n| *n == to).unwrap();
        order.remove(i);
        let at = order.iter().position(|&k| k == j).unwrap() + usize::from(above);
        order.insert(at, i);
        if order.iter().copied().eq(0..nodes.len()) {
            return Ok(false);
        }
        let edits = nodes
            .iter()
            .zip(order)
            .map(|(n, k)| (n.range(), self.xml[nodes[k].range()].to_owned()))
            .collect();
        self.xml = super::apply_edits(&self.xml, edits);
        self.rev = super::next_rev();
        Ok(true)
    }

    pub fn delete_images(&mut self, ids: &[String]) -> Result<()> {
        self.edit_images(ids, |_| Ok(None))?;
        // Only the undo snapshots that still contain a removed image should
        // retain its source. Remap the live slots without copying image bytes.
        let doc = roxmltree::Document::parse(&self.xml)?;
        let mut remap = std::collections::HashMap::new();
        let mut sources = Vec::new();
        let mut edits = Vec::new();
        for n in doc.descendants().filter(|n| image(*n)) {
            let Some(slot) = n.attribute_node(SLOT) else {
                continue;
            };
            let old = slot.value().parse::<usize>()?;
            let source = self
                .references
                .get(old)
                .context("missing SVG image source")?;
            let next = *remap.entry(old).or_insert_with(|| {
                let next = sources.len();
                sources.push(source.clone());
                next
            });
            if next != old {
                edits.push((slot.range_value(), next.to_string()));
            }
        }
        self.xml = super::apply_edits(&self.xml, edits);
        self.references = sources.into();
        Ok(())
    }

    fn edit_images(
        &mut self,
        ids: &[String],
        mut f: impl FnMut(roxmltree::Node<'_, '_>) -> Result<Option<(&'static str, String)>>,
    ) -> Result<()> {
        self.sync()?;
        let doc = roxmltree::Document::parse(&self.xml)?;
        let mut edits = Vec::new();
        for n in doc.descendants().filter(|n| {
            n.has_tag_name("image")
                && n.attribute("id")
                    .is_some_and(|id| ids.iter().any(|i| i == id))
        }) {
            match f(n)? {
                None => edits.push((n.range(), String::new())),
                Some((key, value)) => {
                    let attr = format!("{key}=\"{}\"", super::xml_escape(&value));
                    if let Some(a) = n.attribute_node(key) {
                        edits.push((a.range(), attr));
                    } else {
                        let at = n.range().start
                            + self.xml[n.range()].find(char::is_whitespace).unwrap_or(6);
                        edits.push((at..at, format!(" {attr}")));
                    }
                }
            }
        }
        self.xml = super::apply_edits(&self.xml, edits);
        self.rev = super::next_rev();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;

    // Intentionally invalid image bytes: the document must not try to decode.
    const URI: &str = "data:image/png;base64,NOT_IMAGE_BYTES";
    fn svg(href: &str) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="200" height="100" viewBox="-20 10 100 50"><g transform="translate(7 9) rotate(15)" opacity="0.6" visibility="hidden" inkscape:groupmode="layer" data-locked="true"><image id="photo" x="-4" y="12" width="30" height="18" transform="scale(2 3)" opacity="0.4" preserveAspectRatio="xMaxYMin slice" xlink:href="{href}"/></g><path id="art" d="M0 0H10V10H0Z" fill="red"/></svg>"#
        )
    }

    #[test]
    fn reference_image_reorder_preserves_geometry_sources_and_artwork() {
        let mut d = Document::from_svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path id="art" d="M0 0H10V10H0Z" fill="red"/></svg>"#, "art", None).unwrap();
        let a = d.add_reference(Arc::from(URI), 200., 100.).unwrap();
        let b = d
            .add_reference(Arc::from("data:image/png;base64,OTHER"), 50., 100.)
            .unwrap();
        let before = d.images().unwrap();
        let src = d.references.clone();
        let artwork = d.to_svg_without_references().unwrap();
        assert!(d.reorder_image(&a, &b, true).unwrap());
        let after = d.images().unwrap();
        assert_eq!(
            after.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            vec![b.as_str(), a.as_str()]
        );
        assert_eq!(after[1].corners, before[0].corners);
        assert_eq!(after[0].corners, before[1].corners);
        assert!(Arc::ptr_eq(&src, &d.references));
        assert_eq!(d.to_svg_without_references().unwrap(), artwork);
        assert!(!d.reorder_image(&a, &b, true).unwrap());
        let saved = d.to_svg().unwrap();
        let reopened = Document::from_svg(&saved, "art", None).unwrap();
        assert_eq!(
            reopened
                .images()
                .unwrap()
                .into_iter()
                .map(|i| i.id)
                .collect::<Vec<_>>(),
            vec![b, a]
        );
    }

    #[test]
    fn reference_images_placement_roundtrip_without_stitches_or_decoding() {
        use crate::geom::{P, scale_about, translation};
        let mut d = Document::empty();
        let id = d.add_reference(Arc::from(URI), 200., 100.).unwrap();
        let original = d.images().unwrap()[0].clone();
        assert!(original.bounds().center().len() < 0.001);
        d.transform_images(&[id.clone()], translation(P::new(40., 20.)))
            .unwrap();
        d.transform_images(&[id.clone()], scale_about(P::new(40., 20.), 2., 3.))
            .unwrap();
        let image = d.images().unwrap()[0].clone();
        assert!((image.bounds().width() - 400.).abs() < 0.001);
        assert!((image.bounds().height() - 300.).abs() < 0.001);
        assert_eq!(image.viewport, [200., 100.]);
        assert!(Arc::ptr_eq(&original.source.source, &image.source.source));
        d.image_flag(&[id.clone()], false, true).unwrap();
        d.image_flag(&[id.clone()], true, true).unwrap();
        let saved = d.to_svg().unwrap();
        let reopened = Document::from_svg(&saved, "test", None).unwrap();
        let restored = &reopened.images().unwrap()[0];
        assert!(restored.hidden && restored.locked);
        assert!((restored.bounds().width() - 400.).abs() < 0.001);
        assert!(
            (restored.bounds().center() - image.bounds().center()).len() < 0.001,
            "reopening preserves the reference position on the native hoop"
        );
        assert!(reopened.shapes.is_empty() && reopened.plan().blocks.is_empty());
        assert!(saved.contains(URI) && !d.xml.contains(URI));
        assert!(!d.to_svg_without_references().unwrap().contains("<image"));
        let mut reopened = reopened;
        let next = reopened.add_reference(Arc::from(URI), 10., 10.).unwrap();
        assert_ne!(
            next, id,
            "opening and importing again must not duplicate element ids"
        );
        let before = d.xml.clone();
        assert!(d.transform_images(&[id], [0.; 6]).is_err());
        assert_eq!(d.xml, before);
    }

    #[test]
    fn deleting_reference_releases_only_its_live_source_and_preserves_undo() {
        let mut d = Document::empty();
        let a = d.add_reference(Arc::from(URI), 20., 10.).unwrap();
        let b = d
            .add_reference(Arc::from("data:image/png;base64,OTHER"), 20., 10.)
            .unwrap();
        let snapshot = d.clone();
        d.delete_images(&[a]).unwrap();
        assert_eq!(d.references.len(), 1);
        assert_eq!(snapshot.references.len(), 2);
        assert_eq!(
            &*d.reference_source(&b).unwrap().unwrap().source,
            "data:image/png;base64,OTHER"
        );
        assert!(Arc::ptr_eq(
            &d.references[0].source,
            &snapshot.references[1].source
        ));
        assert!(!d.to_svg().unwrap().contains(URI));
        d.delete_images(&[b]).unwrap();
        assert!(d.references.is_empty());
        assert!(d.images().unwrap().is_empty());
    }

    #[test]
    fn imported_reference_is_below_existing_artwork_in_saved_svg() {
        let mut d = Document::from_svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect id="art" width="10" height="10"/></svg>"#, "art", None).unwrap();
        d.add_reference(Arc::from(URI), 20., 10.).unwrap();
        let saved = d.to_svg().unwrap();
        assert!(saved.find("<image").unwrap() < saved.find("<rect").unwrap());
    }

    #[test]
    fn opaque_sources_roundtrip_with_placement_and_shared_storage() {
        let input = svg(URI);
        let mut d = Document::from_svg(&input, "test", None).unwrap();
        assert!(!d.xml.contains(URI));
        assert_eq!(d.references.len(), 1);
        assert_eq!(&*d.reference_source("photo").unwrap().unwrap().source, URI);
        assert!(d.references[0].embedded_raster);
        assert_eq!(&*d.references[0].source, URI);
        let snapshot = d.clone();
        assert!(Arc::ptr_eq(&snapshot.references, &d.references));
        assert_eq!(d.shapes.len(), 1);
        d.shapes[0].params.angle = Some(27.0);
        d.sync().unwrap();
        assert!(Arc::ptr_eq(&snapshot.references, &d.references));
        assert!(!d.xml.contains(URI));
        let saved = d.to_svg().unwrap();
        assert!(!saved.contains(SLOT));
        let before = roxmltree::Document::parse(&input).unwrap();
        let after = roxmltree::Document::parse(&saved).unwrap();
        fn find<'a, 'input>(doc: &'a roxmltree::Document<'input>) -> roxmltree::Node<'a, 'input> {
            doc.descendants()
                .find(|n| n.attribute("id") == Some("photo"))
                .unwrap()
        }
        let (a, b) = (find(&before), find(&after));
        for key in [
            "x",
            "y",
            "width",
            "height",
            "transform",
            "opacity",
            "preserveAspectRatio",
        ] {
            assert_eq!(a.attribute(key), b.attribute(key), "{key}");
        }
        for key in ["transform", "opacity", "visibility", "data-locked"] {
            assert_eq!(
                a.parent_element().unwrap().attribute(key),
                b.parent_element().unwrap().attribute(key)
            );
        }
        assert_eq!(b.attribute(MARKER), Some("true"));
        let reopened = Document::from_svg(&saved, "test", None).unwrap();
        assert_eq!(&*reopened.references[0].source, URI);
        assert_eq!(reopened.to_svg().unwrap(), saved);
    }

    #[test]
    fn images_never_contribute_to_a_stitch_plan_or_usvg_tree() {
        let input = svg(URI);
        let clean = reference_free_svg(&input).unwrap();
        let a = Document::from_svg(&input, "test", None).unwrap();
        let b = Document::from_svg(&clean, "test", None).unwrap();
        let plan =
            |d: &Document| crate::formats::plan::write(&d.plan(), &d.settings.export_options());
        assert_eq!(plan(&a), plan(&b));
        assert!(
            crate::svg::parse_tree(input.as_bytes())
                .unwrap()
                .node_by_id("photo")
                .is_none()
        );
        let image_only = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><image width="100" height="100" href="{URI}"/></svg>"#
        );
        let d = Document::from_svg(&image_only, "test", None).unwrap();
        assert!(d.shapes.is_empty());
        assert!(d.plan().blocks.is_empty());
        assert!(d.to_svg().unwrap().contains(URI));
    }

    #[test]
    fn all_image_sources_are_private_including_unsupported_and_external() {
        for source in [
            URI,
            "data:image/svg+xml;base64,SECRET_VECTOR",
            "https://example.invalid/private.png",
            "file:///private/photo.jpg",
            "relative.png",
        ] {
            let input = svg(source);
            let d = Document::from_svg(&input, "test", None).unwrap();
            assert!(!d.xml.contains(source));
            assert!(d.to_svg().unwrap().contains(source));
            let safe = d.to_svg_without_references().unwrap();
            assert!(!safe.contains(source));
            assert!(!safe.contains("<image"));
            assert!(!safe.contains(SLOT));
            assert_eq!(reference_free_svg(&safe).unwrap(), safe);
            let raw_safe = reference_free_svg(&input).unwrap();
            assert!(!raw_safe.contains(source));
            assert!(raw_safe.contains("id=\"art\""));
        }
        assert!(reference_free_svg("<svg><image href='secret'").is_err());
        let nested = r#"<svg><image href="secret"><image href="nested"/></image><filter><feImage href="other"/></filter></svg>"#;
        assert_eq!(
            reference_free_svg(nested).unwrap(),
            "<svg><filter></filter></svg>"
        );
    }

    #[test]
    fn placing_mixed_svg_keeps_vector_artwork_without_importing_reference_sources() {
        let mut d = Document::empty();
        let added = d
            .add_svg(&svg(URI), crate::document::Placement::default())
            .unwrap();
        assert!(!added.is_empty());
        assert!(d.references.is_empty());
        assert!(!d.to_svg().unwrap().contains(URI));
    }

    #[test]
    fn local_save_restores_sources_but_never_live_xml_and_slots_are_untrusted() {
        let mut d = Document::from_svg(&svg(URI), "test", None).unwrap();
        let path =
            std::env::temp_dir().join(format!("zigzag-reference-{}.svg", std::process::id()));
        d.save(Some(&path)).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(saved.contains(URI));
        assert!(!saved.contains(SLOT));
        assert!(!d.xml.contains(URI));
        let spoof = format!(r#"<svg><image {SLOT}="999" href="{URI}"/></svg>"#);
        let d = Document::from_svg(&spoof, "test", None).unwrap();
        assert!(d.to_svg().unwrap().contains(URI));
        assert!(!d.xml.contains("999"));
    }
}
