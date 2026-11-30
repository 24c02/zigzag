//! More machine formats: Melco/Bernina EXP, Janome JEF and Husqvarna/Pfaff VP3.
//! Byte layouts ported from pyembroidery (MIT License, Copyright (c) 2018 Tatarize).

use super::jef_data::JEF_PALETTE;
use super::{Cmd, ExportOptions, Op, StreamOptions, color_distance, commands, stream_bounds};
use crate::design::Design;

fn stream(d: &Design, opt: &ExportOptions, max_step: f64) -> Vec<Cmd> {
    commands(d, &StreamOptions::new(opt, max_step))
}

fn deltas(cmds: &[Cmd]) -> impl Iterator<Item = (i64, i64, Op)> + '_ {
    let (mut xx, mut yy) = (0i64, 0i64);
    cmds.iter().map(move |c| {
        let (x, y) = (c.x.round() as i64, c.y.round() as i64);
        let (dx, dy) = (x - xx, y - yy);
        xx = x;
        yy = y;
        (dx, dy, c.op)
    })
}

/// Melco / Bernina EXP.
pub fn write_exp(d: &Design) -> Vec<u8> {
    write_exp_with(d, &ExportOptions::default())
}

pub fn write_exp_with(d: &Design, opt: &ExportOptions) -> Vec<u8> {
    let cmds = stream(d, opt, 127.0);
    let mut f = Vec::with_capacity(cmds.len() * 2 + 16);
    for (dx, dy, op) in deltas(&cmds) {
        match op {
            Op::Stitch => f.extend_from_slice(&[dx as u8, (-dy) as u8]),
            Op::Jump => f.extend_from_slice(&[0x80, 0x04, dx as u8, (-dy) as u8]),
            Op::Trim => f.extend_from_slice(&[0x80, 0x80, 0x07, 0x00]),
            Op::ColorChange => f.extend_from_slice(&[0x80, 0x01, 0x00, 0x00]),
            Op::End => break,
        }
    }
    f
}

/// BERNINA's thread colors file (`.INF`), which goes beside an `.EXP`
/// on a BERNINA machine's USB stick: EXP has no colors of its own. The
/// layout is pyembroidery's (`InfWriter`): a header of big-endian
/// `1, 8`, the length of what follows and the number of threads, then
/// for each a record of its length, index, RGB, needle (index + 1), and
/// a description and a chart name, each ending in a zero byte.
pub fn write_inf(d: &Design) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&(d.blocks.len() as u32).to_be_bytes());
    for (k, b) in d.blocks.iter().enumerate() {
        let name = format!("Color {}", k + 1);
        let chart = "Unknown";
        let len = 11 + name.len() + chart.len();
        body.extend_from_slice(&(len as u16).to_be_bytes());
        body.extend_from_slice(&(k as u16).to_be_bytes());
        body.extend_from_slice(&b.color);
        body.extend_from_slice(&(k as u16 + 1).to_be_bytes());
        body.extend_from_slice(name.as_bytes());
        body.push(0);
        body.extend_from_slice(chart.as_bytes());
        body.push(0);
    }
    let mut f = Vec::with_capacity(body.len() + 12);
    f.extend_from_slice(&1u32.to_be_bytes());
    f.extend_from_slice(&8u32.to_be_bytes());
    f.extend_from_slice(&(body.len() as u32).to_be_bytes());
    f.extend_from_slice(&body);
    f
}

/// Whether an `.inf` is one [`write_inf`] wrote: every thread named
/// "Color N" in the "Unknown" chart, which says nothing another design's
/// file from ZigZag wouldn't. (Anything else has names someone gave it.)
pub fn is_own_inf(f: &[u8]) -> bool {
    let be32 = |i: usize| f.get(i..i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    if (be32(0), be32(4)) != (Some(1), Some(8)) {
        return false;
    }
    let Some(count) = be32(12) else { return false };
    let mut at = 16;
    for k in 0..count as usize {
        let Some(len) = f.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize) else {
            return false;
        };
        let Some(names) = f.get(at + 9..at + len) else {
            return false;
        };
        if names != format!("Color {}\0Unknown\0", k + 1).as_bytes() {
            return false;
        }
        at += len;
    }
    at == f.len()
}

