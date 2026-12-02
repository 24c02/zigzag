//! Opaque SVG image sources. Core never decodes images; the Studio
//! renderer decodes `source` lazily. Placement and inherited presentation
//! remain on ordinary SVG elements in `Document::xml`.
use anyhow::{Context, Result, bail};
use std::sync::Arc;

const SLOT: &str = "data-zigzag-source-slot";
/// How strongly ZigZag draws an image, once that's been set (0 to 1): its
/// own setting, not the SVG's `opacity`, which other editors draw it by.
const SHOWN: &str = "data-reference-opacity";
/// How strongly one is drawn till then, of its own opacity: a backdrop,
/// for the stitches to stand out from.
const DIMMED: f32 = 0.35;
const RECOVERY_OFFSET: &str = "data-zigzag-session-offset";
const RECOVERY_SOURCE: &str = "zigzag-session:";

#[derive(Clone, Debug)]
pub struct ReferenceSource {
    key: String,
    /// Original href, shared across undo snapshots; never fetched or decoded.
    pub source: Arc<str>,
    /// Whether the URI declares a supported embedded raster format. This is
    /// not image validation; decoding belongs to Studio.
    pub embedded_raster: bool,
}

impl ReferenceSource {
    fn new(source: Arc<str>) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        static RUN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let run = RUN.get_or_init(|| {
            format!(
                "{:x}{:08x}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos(),
                std::process::id()
            )
        });
        let embedded_raster = embedded_raster_data(&source).is_some();
        Self {
            key: format!("{run}{:016x}", NEXT.fetch_add(1, Ordering::Relaxed)),
            source,
            embedded_raster,
        }
    }

    /// Stable across snapshots, edits and local recovery. Contains only hex digits.
    pub fn key(&self) -> &str {
        &self.key
    }
}

/// The base64 data of a `data:` address that says it's a raster image of a
/// kind Studio decodes (it may be broken into lines, as Inkscape writes
/// it). Nothing is decoded or checked here.
pub fn embedded_raster_data(source: &str) -> Option<&str> {
    let (header, data) = source.split_once(',')?;
    // (`data:image/jpeg;base64`, in any case: nothing longer is one.)
    if header.len() > 40 {
        return None;
    }
    let header = header.trim().to_ascii_lowercase();
    let kind = header.strip_prefix("data:image/")?.strip_suffix(";base64")?;
    matches!(kind, "png" | "jpeg" | "jpg" | "gif" | "webp").then_some(data)
}

