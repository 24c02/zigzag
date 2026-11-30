//! Reading Coloreel's CSE: the design file for a Coloreel unit, which colors
//! a white thread as it's sewn. Follows "Coloreel File Format –
//! Specification", revision 2.2.0 (Coloreel publishes it with its technical
//! documentation).
//!
//! A CSE is a zip of a Tajima DST (the stitches), a `Manifest.xml` naming
//! the other entries, a `Palette.xml` of swatches (CIELAB, D50) and a
//! `Thread_N.xml` for each thread in the DST, giving the swatch for each
//! stretch of its stitches. A swatch may also be a gradient or stripes
//! along the thread, which no other machine can sew: those are read as one
//! flat color.

use super::read::{DstStitch, StitchFile, read_dst_colored};
use anyhow::{Context, Result, anyhow, bail};
use std::collections::HashMap;

/// The most one entry may unpack to: far more than any design, and little
/// enough that a file made to swell can't use the memory up.
const MAX_ENTRY: usize = 64 << 20;
/// The most entries looked through.
const MAX_ENTRIES: usize = 4096;

struct Entry {
    name: String,
    method: u16,
    packed: usize,
    local: usize,
}

fn u16le(d: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32le(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// The zip's entries, from its central directory.
fn zip_entries(d: &[u8]) -> Option<Vec<Entry>> {
    // The directory's end record is the last thing in the file, but for a
    // comment of up to 65535 bytes.
    let last = d.len().checked_sub(22)?;
    let end = (last.saturating_sub(0xffff)..=last)
        .rev()
        .find(|&i| d[i..].starts_with(b"PK\x05\x06"))?;
    let count = u16le(d, end + 10)?.min(MAX_ENTRIES);
    let mut at = u32le(d, end + 16)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if !d.get(at..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let (name_len, extra, comment) = (u16le(d, at + 28)?, u16le(d, at + 30)?, u16le(d, at + 32)?);
        let name = String::from_utf8_lossy(d.get(at + 46..at + 46 + name_len)?).into_owned();
        out.push(Entry {
            name,
            method: u16le(d, at + 10)? as u16,
            packed: u32le(d, at + 20)?,
            local: u32le(d, at + 42)?,
        });
        at += 46 + name_len + extra + comment;
    }
    Some(out)
}

/// An entry's bytes, unpacked.
fn unzip(d: &[u8], e: &Entry) -> Result<Vec<u8>> {
    let cut = || anyhow!("the CSE file is cut short or damaged (at {})", e.name);
    if !d.get(e.local..).is_some_and(|h| h.starts_with(b"PK\x03\x04")) {
        return Err(cut());
    }
    let start = e.local
        + 30
        + u16le(d, e.local + 26).ok_or_else(cut)?
        + u16le(d, e.local + 28).ok_or_else(cut)?;
    let packed = start
        .checked_add(e.packed)
        .and_then(|end| d.get(start..end))
        .ok_or_else(cut)?;
    match e.method {
        0 if packed.len() <= MAX_ENTRY => Ok(packed.to_vec()),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(packed, MAX_ENTRY)
            .map_err(|_| cut()),
        0 => bail!("{} in the CSE file is too large to read", e.name),
        m => bail!(
            "{} in the CSE file is packed in a way ZigZag doesn't read (zip method {m})",
            e.name
        ),
    }
}

/// The name without its folders, for matching.
fn base(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

fn entry<'a>(entries: &'a [Entry], name: &str) -> Option<&'a Entry> {
    let name = base(name.trim());
    entries
        .iter()
        .find(|e| base(&e.name) == name)
        .or_else(|| entries.iter().find(|e| base(&e.name).eq_ignore_ascii_case(name)))
}

/// An XML entry as text (UTF-8, or UTF-16 with its byte-order mark).
fn xml_text(bytes: &[u8]) -> String {
    let wide = |be: bool| {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| {
                if be {
                    u16::from_be_bytes([c[0], c[1]])
                } else {
                    u16::from_le_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, ..] => wide(false),
        [0xfe, 0xff, ..] => wide(true),
        _ => String::from_utf8_lossy(bytes)
            .trim_start_matches('\u{feff}')
            .to_string(),
    }
}

type Node<'a, 'i> = roxmltree::Node<'a, 'i>;

fn is(n: &Node, name: &str) -> bool {
    n.is_element() && n.tag_name().name().eq_ignore_ascii_case(name)
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| is(c, name))
}

/// The text of the child element `name`.
fn text<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(n, name).and_then(|c| c.text()).map(str::trim)
}