/// Nearest Janome thread for each color block, never giving two consecutive
/// different colors the same thread (so the machine still stops between them).
fn jef_palette(threads: &[[u8; 3]]) -> Vec<i32> {
    let mut out = Vec::new();
    let mut last: Option<(usize, [u8; 3])> = None;
    for &t in threads {
        let nearest = |skip: Option<usize>| {
            (1..JEF_PALETTE.len())
                .filter(|&i| Some(i) != skip)
                .min_by_key(|&i| {
                    let (r, g, b, _, _) = JEF_PALETTE[i];
                    color_distance(t, [r, g, b])
                })
                .unwrap_or(1)
        };
        let mut i = nearest(None);
        if let Some((li, lt)) = last
            && li == i
            && lt != t
        {
            i = nearest(Some(li));
        }
        out.push(i as i32);
        last = Some((i, t));
    }
    out
}

fn jef_hoop(w: i64, h: i64) -> i32 {
    match (w, h) {
        (w, h) if w < 500 && h < 500 => 1,
        (w, h) if w < 1260 && h < 1100 => 3,
        (w, h) if w < 1400 && h < 2000 => 2,
        (w, h) if w < 2000 && h < 2000 => 4,
        _ => 0,
    }
}

/// Janome JEF.
pub fn write_jef(d: &Design) -> Vec<u8> {
    write_jef_with(d, &ExportOptions::default())
}

pub fn write_jef_with(d: &Design, opt: &ExportOptions) -> Vec<u8> {
    let cmds = stream(d, opt, 127.0);
    let threads: Vec<[u8; 3]> = d.blocks.iter().map(|b| b.color).collect();
    let mut palette = jef_palette(&threads);
    if palette.is_empty() {
        // Nothing to sew: still one thread, as the header says.
        palette.push(1);
    }
    let colors = palette.len();
    let mut f = Vec::new();
    let i32le = |f: &mut Vec<u8>, v: i64| f.extend_from_slice(&(v as i32).to_le_bytes());
    i32le(&mut f, 0x74 + colors as i64 * 8);
    i32le(&mut f, 0x14);
    f.extend_from_slice(b"20260101000000");
    f.extend_from_slice(&[0, 0]);
    i32le(&mut f, colors as i64);
    // A cut is said in JEF as it is in DST, by jumps in a row (three: the
    // machines' usual setting, and `read::JUMPS_FOR_TRIM`). A cut before a
    // move too short to be three jumps by itself is made up to three with
    // jumps that go nowhere, or the machine would carry the thread there
    // uncut. (And a move that's not a cut but long enough for three is
    // one to the machine: the format can't say otherwise.)
    let pad: Vec<usize> = cmds
        .iter()
        .enumerate()
        .map(|(k, c)| {
            if c.op != Op::Trim {
                return 0;
            }
            let moves = cmds[k + 1..].iter().take_while(|n| n.op == Op::Jump).count();
            if moves == 0 { 0 } else { crate::formats::read::JUMPS_FOR_TRIM.saturating_sub(moves) }
        })
        .collect();
    let points: i64 = 1 + cmds
        .iter()
        .zip(&pad)
        .map(|(c, pad)| match c.op {
            Op::Stitch => 1,
            Op::Jump | Op::ColorChange => 2,
            Op::Trim => 2 * *pad as i64,
            _ => 0,
        })
        .sum::<i64>();
    i32le(&mut f, points);
    let b = stream_bounds(&cmds);
    let (w, h) = (b.width().round() as i64, b.height().round() as i64);
    i32le(&mut f, jef_hoop(w, h) as i64);
    let (hw, hh) = (
        (w as f64 / 2.0).round() as i64,
        (h as f64 / 2.0).round() as i64,
    );
    for v in [hw, hh, hw, hh] {
        i32le(&mut f, v);
    }
    for (ex, ey) in [(550, 550), (250, 250), (700, 1000), (700, 1000)] {
        let (x, y) = (ex - hw, ey - hh);
        let vals = if x.min(y) >= 0 {
            [x, y, x, y]
        } else {
            [-1, -1, -1, -1]
        };
        for v in vals {
            i32le(&mut f, v);
        }
    }
    for p in &palette {
        i32le(&mut f, *p as i64);
    }
    for _ in 0..palette.len() {
        i32le(&mut f, 0x0D);
    }
    for ((dx, dy, op), pad) in deltas(&cmds).zip(&pad) {
        match op {
            Op::Stitch => f.extend_from_slice(&[dx as u8, (-dy) as u8]),
            Op::ColorChange => f.extend_from_slice(&[0x80, 0x01, dx as u8, (-dy) as u8]),
            Op::Jump => f.extend_from_slice(&[0x80, 0x02, dx as u8, (-dy) as u8]),
            Op::Trim => {
                for _ in 0..*pad {
                    f.extend_from_slice(&[0x80, 0x02, 0, 0]);
                }
            }
            Op::End => break,
        }
    }
    f.extend_from_slice(&[0x80, 0x10]);
    f
}