/// Private recovery addresses never name a filesystem path.
pub fn recovery_source_key(href: &str) -> Option<&str> {
    href.strip_prefix(RECOVERY_SOURCE)
        .filter(|s| (32..=64).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn image(n: roxmltree::Node<'_, '_>) -> bool {
    n.is_element() && matches!(n.tag_name().name(), "image" | "feImage")
}

/// Remove all image elements, including unsupported/external images. Invalid
/// XML is an error: callers must not fall back to uploading the original.
pub fn reference_free_svg(xml: &str) -> Result<String> {
    let doc = crate::svg::parse_xml(xml).context("sanitizing SVG images")?;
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
    let doc = crate::svg::parse_xml(xml).context("reading SVG image sources")?;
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
            let slot = sources.len();
            sources.push(ReferenceSource::new(Arc::from(source)));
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
    let doc = crate::svg::parse_xml(xml).context("reading SVG image")?;
    Ok(doc
        .descendants()
        .find(|n| image(*n) && n.attribute("id") == Some(id))
        .and_then(|n| n.attribute(SLOT))
        .and_then(|s| s.parse::<usize>().ok())
        .and_then(|i| sources.get(i)))
}

pub(super) fn restore(xml: &str, sources: &[ReferenceSource]) -> Result<String> {
    let doc = crate::svg::parse_xml(xml).context("saving SVG image sources")?;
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
        edits.push((
            slot.range(),
            format!("href=\"{}\"", super::xml_escape(&source.source)),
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
    /// How strongly it's drawn, if that's been set (see
    /// [`ImagePlacement::strength`]).
    pub shown: Option<f32>,
    pub aspect: String,
}

impl ImagePlacement {
    /// How strongly it's drawn, 0 to 1.
    pub fn strength(&self) -> f32 {
        self.shown.unwrap_or(self.opacity * DIMMED)
    }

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
    /// Small local recovery SVG. Opaque sources are persisted separately by Studio.
    pub fn to_recovery_svg(&self) -> Result<String> {
        let xml = self.render_xml()?.0;
        if self.references.is_empty() {
            return Ok(xml);
        }
        let doc = crate::svg::parse_xml(&xml)?;
        let root = doc.root_element();
        let mut edits = Vec::new();
        // Render may resize a native hoop before sync has adjusted its origin.
        // Store the offset in the serialized root's coordinate system.
        let before = self.root_transform()?;
        let after = Self::measure_root_transform(&xml)?;
        let offset = self.offset
            + crate::geom::P::new(
                ((after[4] - before[4]) * crate::svg::PX_TO_UNITS).round(),
                ((after[5] - before[5]) * crate::svg::PX_TO_UNITS).round(),
            );
        let attr = format!("{RECOVERY_OFFSET}=\"{} {}\"", offset.x, offset.y);
        if let Some(a) = root.attribute_node(RECOVERY_OFFSET) {
            edits.push((a.range(), attr));
        } else {
            let at = root.range().start
                + xml[root.range()]
                    .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
                    .context("SVG opening tag")?;
            edits.push((at..at, format!(" {attr}")));
        }
        for n in doc.descendants().filter(|n| image(*n)) {
            if let Some(slot) = n.attribute_node(SLOT) {
                let source = self
                    .references
                    .get(slot.value().parse::<usize>()?)
                    .context("missing SVG image source")?;
                edits.push((
                    slot.range(),
                    format!("href=\"{RECOVERY_SOURCE}{}\"", source.key()),
                ));
            }
        }
        Ok(super::apply_edits(&xml, edits))
    }

    /// Resolve only validated private source keys; never fetch an image URL or path.
    pub fn resolve_recovery_sources(
        &mut self,
        mut read: impl FnMut(&str) -> Result<Arc<str>>,
    ) -> Result<()> {
        let xml = crate::svg::parse_xml(&self.xml)?;
        if let Some(a) = xml.root_element().attribute_node(RECOVERY_OFFSET) {
            let values = a
                .value()
                .split_whitespace()
                .map(str::parse::<f64>)
                .collect::<std::result::Result<Vec<_>, _>>()?;
            anyhow::ensure!(
                values.len() == 2 && values.iter().all(|v| v.is_finite()),
                "invalid recovery offset"
            );
            let offset = crate::geom::P::new(values[0], values[1]);
            super::translate(&mut self.shapes, self.offset - offset);
            self.offset = offset;
            self.xml = super::apply_edits(&self.xml, vec![(a.range(), String::new())]);
        }
        for source in Arc::make_mut(&mut self.references) {
            if source.source.starts_with(RECOVERY_SOURCE) {
                let key = recovery_source_key(&source.source)
                    .context("invalid recovery source key")?
                    .to_owned();
                *source = ReferenceSource::new(read(&key)?);
                source.key = key;
            }
        }
        Ok(())
    }

    /// Image geometry uses the SVG coordinate system, never stitch shapes.
    pub fn images(&self) -> Result<Vec<ImagePlacement>> {
        use crate::geom::{affine_apply, affine_mul, translation};
        if self.references.is_empty() {
            return Ok(Vec::new());
        }
        let doc = crate::svg::parse_xml(&self.xml)?;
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
                shown: n
                    .attribute(SHOWN)
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .map(|v| v.clamp(0., 1.)),
                aspect: n
                    .attribute("preserveAspectRatio")
                    .unwrap_or("xMidYMid meet")
                    .into(),
            });
        }
        Ok(out)
    }

    /// Carry local reference images into an incoming cloud document, in hoop
    /// coordinates. Write ordinary image elements, rather than copying local
    /// groups or styles which could change the incoming embroidery and grow
    /// with every synchronization.
    pub fn merge_references_from(&mut self, local: &super::Document) -> Result<()> {
        use crate::geom::{affine_inv, affine_mul, translation};
        if local.references.is_empty() {
            return Ok(());
        }

        let placements = local.images()?;
        // Non-rendered image sources (for example an SVG filter's feImage)
        // have no editable placement in Studio. Do not silently discard them.
        // Leave the original file untouched if their merge is unsupported.
        let source_nodes = crate::svg::parse_xml(&local.xml)?
            .descendants()
            .filter(|n| image(*n) && n.attribute(SLOT).is_some())
            .count();
        anyhow::ensure!(
            placements.len() == source_nodes,
            "cannot merge SVG image sources without a reference placement"
        );

        // The root-transform probe and sync expect an explicit closing tag.
        // Expand an empty root before either of them reads it.
        let doc = crate::svg::parse_xml(&self.xml)?;
        let root = doc.root_element();
        let range = root.range();
        if self.xml[range.clone()].ends_with("/>") {
            let start = range.start + 1;
            let len = root.tag_name().name().len() + super::root_prefix_len(&self.xml, range.start);
            let closing = format!("></{}>", &self.xml[start..start + len]);
            self.xml.replace_range(range.end - 2..range.end, &closing);
        }
        self.sync()?;
        let doc = crate::svg::parse_xml(&self.xml)?;
        let root = doc.root_element();
        if self.shapes.is_empty()
            && self.references.is_empty()
            && super::hoop_canvas(root).is_some()
        {
            let ts = self.root_transform()?;
            let units = crate::svg::PX_TO_UNITS;
            self.offset = crate::geom::P::new((ts[4] * units).round(), (ts[5] * units).round());
        }
        let units = crate::svg::PX_TO_UNITS;
        let to_hoop = affine_mul(
            translation(-self.offset),
            affine_mul([units, 0., 0., units, 0., 0.], self.root_transform()?),
        );
        let from_hoop = affine_inv(to_hoop).context("incoming SVG root isn't invertible")?;
        let mut used: std::collections::HashSet<String> = doc
            .descendants()
            .filter_map(|n| n.attribute("id").map(str::to_owned))
            .collect();
        let mut sources = self.references.to_vec();
        let mut fragment = String::new();
        for image in placements {
            let [w, h] = image.viewport;
            let [a, b, _, d] = image.corners;
            // The viewport's two axes and origin fully describe its affine
            // transform, including rotation, reflection and nonuniform scale.
            let x = (b - a) * (1. / w);
            let y = (d - a) * (1. / h);
            let matrix = affine_mul(from_hoop, [x.x, x.y, y.x, y.y, a.x, a.y]);
            anyhow::ensure!(
                matrix.iter().all(|v| v.is_finite()),
                "invalid reference placement"
            );
            let mut id = image.id;
            while !used.insert(id.clone()) {
                self.next_group += 1;
                id = format!("tl-{}", self.next_group);
            }
            let slot = sources.len();
            let label = image
                .label
                .as_deref()
                .map(|name| format!(" data-name=\"{}\"", super::xml_escape(name)))
                .unwrap_or_default();
            let shown = image
                .shown
                .map(|v| format!(" {SHOWN}=\"{v}\""))
                .unwrap_or_default();
            let visibility = if image.hidden { "hidden" } else { "visible" };
            fragment.push_str(&format!(
                r#"<image xmlns="http://www.w3.org/2000/svg" id="{}" {SLOT}="{slot}" x="0" y="0" width="{w}" height="{h}" transform="{}" opacity="{}" visibility="{visibility}" data-locked="{}" preserveAspectRatio="{}"{label}{shown}/>"#,
                super::xml_escape(&id),
                super::edit::fmt_matrix(matrix),
                image.opacity,
                image.locked,
                super::xml_escape(&image.aspect),
            ));
            sources.push(image.source);
        }
        let end = root.range().end;
        let at = root
            .children()
            .find(|n| {
                n.is_element()
                    && !matches!(n.tag_name().name(), "defs" | "title" | "desc" | "metadata")
            })
            .map(|n| n.range().start)
            .or_else(|| self.xml[..end].rfind("</"));
        self.xml
            .insert_str(at.context("incoming SVG closing tag")?, &fragment);
        self.references = sources.into();
        self.next_group = self.next_group.max(super::highest_numbered_id(&self.xml));
        self.rev = super::next_rev();
        Ok(())
    }

    pub fn add_reference(&mut self, source: Arc<str>, width: f64, height: f64) -> Result<String> {
        if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
            bail!("invalid image viewport")
        }
        self.sync()?;
        let slot = self.references.len();
        let mut sources = self.references.to_vec();
        sources.push(ReferenceSource::new(source));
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
            r#"<image id="{id}" {SLOT}="{slot}" x="{}" y="{}" width="{width}" height="{height}" transform="{}"/>"#,
            -width / 2.,
            -height / 2.,
            super::edit::fmt_matrix(m)
        );
        let xml = crate::svg::parse_xml(&self.xml)?;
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

    /// Draw images this strongly, 0 to 1.
    pub fn set_image_strength(&mut self, ids: &[String], to: f32) -> Result<()> {
        if !to.is_finite() {
            bail!("invalid image opacity")
        }
        let to = format!("{:.2}", to.clamp(0., 1.));
        self.edit_images(ids, |_| Ok(Some((SHOWN, to.clone()))))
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
        let doc = crate::svg::parse_xml(&self.xml)?;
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
        let doc = crate::svg::parse_xml(&self.xml)?;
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
        let doc = crate::svg::parse_xml(&self.xml)?;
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

    /// A file with a `<!DOCTYPE>` (Illustrator's, older Inkscape's) and a
    /// picture in it opens, is edited, saved and shared: the picture's
    /// code reads it as the rest does (see `svg::parse_xml`).
    #[test]
    fn a_file_with_a_doctype_and_a_picture_opens_and_is_shared() {
        let svg = format!(
            r##"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg version="1.1" xmlns="http://www.w3.org/2000/svg" width="40mm" height="40mm" viewBox="0 0 40 40">
  <image id="photo" x="2" y="2" width="20" height="10" href="{URI}"/>
  <rect id="a" x="5" y="5" width="10" height="10" fill="#c00"/>
</svg>"##
        );
        let mut d = Document::from_svg(&svg, "t", None).unwrap();
        assert_eq!((d.shapes.len(), d.references.len()), (1, 1));
        assert_eq!(d.images().unwrap().len(), 1);
        d.transform(&[0], [1.0, 0.0, 0.0, 1.0, 1.0, 0.0]).unwrap();
        let id = d.add_reference(Arc::from(URI), 100.0, 50.0).unwrap();
        d.image_flag(&[id], true, true).unwrap();
        let saved = d.to_svg().unwrap();
        assert!(saved.contains("<!DOCTYPE") && saved.matches(URI).count() == 2);
        let shared = d.to_svg_without_references().unwrap();
        assert!(shared.contains("<!DOCTYPE") && !shared.contains("<image"));
        // (And one with no picture, which is shared the same way.)
        let no_picture = svg.lines().filter(|l| !l.contains("<image")).collect::<Vec<_>>().join("\n");
        let d = Document::from_svg(&no_picture, "t", None).unwrap();
        assert!(d.to_svg_without_references().unwrap().contains("<rect"));
    }

    /// An embedded picture is known as one however its address is written:
    /// `jpg` for `jpeg`, in capitals, and broken into lines.
    #[test]
    fn an_embedded_picture_is_known_however_its_written() {
        for (source, data) in [
            ("data:image/png;base64,AAAA", Some("AAAA")),
            ("data:image/jpg;base64,AAAA", Some("AAAA")),
            ("DATA:IMAGE/JPEG;BASE64,AAAA", Some("AAAA")),
            ("data:image/png;base64,AA AA\nAA", Some("AA AA\nAA")),
            ("data:image/svg+xml;base64,AAAA", None),
            ("data:image/png,AAAA", None),
            ("https://example.com/a.png", None),
            ("photos/a,b.png", None),
        ] {
            assert_eq!(embedded_raster_data(source), data, "{source}");
            assert_eq!(ReferenceSource::new(Arc::from(source)).embedded_raster, data.is_some());
        }
    }
    fn svg(href: &str) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="200" height="100" viewBox="-20 10 100 50"><g transform="translate(7 9) rotate(15)" opacity="0.6" visibility="hidden" inkscape:groupmode="layer" data-locked="true"><image id="photo" x="-4" y="12" width="30" height="18" transform="scale(2 3)" opacity="0.4" preserveAspectRatio="xMaxYMin slice" xlink:href="{href}"/></g><path id="art" d="M0 0H10V10H0Z" fill="red"/></svg>"#
        )
    }

    #[test]
    fn merging_references_preserves_transforms_presentation_and_unique_ids() {
        let local = Document::from_svg(&svg(URI), "local", None).unwrap();
        let before = local.images().unwrap()[0].clone();
        for incoming in [
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="150" viewBox="-50 -30 150 75"><path id="photo" d="M50 20H80V40H50Z"/></svg>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="-50 -50 100 100"/>"#,
        ] {
            let mut target = Document::from_svg(incoming, "remote", None).unwrap();
            let shapes = target.shapes.len();
            target.merge_references_from(&local).unwrap();
            let xml = target.to_svg().unwrap();
            let parsed = crate::svg::parse_xml(&xml).unwrap();
            let ids: Vec<_> = parsed
                .descendants()
                .filter_map(|n| n.attribute("id"))
                .collect();
            let unique: std::collections::HashSet<_> = ids.iter().collect();
            assert_eq!(ids.len(), unique.len());
            let reopened = Document::from_svg(&xml, "merged", None).unwrap();
            assert_eq!(reopened.shapes.len(), shapes);
            let image = &reopened.images().unwrap()[0];
            assert_eq!(&*image.source.source, URI);
            assert_eq!(image.hidden, before.hidden);
            assert_eq!(image.locked, before.locked);
            assert_eq!(image.opacity, before.opacity);
            assert_eq!(image.aspect, before.aspect);
            for (a, b) in image.corners.iter().zip(before.corners) {
                assert!((*a - b).len() < 0.01, "{a:?} != {b:?}");
            }
            assert!(!xml.contains("data-zigzag-reference"));
        }
    }

    #[test]
    fn how_strongly_an_image_is_drawn_is_kept_apart_from_its_own_opacity() {
        let mut d = super::super::Document::from_svg(&svg(URI), "t", None).unwrap();
        let before = d.images().unwrap()[0].clone();
        assert_eq!(before.shown, None);
        assert!((before.strength() - before.opacity * 0.35).abs() < 1e-6, "dimmed, as ever");
        let ids = [before.id.clone()];
        // All the way, whatever its own (and its group's) opacity.
        d.set_image_strength(&ids, 1.).unwrap();
        assert_eq!(d.images().unwrap()[0].strength(), 1.);
        d.set_image_strength(&ids, 0.6).unwrap();
        let set = d.images().unwrap()[0].clone();
        assert_eq!((set.strength(), set.opacity), (0.6, before.opacity));
        assert!(d.set_image_strength(&ids, f32::NAN).is_err());
        // Saved, kept for recovery, and carried into a cloud copy.
        let saved = super::super::Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        assert_eq!(saved.images().unwrap()[0].strength(), 0.6);
        assert!(d.to_recovery_svg().unwrap().contains("data-reference-opacity=\"0.60\""));
        let mut cloud = super::super::Document::empty();
        cloud.merge_references_from(&d).unwrap();
        assert_eq!(cloud.images().unwrap()[0].strength(), 0.6);
        // One that was never set stays so.
        d.set_image_strength(&ids, 7.).unwrap();
        assert_eq!(d.images().unwrap()[0].strength(), 1.);
        let plain = super::super::Document::from_svg(&svg(URI), "t", None).unwrap();
        let mut cloud = super::super::Document::empty();
        cloud.merge_references_from(&plain).unwrap();
        assert_eq!(cloud.images().unwrap()[0].shown, None);
    }

    #[test]
    fn repeated_cloud_merges_do_not_copy_local_styles_or_grow_groups() {
        let local_svg = svg(URI).replace("</svg>", "<style>path { fill: red; }</style><defs><linearGradient id=\"local-gradient\"/></defs></svg>");
        let mut local = Document::from_svg(&local_svg, "local", None).unwrap();
        let before = local.images().unwrap()[0].clone();
        let mut remote = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="-20 10 100 50"><path id="art" d="M0 0H10V10H0Z" fill="blue"/></svg>"#.to_owned();
        let mut size = None;
        for _ in 0..5 {
            let mut incoming = Document::from_svg(&remote, "remote", None).unwrap();
            incoming.merge_references_from(&local).unwrap();
            let merged = incoming.to_svg().unwrap();
            assert!(!merged.contains("<style"));
            assert!(!merged.contains("local-gradient"));
            assert!(!merged.contains("<g "));
            if let Some(size) = size {
                assert_eq!(merged.len(), size);
            }
            size = Some(merged.len());
            local = Document::from_svg(&merged, "local", None).unwrap();
            assert_eq!(local.shapes.len(), 1);
            assert_eq!(local.shapes[0].color, [0, 0, 255]);
            let images = local.images().unwrap();
            assert_eq!(images.len(), 1);
            assert_eq!(&*images[0].source.source, URI);
            for (a, b) in images[0].corners.iter().zip(before.corners) {
                assert!((*a - b).len() < 0.01);
            }
            remote = local.to_svg_without_references().unwrap();
        }
    }

    #[test]
    fn recovery_keys_are_stable_and_sync_does_not_invalidate_geometry() {
        let mut d = Document::from_svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path d="M0 0H10V10H0Z"/></svg>"#, "art", None).unwrap();
        let rev = d.plan_rev();
        let id = d.add_reference(Arc::from(URI), 200., 100.).unwrap();
        d.image_flag(&[id.clone()], true, true).unwrap();
        d.transform_images(
            &[id],
            crate::geom::translation(crate::geom::P::new(40., 10.)),
        )
        .unwrap();
        d.sync().unwrap();
        assert_eq!(d.plan_rev(), rev);
        let source = d.references[0].source.clone();
        let key = d.references[0].key().to_owned();
        let xml = d.to_recovery_svg().unwrap();
        assert!(!xml.contains(URI));
        assert!(xml.contains(&key));
        let mut restored = Document::from_svg(&xml, "recovered", None).unwrap();
        restored
            .resolve_recovery_sources(|asked| {
                assert_eq!(asked, key);
                Ok(source.clone())
            })
            .unwrap();
        assert!(Arc::ptr_eq(&source, &restored.references[0].source));
        assert_eq!(restored.references[0].key(), key);
        assert_eq!(restored.offset, d.offset);
        assert_eq!(
            restored.images().unwrap()[0].corners,
            d.images().unwrap()[0].corners
        );
        assert!(!restored.to_svg().unwrap().contains(RECOVERY_OFFSET));
        let uid = d.shapes[0].uid;
        d.transform(&[0], crate::geom::translation(crate::geom::P::new(5., 10.)))
            .unwrap();
        assert_ne!(d.plan_rev(), rev);
        assert_eq!(d.shapes[0].uid, uid);
    }

    #[test]
    fn recovery_preserves_reference_placement_after_unsynced_hoop_change() {
        let mut d = Document::empty();
        d.add_reference(Arc::from(URI), 100., 60.).unwrap();
        let corners = d.images().unwrap()[0].corners;
        d.settings.hoop = (130., 180.);
        let xml = d.to_recovery_svg().unwrap();
        let mut recovered = Document::from_svg(&xml, "recovered", None).unwrap();
        recovered
            .resolve_recovery_sources(|_| Ok(Arc::from(URI)))
            .unwrap();
        assert_eq!(recovered.settings.hoop, d.settings.hoop);
        for (a, b) in recovered.images().unwrap()[0].corners.iter().zip(corners) {
            assert!((*a - b).len() < 0.01);
        }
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
        let before = crate::svg::parse_xml(&input).unwrap();
        let after = crate::svg::parse_xml(&saved).unwrap();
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
        assert!(b.attribute("data-zigzag-reference").is_none());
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