fn number(n: Node, name: &str) -> Option<f64> {
    // (A decimal comma, in case a program writes its own locale's.)
    text(n, name)?.replace(',', ".").parse().ok()
}

/// A swatch in the palette. The ids are other swatches'.
enum Swatch {
    Lab([f64; 3]),
    /// Stops: (position 0–1, swatch).
    Gradient(Vec<(f64, String)>),
    Striped(Vec<String>),
}

fn read_palette(xml: &str) -> HashMap<String, Swatch> {
    let mut out = HashMap::new();
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return out;
    };
    for n in doc.descendants().filter(|n| n.is_element()) {
        let Some(id) = n
            .attributes()
            .find(|a| a.name().eq_ignore_ascii_case("id"))
            .map(|a| a.value().trim().to_string())
        else {
            continue;
        };
        let swatch = if is(&n, "LabColor") {
            let c = |k| number(n, k).unwrap_or(0.0);
            Swatch::Lab([c("L"), c("A"), c("B")])
        } else if is(&n, "Gradient") {
            let mut stops: Vec<(f64, String)> = n
                .descendants()
                .filter(|s| is(s, "GradientStop"))
                .filter_map(|s| Some((number(s, "Position")?, text(s, "Swatch")?.to_string())))
                .collect();
            stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            Swatch::Gradient(stops)
        } else if is(&n, "Striped") {
            Swatch::Striped(
                n.descendants()
                    .filter(|s| s.is_element())
                    .filter(|s| s.tag_name().name().to_ascii_lowercase().ends_with("stripe"))
                    .filter_map(|s| text(s, "Swatch").map(str::to_string))
                    .collect(),
            )
        } else {
            continue;
        };
        out.insert(id, swatch);
    }
    out
}

/// A swatch as one flat color, in CIELAB: a gradient's color at its
/// middle, a striped swatch's first stripe. `effect` is set when the
/// swatch was more than a flat color.
fn flat(palette: &HashMap<String, Swatch>, id: &str, depth: u8, effect: &mut bool) -> Option<[f64; 3]> {
    if depth > 8 {
        return None;
    }
    match palette.get(id.trim())? {
        Swatch::Lab(c) => Some(*c),
        Swatch::Gradient(stops) => {
            *effect = true;
            let colors: Vec<(f64, [f64; 3])> = stops
                .iter()
                .filter_map(|(p, s)| Some((*p, flat(palette, s, depth + 1, effect)?)))
                .collect();
            let after = colors.iter().position(|(p, _)| *p >= 0.5).unwrap_or(colors.len());
            match (after.checked_sub(1).and_then(|i| colors.get(i)), colors.get(after)) {
                (Some((p0, a)), Some((p1, b))) => {
                    let t = if p1 > p0 { (0.5 - p0) / (p1 - p0) } else { 0.0 };
                    Some(std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t))
                }
                (Some((_, c)), None) | (None, Some((_, c))) => Some(*c),
                (None, None) => None,
            }
        }
        Swatch::Striped(stripes) => {
            *effect = true;
            flat(palette, stripes.first()?, depth + 1, effect)
        }
    }
}

/// CIELAB (D50, as the format has it) to sRGB.
fn lab_to_srgb([l, a, b]: [f64; 3]) -> [u8; 3] {
    let fy = (l.clamp(0.0, 100.0) + 16.0) / 116.0;
    let (fx, fz) = (fy + a / 500.0, fy - b / 200.0);
    let inv = |t: f64| {
        if t * t * t > 216.0 / 24389.0 {
            t * t * t
        } else {
            (116.0 * t - 16.0) / (24389.0 / 27.0)
        }
    };
    // D50 white, then the D50-adapted sRGB matrix (Bradford).
    let (x, y, z) = (0.96422 * inv(fx), inv(fy), 0.82521 * inv(fz));
    let lin = [
        3.1338561 * x - 1.6168667 * y - 0.4906146 * z,
        -0.9787684 * x + 1.9161415 * y + 0.0334540 * z,
        0.0719453 * x - 0.2289914 * y + 1.4052427 * z,
    ];
    lin.map(|v| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.0031308 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round() as u8
    })
}

/// A stretch of a thread in one swatch: from stitch `start` on.
struct Section {
    start: usize,
    color: Option<[u8; 3]>,
}