/// Husqvarna Viking / Pfaff VP3.
pub fn write_vp3(d: &Design) -> Vec<u8> {
    write_vp3_with(d, &ExportOptions::default())
}

pub fn write_vp3_with(d: &Design, opt: &ExportOptions) -> Vec<u8> {
    let cmds = stream(d, opt, 255.0);
    let mut f: Vec<u8> = Vec::new();
    let be16 = |f: &mut Vec<u8>, v: i64| f.extend_from_slice(&(v as i16).to_be_bytes());
    let be32 = |f: &mut Vec<u8>, v: i64| f.extend_from_slice(&(v as i32).to_be_bytes());
    fn str16(f: &mut Vec<u8>, s: &str) {
        let units: Vec<u16> = s.encode_utf16().collect();
        f.extend_from_slice(&((units.len() * 2) as u16).to_be_bytes());
        for u in units {
            f.extend_from_slice(&u.to_be_bytes());
        }
    }
    fn str8(f: &mut Vec<u8>, s: &str) {
        f.extend_from_slice(&(s.len() as u16).to_be_bytes());
        f.extend_from_slice(s.as_bytes());
    }
    fn patch(f: &mut [u8], at: usize) {
        let dist = (f.len() - at - 4) as u32;
        f[at..at + 4].copy_from_slice(&dist.to_be_bytes());
    }

    f.extend_from_slice(b"%vsm%\0");
    str16(&mut f, "Produced by     Software Ltd");
    f.extend_from_slice(&[0x00, 0x02, 0x00]);
    let file_block = f.len();
    be32(&mut f, 0);
    str16(&mut f, "");
    let b = stream_bounds(&cmds);
    be32(&mut f, (b.max.x * 100.0) as i64);
    be32(&mut f, (b.min.y * -100.0) as i64);
    be32(&mut f, (b.min.x * 100.0) as i64);
    be32(&mut f, (b.max.y * -100.0) as i64);
    // Color blocks: split at color changes.
    let mut blocks: Vec<&[Cmd]> = Vec::new();
    let mut start = 0;
    for (i, c) in cmds.iter().enumerate() {
        if c.op == Op::ColorChange {
            blocks.push(&cmds[start..i]);
            start = i;
        }
    }
    blocks.push(&cmds[start..]);
    let ends = cmds.iter().filter(|c| c.op == Op::End).count();
    be32(&mut f, (cmds.len() - ends) as i64);
    f.extend_from_slice(&[0, blocks.len() as u8, 12, 0, 1]);

    // Design block.
    f.extend_from_slice(&[0x00, 0x03, 0x00]);
    let design_block = f.len();
    be32(&mut f, 0);
    let (w, h) = (b.width(), b.height());
    let (cx, cy) = (b.max.x - w / 2.0, b.max.y - h / 2.0);
    be32(&mut f, (cx as i64) * 100);
    be32(&mut f, (cy as i64) * -100);
    f.extend_from_slice(&[0, 0, 0]);
    be32(&mut f, ((w / 2.0) as i64) * -100);
    be32(&mut f, ((w / 2.0) as i64) * 100);
    be32(&mut f, ((h / 2.0) as i64) * -100);
    be32(&mut f, ((h / 2.0) as i64) * 100);
    be32(&mut f, (w as i64) * 100);
    be32(&mut f, (h as i64) * 100);
    str16(&mut f, "");
    f.extend_from_slice(b"\x64\x64");
    for v in [4096, 0, 0, 4096] {
        be32(&mut f, v);
    }
    f.extend_from_slice(b"xxPP\x01\x00");
    str16(&mut f, "Produced by     Software Ltd");
    be16(&mut f, blocks.len() as i64);
    for (bi, block) in blocks.iter().enumerate() {
        f.extend_from_slice(&[0x00, 0x05, 0x00]);
        let color_block = f.len();
        be32(&mut f, 0);
        let (fx, fy) = match block.first() {
            Some(c) if bi > 0 => (c.x, c.y),
            _ => (0.0, 0.0),
        };
        let (lx, ly) = block.last().map(|c| (c.x, c.y)).unwrap_or((0.0, 0.0));
        be32(&mut f, ((fx - cx) as i64) * 100);
        be32(&mut f, (-(fy - cy) as i64) * 100);
        let color = d.blocks.get(bi).map(|b| b.color).unwrap_or([0, 0, 0]);
        f.extend_from_slice(&[
            0x01, 0x00, color[0], color[1], color[2], 0, 0, 0, 0x05, 0x28,
        ]);
        str8(&mut f, "");
        str8(
            &mut f,
            &format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2]),
        );
        str8(&mut f, "");
        be32(&mut f, ((lx - fx) as i64) * 100);
        be32(&mut f, (-(ly - fy) as i64) * 100);
        // Stitches.
        f.extend_from_slice(&[0x00, 0x01, 0x00]);
        let stitch_block = f.len();
        be32(&mut f, 0);
        f.extend_from_slice(&[0x0A, 0xF6, 0x00]);
        let (mut px, mut py) = (fx, fy);
        for c in block.iter() {
            match c.op {
                Op::End => {
                    f.extend_from_slice(&[0x80, 0x03]);
                    break;
                }
                Op::Trim => f.extend_from_slice(&[0x80, 0x03]),
                Op::ColorChange | Op::Jump => {}
                Op::Stitch => {
                    let dx = (c.x - px) as i64;
                    let dy = (c.y - py) as i64;
                    px += dx as f64;
                    py += dy as f64;
                    if (-127..=127).contains(&dx) && (-127..=127).contains(&dy) {
                        f.extend_from_slice(&[dx as u8, dy as u8]);
                    } else {
                        f.extend_from_slice(&[0x80, 0x01]);
                        be16(&mut f, dx);
                        be16(&mut f, dy);
                        f.extend_from_slice(&[0x80, 0x02]);
                    }
                }
            }
        }
        patch(&mut f, stitch_block);
        f.push(0);
        patch(&mut f, color_block);
    }
    patch(&mut f, design_block);
    patch(&mut f, file_block);
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_jef_header_matches_its_palette() {
        let f = write_jef(&Design::default());
        let offset = i32::from_le_bytes(f[0..4].try_into().unwrap()) as usize;
        let colors = i32::from_le_bytes(f[24..28].try_into().unwrap()) as usize;
        assert_eq!(colors, 1);
        // Header, one palette entry and its type, then only the end marker.
        assert_eq!(offset, 0x74 + colors * 8);
        assert_eq!(&f[offset..], &[0x80, 0x10]);
    }

    /// Read back as pyembroidery's `InfReader` reads it.
    #[test]
    fn the_inf_has_each_threads_color_in_order() {
        let d = Design {
            blocks: vec![
                crate::design::Block {
                    color: [10, 20, 30],
                    runs: Vec::new(),
                },
                crate::design::Block {
                    color: [200, 100, 0],
                    runs: Vec::new(),
                },
            ],
            ..Default::default()
        };
        let f = write_inf(&d);
        let be32 = |i: usize| u32::from_be_bytes(f[i..i + 4].try_into().unwrap());
        assert_eq!((be32(0), be32(4)), (1, 8));
        assert_eq!(be32(8) as usize, f.len() - 12, "the length of what follows");
        assert_eq!(be32(12), 2);
        let mut at = 16;
        let mut seen = Vec::new();
        for _ in 0..2 {
            let len = u16::from_be_bytes([f[at], f[at + 1]]) as usize;
            let rec = &f[at + 2..at + len];
            seen.push(([rec[2], rec[3], rec[4]], u16::from_be_bytes([rec[5], rec[6]])));
            let names: Vec<&[u8]> = rec[7..].split(|&b| b == 0).collect();
            assert_eq!(names[1], b"Unknown");
            at += len;
        }
        assert_eq!(at, f.len());
        assert_eq!(seen, vec![([10, 20, 30], 1), ([200, 100, 0], 2)]);
        // ZigZag's own is told from one with names someone gave it.
        assert!(is_own_inf(&f));
        let named = String::from_utf8_lossy(&f).replace("Color 1", "Isacord").into_bytes();
        assert!(!is_own_inf(&named));
        assert!(!is_own_inf(b"[autorun]"));
        // Written beside an EXP, and nothing else's.
        assert_eq!(crate::formats::companions(&d, "EXP")[0].0, "inf");
        assert!(crate::formats::companions(&d, "pes").is_empty());
    }
}