fn read_thread(xml: &str, palette: &HashMap<String, Swatch>, effect: &mut bool) -> Vec<Section> {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return Vec::new();
    };
    let mut sections: Vec<Section> = doc
        .descendants()
        .filter(|n| is(n, "Section"))
        .map(|n| Section {
            start: number(n, "StartStitch").map_or(0, |v| v.max(0.0) as usize),
            color: text(n, "Swatch")
                .and_then(|id| flat(palette, id, 0, effect))
                .map(lab_to_srgb),
        })
        .collect();
    sections.sort_by_key(|s| s.start);
    sections
}

/// Read a Coloreel CSE: the stitches of the DST inside it, in the colors
/// its threads are given.
pub fn read_cse(data: &[u8]) -> Result<StitchFile> {
    let entries = zip_entries(data).context("not a Coloreel CSE file")?;
    let manifest = entry(&entries, "Manifest.xml")
        .context("not a Coloreel CSE file (it has no Manifest.xml)")?;
    let manifest = xml_text(&unzip(data, manifest)?);
    let manifest = roxmltree::Document::parse(&manifest)
        .map_err(|e| anyhow!("the CSE file's Manifest.xml can't be read: {e}"))?;
    let root = manifest.root_element();
    if is(&root, "LibraryManifest") {
        bail!("this is a Coloreel color library (CSL), not a design: it has no stitches");
    }

    // The stitches: the entry the manifest names, else the DST that's there.
    let stitches = text(root, "StitchData")
        .and_then(|n| entry(&entries, n))
        .or_else(|| {
            entries
                .iter()
                .find(|e| e.name.to_ascii_lowercase().ends_with(".dst"))
        })
        .context("the CSE file has no stitches in it (no DST)")?;
    let dst = unzip(data, stitches)?;

    let mut effect = false;
    let palette = text(root, "Palette")
        .and_then(|n| entry(&entries, n))
        .or_else(|| entry(&entries, "Palette.xml"))
        .and_then(|e| unzip(data, e).ok())
        .map(|b| read_palette(&xml_text(&b)))
        .unwrap_or_default();
    // The threads, in the manifest's order: the DST's, one per needle change.
    let threads: Vec<Vec<Section>> = root
        .descendants()
        .filter(|n| is(n, "Thread"))
        .filter_map(|n| n.text())
        .map(|name| {
            entry(&entries, name)
                .and_then(|e| unzip(data, e).ok())
                .map(|b| read_thread(&xml_text(&b), &palette, &mut effect))
                .unwrap_or_default()
        })
        .collect();

    // Stitch numbers are the DST's, counted through the whole file. The
    // specification's own samples start every thread again at 0, though,
    // so a file written that way is counted from each thread's start.
    let per_thread = threads.len() > 1
        && threads[1..].iter().any(|t| !t.is_empty())
        && threads[1..]
            .iter()
            .all(|t| t.first().is_none_or(|s| s.start == 0));
    let mut file = read_dst_colored(&dst, &mut |at: DstStitch| {
        let sections = threads.get(at.thread)?;
        let n = if per_thread { at.in_thread } else { at.record };
        sections
            .iter()
            .rev()
            .find(|s| s.start <= n)
            .or(sections.first())?
            .color
    })
    .context("reading the stitches in the CSE file")?;
    if effect {
        file.notes.push(
            "Its thread changes color as it sews (a gradient or stripes), which only a Coloreel unit can do: each such stretch is shown in one color."
                .into(),
        );
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zip of `files`, deflated or stored.
    fn zip(files: &[(&str, &[u8])], deflate: bool) -> Vec<u8> {
        let (mut out, mut dir) = (Vec::new(), Vec::new());
        for (name, bytes) in files {
            let packed = if deflate {
                miniz_oxide::deflate::compress_to_vec(bytes, 6)
            } else {
                bytes.to_vec()
            };
            let local = out.len() as u32;
            let mut fields = Vec::new();
            fields.extend(20u16.to_le_bytes()); // version needed
            fields.extend(0u16.to_le_bytes()); // flags
            fields.extend(if deflate { 8u16 } else { 0 }.to_le_bytes());
            fields.extend([0u8; 8]); // time, date, crc (not checked)
            fields.extend((packed.len() as u32).to_le_bytes());
            fields.extend((bytes.len() as u32).to_le_bytes());
            fields.extend((name.len() as u16).to_le_bytes());
            fields.extend(0u16.to_le_bytes()); // extra
            out.extend(b"PK\x03\x04");
            out.extend(&fields);
            out.extend(name.as_bytes());
            out.extend(&packed);
            dir.extend(b"PK\x01\x02");
            dir.extend(20u16.to_le_bytes()); // version made by
            dir.extend(&fields);
            dir.extend([0u8; 10]); // comment, disk, attributes
            dir.extend(local.to_le_bytes());
            dir.extend(name.as_bytes());
        }
        let at = out.len() as u32;
        out.extend(&dir);
        out.extend(b"PK\x05\x06");
        out.extend([0u8; 4]);
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((dir.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out
    }

    /// A DST of threads of so many 0.1 mm stitches each, sewn to the right.
    fn dst(threads: &[usize]) -> Vec<u8> {
        let mut d = vec![b' '; 512];
        d[..10].copy_from_slice(b"LA:sample\r");
        for (i, n) in threads.iter().enumerate() {
            if i > 0 {
                d.extend([0, 0, 0xc3]);
            }
            for _ in 0..*n {
                d.extend([1, 0, 0x03]);
            }
        }
        d.extend([0, 0, 0xf3]);
        d
    }

    const MANIFEST: &str = "<EmbroideryManifest><MajorVersion>2</MajorVersion><MinorVersion>2</MinorVersion>\
        <StitchData>Stitches.dst</StitchData><ThumbNail>Thumb.png</ThumbNail>\
        <Threads><Thread>Thread_0.xml</Thread><Thread>Thread_1.xml</Thread></Threads>\
        <Palette>Palette.xml</Palette></EmbroideryManifest>";

    const PALETTE: &str = r#"<Palette><Swatches>
        <LabColor Id="Black"><L>0</L><A>0</A><B>0</B></LabColor>
        <LabColor Id="White"><L>100</L><A>0</A><B>0</B></LabColor>
        <LabColor Id="Red"><L>54.29</L><A>80.81</A><B>69.89</B></LabColor>
        <Gradient Id="Fade"><Stops>
          <GradientStop><Swatch>Black</Swatch><Position>0</Position><Linear /><Cartesian /></GradientStop>
          <GradientStop><Swatch>White</Swatch><Position>1</Position><Linear /><Cartesian /></GradientStop>
        </Stops></Gradient>
        <Striped Id="Stripes"><Stripes>
          <AbsoluteStripe><Swatch>Red</Swatch><LengthInPixels>4</LengthInPixels></AbsoluteStripe>
          <AbsoluteStripe><Swatch>White</Swatch><LengthInPixels>15</LengthInPixels></AbsoluteStripe>
        </Stripes></Striped>
      </Swatches></Palette>"#;

    fn thread(sections: &[(usize, usize, &str)]) -> String {
        let mut s = String::from("<Thread><ThreadId>0</ThreadId><NeedleId>1</NeedleId><ThreadType>Instant</ThreadType><Sections>");
        for (a, b, sw) in sections {
            s += &format!("<Section><StartStitch>{a}</StartStitch><StopStitch>{b}</StopStitch><Swatch>{sw}</Swatch></Section>");
        }
        s + "</Sections></Thread>"
    }

    fn cse(t0: &str, t1: &str, deflate: bool) -> Vec<u8> {
        zip(
            &[
                ("Manifest.xml", MANIFEST.as_bytes()),
                ("Palette.xml", PALETTE.as_bytes()),
                ("Thread_0.xml", t0.as_bytes()),
                ("Thread_1.xml", t1.as_bytes()),
                ("Stitches.dst", &dst(&[10, 6])),
            ],
            deflate,
        )
    }

    #[test]
    fn lab_comes_out_as_the_srgb_it_names() {
        assert_eq!(lab_to_srgb([0.0, 0.0, 0.0]), [0, 0, 0]);
        assert_eq!(lab_to_srgb([100.0, 0.0, 0.0]), [255, 255, 255]);
        // sRGB red is Lab (D50) 54.29, 80.81, 69.89.
        let [r, g, b] = lab_to_srgb([54.29, 80.81, 69.89]);
        assert!(r >= 254 && g <= 2 && b <= 2, "{r} {g} {b}");
        let [r, g, b] = lab_to_srgb([50.0, 0.0, 0.0]);
        assert!(r == g && g == b && (118..=120).contains(&r), "{r} {g} {b}");
    }

    #[test]
    fn threads_take_their_swatches_and_split_where_a_section_ends() {
        // Stitch numbers through the whole file: thread 1 starts at record 11.
        let t0 = thread(&[(0, 4, "Black"), (4, 10, "Red")]);
        let t1 = thread(&[(11, 17, "White")]);
        for deflate in [false, true] {
            let f = read_cse(&cse(&t0, &t1, deflate)).unwrap();
            assert_eq!(f.name, "sample");
            assert!(f.notes.is_empty(), "{:?}", f.notes);
            let colors: Vec<_> = f.blocks.iter().map(|b| b.color).collect();
            assert_eq!(colors.len(), 3);
            assert_eq!(colors[0], [0, 0, 0]);
            assert!(colors[1][0] >= 254 && colors[1][1] <= 2);
            assert_eq!(colors[2], [255, 255, 255]);
            // Four stitches in black, then red carries on from where it ended.
            assert_eq!(f.blocks[0].runs[0].len(), 5);
            assert_eq!(f.blocks[1].runs[0].len(), 7);
            assert_eq!(f.blocks[0].runs[0].last(), f.blocks[1].runs[0].first());
            assert!(!f.blocks[1].trims[0]);
            assert_eq!(f.blocks[2].runs[0].len(), 7);
        }
    }

    #[test]
    fn stitch_numbers_counted_from_each_thread_are_read_too() {
        // As the specification's samples have them: every thread from 0.
        let t0 = thread(&[(0, 4, "Black"), (4, 10, "Red")]);
        let t1 = thread(&[(0, 3, "White"), (3, 6, "Black")]);
        let f = read_cse(&cse(&t0, &t1, true)).unwrap();
        let lens: Vec<_> = f.blocks.iter().map(|b| b.runs[0].len()).collect();
        assert_eq!(lens, [5, 7, 4, 4]);
        assert_eq!(f.blocks[2].color, [255, 255, 255]);
        assert_eq!(f.blocks[3].color, [0, 0, 0]);
    }

    #[test]
    fn a_gradient_or_stripes_come_in_flat_and_say_so() {
        let f = read_cse(&cse(&thread(&[(0, 10, "Fade")]), &thread(&[(11, 17, "Stripes")]), true))
            .unwrap();
        assert_eq!(f.blocks.len(), 2);
        let [r, g, b] = f.blocks[0].color;
        assert!(r == g && g == b && (118..=120).contains(&r), "mid grey: {r} {g} {b}");
        assert!(f.blocks[1].color[0] >= 254 && f.blocks[1].color[1] <= 2, "the first stripe");
        assert_eq!(f.notes.len(), 1);
        assert!(f.notes[0].contains("Coloreel"));
    }

    #[test]
    fn a_thread_with_no_colors_gets_a_stand_in() {
        let f = read_cse(&cse(&thread(&[(0, 10, "Nowhere")]), "<Thread/>", false)).unwrap();
        assert_eq!(f.blocks.len(), 2);
        assert_ne!(f.blocks[0].color, f.blocks[1].color);
    }

    #[test]
    fn what_is_not_a_design_is_refused_in_plain_words() {
        assert!(read_cse(b"not a zip").is_err());
        assert!(read_cse(b"").is_err());
        let no_manifest = zip(&[("Stitches.dst", &dst(&[3]))], false);
        assert!(read_cse(&no_manifest).unwrap_err().to_string().contains("Manifest"));
        let library = zip(&[("Manifest.xml", b"<LibraryManifest/>")], false);
        assert!(read_cse(&library).unwrap_err().to_string().contains("library"));
        let no_dst = zip(&[("Manifest.xml", MANIFEST.as_bytes())], true);
        assert!(read_cse(&no_dst).unwrap_err().to_string().contains("no stitches"));
        // The manifest's name for the stitches is wrong (as the
        // specification's own sample is): the DST that's there is read.
        let misnamed = MANIFEST.replace("Stitches.dst", "Stitches.xml");
        let f = read_cse(&zip(
            &[("Manifest.xml", misnamed.as_bytes()), ("Stitches.dst", &dst(&[3]))],
            true,
        ))
        .unwrap();
        assert_eq!(f.blocks.len(), 1);
    }

    #[test]
    fn a_damaged_file_never_panics() {
        let t0 = thread(&[(0, 4, "Black"), (4, 10, "Fade")]);
        let good = cse(&t0, &thread(&[(11, 17, "Stripes")]), true);
        for n in 0..good.len() {
            let _ = read_cse(&good[..n]);
        }
        for i in 0..good.len() {
            for v in [0x00, 0xff, good[i] ^ 0x55] {
                let mut bad = good.clone();
                bad[i] = v;
                let _ = read_cse(&bad);
            }
        }
    }
}
