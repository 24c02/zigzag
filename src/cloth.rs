//! Cloth made procedurally, for previewing a design on: each fabric's
//! color and surface height at a point, in mm. Everything repeats every
//! [`TILE`] mm, or as many times that as it's asked for: a bigger piece for
//! a wider view, so it isn't seen to repeat. There are no
//! pictures to bundle or download, and nothing here touches the stitches.

use std::f32::consts::PI;

/// Every fabric repeats exactly every this many mm.
pub const TILE: f32 = 8.0;

/// Denim's white weft, linear.
pub const WEFT: [f32; 3] = [0.70, 0.69, 0.64];

/// The cloth at a point: the color is the cloth's own mixed `weft` of the
/// way to [`WEFT`], times `mult`; `h` is its height, mm.
#[derive(Clone, Copy, Debug)]
pub struct Texel {
    pub mult: f32,
    pub weft: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cloth {
    /// Single jersey knit: tees.
    Jersey,
    /// Brushed fleece: sweatshirts and hoodies.
    Fleece,
    /// 3/1 twill, indigo warp over a white weft.
    Denim,
    /// Heavy plain-weave cotton duck: totes, aprons.
    Canvas,
    /// Piqué knit: polo shirts' little honeycomb.
    Pique,
    /// Rib knit: beanies, cuffs.
    Rib,
    /// Terry: towels' loops.
    Terry,
    /// Fine cotton twill: caps, workwear.
    Twill,
    /// Chunky stockinette: sweaters.
    Sweater,
    /// Brushed, felted wool: coats, varsity jackets.
    Wool,
    /// Athletic mesh: a knit with rows of holes (jerseys, trucker caps).
    Mesh,
    /// Cut pile in raised wales: caps, jackets.
    Corduroy,
    /// Plain weave of uneven yarns: napkins, shirts.
    Linen,
    /// Matted fibres with no weave: patches, pennants.
    Felt,
    /// Ripstop nylon, a grid of thicker yarns in a fine weave: jackets, bags.
    Nylon,
    /// Long smooth floats that shine: bomber jackets.
    Satin,
    /// Pebbled leather: patches, bags.
    Leather,
}

impl Cloth {
    pub fn by_name(s: &str) -> Option<Cloth> {
        match s {
            "sweater" => Some(Cloth::Sweater),
            "wool" => Some(Cloth::Wool),
            "mesh" => Some(Cloth::Mesh),
            "corduroy" => Some(Cloth::Corduroy),
            "linen" => Some(Cloth::Linen),
            "felt" => Some(Cloth::Felt),
            "nylon" | "ripstop" => Some(Cloth::Nylon),
            "satin" => Some(Cloth::Satin),
            "leather" => Some(Cloth::Leather),
            "jersey" | "knit" => Some(Cloth::Jersey),
            "fleece" => Some(Cloth::Fleece),
            "denim" => Some(Cloth::Denim),
            "canvas" | "duck" => Some(Cloth::Canvas),
            "pique" | "piqué" => Some(Cloth::Pique),
            "rib" => Some(Cloth::Rib),
            "terry" => Some(Cloth::Terry),
            "twill" | "cap-twill" => Some(Cloth::Twill),
            _ => None,
        }
    }

    /// Every cloth made here, in the menu's order.
    pub const ALL: [Cloth; 17] = [
        Cloth::Jersey,
        Cloth::Pique,
        Cloth::Mesh,
        Cloth::Fleece,
        Cloth::Sweater,
        Cloth::Rib,
        Cloth::Denim,
        Cloth::Corduroy,
        Cloth::Twill,
        Cloth::Canvas,
        Cloth::Linen,
        Cloth::Wool,
        Cloth::Felt,
        Cloth::Nylon,
        Cloth::Satin,
        Cloth::Leather,
        Cloth::Terry,
    ];

    /// What it's called in the menu: by what's made of it, where that says
    /// more than the cloth's own name.
    pub fn title(self) -> &'static str {
        match self {
            Cloth::Jersey => "T-shirt",
            Cloth::Pique => "Polo",
            Cloth::Fleece => "Sweatshirt",
            Cloth::Sweater => "Sweater",
            Cloth::Rib => "Beanie",
            Cloth::Denim => "Denim",
            Cloth::Twill => "Twill",
            Cloth::Canvas => "Canvas",
            Cloth::Wool => "Wool",
            Cloth::Mesh => "Mesh",
            Cloth::Corduroy => "Corduroy",
            Cloth::Linen => "Linen",
            Cloth::Felt => "Felt",
            Cloth::Nylon => "Nylon",
            Cloth::Satin => "Satin",
            Cloth::Leather => "Leather",
            Cloth::Terry => "Towel",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Cloth::Jersey => "jersey",
            Cloth::Fleece => "fleece",
            Cloth::Denim => "denim",
            Cloth::Canvas => "canvas",
            Cloth::Pique => "pique",
            Cloth::Rib => "rib",
            Cloth::Terry => "terry",
            Cloth::Twill => "twill",
            Cloth::Sweater => "sweater",
            Cloth::Wool => "wool",
            Cloth::Mesh => "mesh",
            Cloth::Corduroy => "corduroy",
            Cloth::Linen => "linen",
            Cloth::Felt => "felt",
            Cloth::Nylon => "nylon",
            Cloth::Satin => "satin",
            Cloth::Leather => "leather",
        }
    }

    /// Whether some of its yarn keeps its own color, whatever the cloth's.
    pub fn has_weft(self) -> bool {
        self == Cloth::Denim
    }

    /// How much it shines, from 0 (matt) to 1.
    fn shine(self) -> f32 {
        match self {
            Cloth::Satin => 1.0,
            Cloth::Nylon => 0.6,
            Cloth::Leather => 0.5,
            Cloth::Mesh => 0.3,
            _ => 0.0,
        }
    }

    /// The finest structure that shows, mm: detail fades out as this nears
    /// a pixel, so it doesn't alias.
    pub fn pitch(self) -> f32 {
        match self {
            Cloth::Jersey => TILE / 9.0,
            Cloth::Fleece => 0.5,
            Cloth::Denim => TILE / 24.0,
            Cloth::Canvas => TILE / 14.0,
            Cloth::Pique => TILE / 8.0,
            Cloth::Rib => TILE / 7.0,
            Cloth::Terry => 0.5,
            Cloth::Twill => TILE / 33.0,
            Cloth::Sweater => TILE / 4.0,
            Cloth::Wool => 0.5,
            Cloth::Mesh => TILE / 6.0,
            Cloth::Corduroy => TILE / 4.0,
            Cloth::Linen => TILE / 20.0,
            Cloth::Felt => 0.5,
            // (Its grid: the weave between is finer than shows.)
            Cloth::Nylon => 0.8,
            Cloth::Satin => 0.5,
            Cloth::Leather => TILE / 9.0,
        }
    }

    /// The cloth at `u`, `v` mm: its weave or knit, a little uneven, and
    /// the fibres of its yarn. It repeats every `reps` tiles.
    pub fn at(self, reps: i32, u: f32, v: f32) -> Texel {
        // How far its yarns stray (mm), how much its fibres show, and how
        // far they stand up (mm).
        let (stray, fuzz, nap) = match self {
            Cloth::Jersey => (0.05, 0.16, 0.012),
            Cloth::Pique => (0.06, 0.14, 0.012),
            Cloth::Fleece => (0.0, 0.22, 0.016),
            Cloth::Sweater => (0.14, 0.26, 0.014),
            Cloth::Rib => (0.08, 0.20, 0.02),
            Cloth::Denim => (0.05, 0.18, 0.01),
            Cloth::Twill => (0.03, 0.12, 0.006),
            Cloth::Canvas => (0.07, 0.18, 0.012),
            Cloth::Wool => (0.0, 0.40, 0.022),
            Cloth::Terry => (0.10, 0.20, 0.02),
            Cloth::Mesh => (0.04, 0.08, 0.004),
            Cloth::Corduroy => (0.06, 0.22, 0.012),
            Cloth::Linen => (0.09, 0.16, 0.008),
            Cloth::Felt => (0.0, 0.34, 0.018),
            Cloth::Nylon => (0.015, 0.03, 0.0),
            Cloth::Satin => (0.02, 0.04, 0.0),
            Cloth::Leather => (0.0, 0.05, 0.002),
        };
        let (du, dv) = if stray == 0.0 {
            (0.0, 0.0)
        } else {
            let off = |seed| {
                stray
                    * 2.0
                    * (0.6 * vnoise(reps, u, v, 0.8, seed)
                        + 0.4 * vnoise(reps, u, v, 0.4, seed + 1)
                        - 0.5)
            };
            (off(60), off(62))
        };
        let mut t = self.weave(reps, u + du, v + dv);
        let f = fibres(reps, u, v) - 0.5;
        t.mult *= 1.0 + fuzz * 2.0 * f;
        t.h += nap * 2.0 * f;
        t
    }

    /// The bare weave or knit at `u`, `v` mm.
    fn weave(self, reps: i32, u: f32, v: f32) -> Texel {
        let plain = |mult: f32, h: f32| Texel { mult, weft: 0.0, h };
        match self {
            Cloth::Jersey => {
                let (m, h) = knit(reps, u, v, 9, 12);
                plain(m, 0.13 * h)
            }
            Cloth::Sweater => {
                let (m, h) = knit(reps, u, v, 3, 4);
                plain(m, 0.5 * h)
            }
            Cloth::Wool => {
                // A felted twill: its weave only just shows through.
                let rib = 0.5 + 0.5 * (2.0 * PI * (u + v) * 6.0 / TILE).sin();
                let clump = vnoise(reps, u, v, 0.8, 70) - 0.5;
                // Heather: some fibres lighter, some darker.
                let heather = anoise(reps, u, v, 0.16, 0.8, 71) - 0.5;
                plain(0.88 + 0.05 * rib + 0.10 * clump + 0.12 * heather, 0.03 * rib + 0.08 * clump)
            }
            Cloth::Mesh => {
                let (m, h) = knit(reps, u, v, 18, 24);
                // Holes in staggered rows, rounded off at their edges.
                let (pu, pv) = (TILE / 5.0, TILE / 6.0);
                let (j, fv) = cell(v / pv);
                let (_, fu) = cell(u / pu + if j.rem_euclid(2) == 1 { 0.5 } else { 0.0 });
                let d = ((fu - 0.5) * pu).hypot((fv - 0.5) * pv * 0.85);
                let solid = smoothstep(0.27, 0.42, d);
                plain((0.8 + 0.2 * m) * (0.48 + 0.52 * solid), 0.03 * h + 0.08 * solid)
            }
            Cloth::Corduroy => {
                let (_, fu) = cell(u / (TILE / 4.0));
                let ridge = (PI * fu).sin().max(0.0).powf(0.5);
                // The pile, brushed along the wales and a little parted.
                let pile = anoise(reps, u, v, 0.12, 0.5, 110) - 0.5;
                let part = anoise(reps, u, v, 0.8, 0.25, 111) - 0.5;
                plain(0.42 + 0.56 * ridge + (0.16 * pile + 0.08 * part) * ridge, 0.42 * ridge + 0.03 * part)
            }
            Cloth::Linen => {
                let (m, h) = woven(reps, u, v, 20, 0.30);
                plain(m, 0.07 * h)
            }
            Cloth::Felt => {
                let mat = vnoise(reps, u, v, 0.4, 120) - 0.5;
                let soft = vnoise(reps, u, v, 1.0, 121) - 0.5;
                plain(0.94 + 0.08 * mat + 0.04 * soft, 0.035 * mat + 0.03 * soft)
            }
            Cloth::Nylon => {
                let (m, h) = woven(reps, u, v, 40, 0.06);
                // Every so often, a pair of thicker yarns each way.
                let line = |x: f32| {
                    let (_, f) = cell(x / (TILE / 2.0));
                    let d = ((f - 0.5).abs() * TILE / 2.0 - 0.13).abs();
                    1.0 - smoothstep(0.05, 0.15, d)
                };
                let rib = line(u).max(line(v));
                plain(0.5 + 0.5 * m + 0.08 * rib, 0.018 * h + 0.07 * rib)
            }
            Cloth::Satin => {
                let (_, fu) = cell(u / (TILE / 48.0));
                let yarn = (PI * fu).sin().max(0.0).sqrt();
                let streak = anoise(reps, u, v, TILE / 48.0, 2.0, 130) - 0.5;
                // (It never lies quite flat, which its shine shows: see
                // `sheen`.)
                plain(0.84 + 0.10 * yarn + 0.16 * streak, 0.008 * yarn)
            }
            Cloth::Leather => {
                let edge = grain(reps, u, v, 9);
                let pebble = smoothstep(0.0, 0.4, edge);
                let tone = vnoise(reps, u, v, 2.0, 141) - 0.5;
                plain(0.72 + 0.28 * pebble + 0.05 * tone, 0.09 * pebble)
            }
            Cloth::Fleece => {
                let fine = vnoise(reps, u, v, 0.25, 1) - 0.5;
                let coarse = vnoise(reps, u, v, 1.0, 2) - 0.5;
                let heather = vnoise(reps, u * 2.0, v, 0.4, 3) - 0.5;
                plain(0.97 + 0.08 * fine + 0.10 * heather, 0.04 * fine + 0.05 * coarse)
            }
            Cloth::Denim => denim(reps, u, v),
            Cloth::Canvas => {
                let p = TILE / 14.0;
                let (i, fu) = cell(u / p);
                let (j, fv) = cell(v / p);
                let warp_up = (i + j).rem_euclid(2) == 0;
                let across = if warp_up { fu } else { fv };
                let along = if warp_up { fv } else { fu };
                let bump = (PI * across).sin().max(0.0).powf(0.7) * (0.7 + 0.3 * (PI * along).sin());
                // Slubs: each yarn a little lighter or darker along its run.
                let yarn = if warp_up { i.rem_euclid(14 * reps) } else { 14 * reps + j.rem_euclid(14 * reps) };
                let slub = vnoise(reps, 0.0, if warp_up { v } else { u }, 2.0, 40 + yarn as u32) - 0.5;
                plain(0.86 + 0.16 * bump + 0.10 * slub, 0.09 * bump)
            }
            Cloth::Pique => {
                // Cells in staggered rows, each a little cushion with a
                // hollow in it.
                let (pu, pv) = (TILE / 8.0, TILE / 10.0);
                let (j, fv) = cell(v / pv);
                let (i, fu) = cell(u / pu + if j.rem_euclid(2) == 1 { 0.5 } else { 0.0 });
                let (du, dv) = (fu - 0.5, fv - 0.5);
                let r2 = (du * du) / 0.3 + (dv * dv) / 0.38;
                let cushion = (1.0 - r2).max(0.0).sqrt();
                let hollow = (-(du * du + dv * dv) / 0.012).exp();
                let h = cushion - 0.18 * hollow;
                let tone = hash(i.rem_euclid(8 * reps) as u32, j.rem_euclid(10 * reps) as u32, 21) - 0.5;
                plain(0.82 + 0.2 * h + 0.04 * tone, 0.14 * h)
            }
            Cloth::Rib => {
                let (m, h) = rib(u, v);
                plain(m, h)
            }
            Cloth::Terry => {
                // Loops: small bumps scattered on a grid, each a bit off
                // its place, over a soft unevenness.
                let s = 0.5;
                let (i, fu) = cell(u / s);
                let (j, fv) = cell(v / s);
                let mut best = 0.0f32;
                for (di, dj) in [(0, 0), (1, 0), (0, 1), (1, 1), (-1, 0), (0, -1), (-1, -1), (1, -1), (-1, 1)] {
                    let (ci, cj) = ((i + di).rem_euclid(16 * reps) as u32, (j + dj).rem_euclid(16 * reps) as u32);
                    let ox = di as f32 + 0.2 + 0.6 * hash(ci, cj, 31);
                    let oy = dj as f32 + 0.2 + 0.6 * hash(ci, cj, 32);
                    let d2 = ((fu - ox).powi(2) + (fv - oy).powi(2)) / 0.45;
                    best = best.max((1.0 - d2).max(0.0));
                }
                let clump = vnoise(reps, u, v, 2.0, 33) - 0.5;
                plain(0.78 + 0.24 * best + 0.08 * clump, 0.18 * best + 0.06 * clump)
            }
            Cloth::Twill => {
                // 2/1 twill, fine: warp over two wefts, under one.
                // (A multiple of three, or the twill breaks where tiles meet.)
                let p = TILE / 33.0;
                let (i, fu) = cell(u / p);
                let (j, fv) = cell(v / p);
                let warp_up = (i + j).rem_euclid(3) != 0;
                let across = if warp_up { fu } else { fv };
                let bump = (PI * across).sin().max(0.0).powf(0.6);
                plain(0.84 + 0.18 * bump - if warp_up { 0.0 } else { 0.05 }, 0.05 * bump)
            }
        }
    }
}

/// How much of a fabric's detail to draw at `px_per_mm`.
pub fn detail_at(pitch: f32, px_per_mm: f32) -> f32 {
    smoothstep(2.5, 5.5, pitch * px_per_mm)
}

pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn cell(x: f32) -> (i32, f32) {
    let f = x.floor();
    (f as i32, x - f)
}

/// The face of a knit, `wales` stitches across a tile and `courses` up it:
/// each a V of two slanting legs, its point tucked into the V below.
/// Brightness multiplier, and height from 0 to 1.
fn knit(reps: i32, u: f32, v: f32, wales: i32, courses: i32) -> (f32, f32) {
    let (pw, pc) = (TILE / wales as f32, TILE / courses as f32);
    let (i, fu) = cell(u / pw);
    let (j, fv) = cell(v / pc);
    let tone = hash(i.rem_euclid(wales * reps) as u32, j.rem_euclid(courses * reps) as u32, 7) - 0.5;
    // One side of the wale, the other being its mirror image.
    let x = (fu - 0.5).abs();
    let (mut best, mut ply) = (0.0f32, 0.0f32);
    for k in -1..=1 {
        let y = fv - 0.5 - k as f32;
        // Along the leg (leaning out toward the top), and across it.
        let across = (x - 0.25 + 0.17 * y) / 0.23;
        let along = y / 0.86;
        let d = 1.0 - across * across - along.powi(4);
        // (The one above lies over the top of the one below.)
        let h = d.max(0.0).sqrt() * (0.86 + 0.14 * along);
        if h > best {
            best = h;
            ply = 0.5 + 0.5 * (2.0 * PI * (1.3 * y + 0.35 * across)).cos();
        }
    }
    let m = 0.52 + 0.48 * best.powf(0.6) + 0.05 * best * (ply - 0.5) + 0.05 * tone;
    (m, best * (0.93 + 0.07 * ply))
}

/// A plain weave of `n` yarns a tile each way (an even number), `uneven`
/// in shade from yarn to yarn and along each. Brightness multiplier, and
/// height from 0 to 1.
fn woven(reps: i32, u: f32, v: f32, n: i32, uneven: f32) -> (f32, f32) {
    let p = TILE / n as f32;
    let (i, fu) = cell(u / p);
    let (j, fv) = cell(v / p);
    let warp_up = (i + j).rem_euclid(2) == 0;
    let (across, along) = if warp_up { (fu, fv) } else { (fv, fu) };
    let h = (PI * across).sin().max(0.0).powf(0.7) * (0.65 + 0.35 * (PI * along).sin());
    let yarn = if warp_up { i.rem_euclid(n * reps) } else { n * reps + j.rem_euclid(n * reps) } as u32;
    let run = vnoise(reps, 0.0, if warp_up { v } else { u }, 1.6, 200 + yarn) - 0.5;
    let tone = 0.5 * (hash(yarn, 0, 199) - 0.5) + 0.5 * run;
    (0.78 + 0.22 * h + uneven * tone, h)
}

/// Cells of uneven size, `n` a tile each way: how far a point is from its
/// cell's edge (0 on it), in cells.
fn grain(reps: i32, u: f32, v: f32, n: i32) -> f32 {
    let (i, fu) = cell(u / TILE * n as f32);
    let (j, fv) = cell(v / TILE * n as f32);
    let (mut first, mut second) = (f32::MAX, f32::MAX);
    for dj in -2..=2 {
        for di in -2..=2 {
            let (ci, cj) = ((i + di).rem_euclid(n * reps) as u32, (j + dj).rem_euclid(n * reps) as u32);
            let x = di as f32 + 0.1 + 0.8 * hash(ci, cj, 142) - fu;
            let y = dj as f32 + 0.1 + 0.8 * hash(ci, cj, 143) - fv;
            let d = x.hypot(y);
            if d < first {
                (first, second) = (d, first);
            } else if d < second {
                second = d;
            }
        }
    }
    second - first
}

/// Fine fibres lying every which way, from 0 to 1.
fn fibres(reps: i32, u: f32, v: f32) -> f32 {
    // (Curled: straight ones would cross into a grid.)
    let curl = |seed| 0.5 * (vnoise(reps, u, v, 0.8, seed) - 0.5) + 0.2 * (vnoise(reps, u, v, 0.4, seed + 1) - 0.5);
    let (u, v) = (u + curl(90), v + curl(92));
    let (p, q) = (u + v, u - v);
    let a = anoise(reps, u, v, 0.06, 0.7, 80) + anoise(reps, u, v, 0.7, 0.06, 81);
    let b = anoise(reps, p, q, 0.08, 1.0, 82) + anoise(reps, p, q, 1.0, 0.08, 83);
    ((a + b) / 4.0 - 0.5) * 1.6 + 0.5
}

/// Indigo warp floating over three white wefts, stepping one each row.
/// Each float is rounded at its ends and its fibres twist a little, which
/// is what draws twill's diagonal lines.
fn denim(reps: i32, u: f32, v: f32) -> Texel {
    let p = TILE / 24.0;
    let (i, fu) = cell(u / p);
    let (j, fv) = cell(v / p);
    let phase = (i + j).rem_euclid(4);
    // Ring-spun warp: each yarn's own shade, varying along it.
    let yarn = i.rem_euclid(24 * reps) as u32;
    let slub = 0.6 * (hash(yarn, 0, 5) - 0.5) + 0.4 * (vnoise(reps, 0.0, v, 2.0, 100 + yarn) - 0.5);
    if phase != 0 {
        // How far along its three-row float this point is.
        let t = ((phase - 1) as f32 + fv) / 3.0;
        let round = (PI * t).sin().max(0.0).powf(0.35);
        let across = (PI * fu).sin().max(0.0).powf(0.6);
        // Twist: fibre lines slant across the yarn.
        let twist = 0.5 + 0.5 * (2.0 * PI * (fu * 1.5 + t * 3.0 * 0.8)).cos();
        let h = across * round;
        Texel { mult: (0.62 + 0.42 * h + 0.06 * twist) * (1.0 + 0.35 * slub), weft: 0.0, h: 0.08 * h }
    } else {
        let across = (PI * fv).sin().max(0.0).powf(0.6);
        let ends = (PI * fu).sin().max(0.0).powf(0.3);
        let h = across * ends;
        Texel { mult: 0.3 + 0.3 * h, weft: 1.0, h: 0.05 * h }
    }
}

/// Rib knit for collars and cuffs: raised wales `across` mm apart.
/// Brightness multiplier and height.
pub fn rib(across: f32, along: f32) -> (f32, f32) {
    let (_, fa) = cell(across / (TILE / 7.0));
    let (_, fl) = cell(along / (TILE / 11.0));
    let wale = (PI * fa).sin().max(0.0).powf(0.8);
    let course = 0.75 + 0.25 * (PI * fl).sin();
    (0.80 + 0.22 * wale * course, 0.16 * wale * course)
}

fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut n = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(2_246_822_519));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    (n ^ (n >> 16)) as f32 / u32::MAX as f32
}

/// Smooth value noise with cells `size` mm across, repeating every
/// `reps` tiles.
fn vnoise(reps: i32, u: f32, v: f32, size: f32, seed: u32) -> f32 {
    anoise(reps, u, v, size, size, seed)
}

/// [`vnoise`] with cells `su` mm wide and `sv` high.
fn anoise(reps: i32, u: f32, v: f32, su: f32, sv: f32, seed: u32) -> f32 {
    let span = TILE * reps as f32;
    // (A whole number in a tile, for the same cells however many it is.)
    let cells = |s: f32| if s > TILE { (span / s).round().max(1.0) as i32 } else { (TILE / s).round() as i32 * reps };
    let (nu, nv) = (cells(su), cells(sv));
    let (i, fu) = cell(u * nu as f32 / span);
    let (j, fv) = cell(v * nv as f32 / span);
    let at = |a: i32, b: i32| hash(a.rem_euclid(nu) as u32, b.rem_euclid(nv) as u32, seed);
    let (su, sv) = (fu * fu * (3.0 - 2.0 * fu), fv * fv * (3.0 - 2.0 * fv));
    let top = at(i, j) + (at(i + 1, j) - at(i, j)) * su;
    let bot = at(i, j + 1) + (at(i + 1, j + 1) - at(i, j + 1)) * su;
    top + (bot - top) * sv
}

/// Where the light comes from: the top left, as on the thread.
const LIGHT: [f32; 3] = [-0.42, -0.6, 0.68];

/// How much light a surface with height gradient `g` catches: 1 lying flat.
fn light(g: [f32; 2]) -> f32 {
    let n = (g[0] * g[0] + g[1] * g[1] + 1.0).sqrt();
    let len = LIGHT.map(|v| v * v).iter().sum::<f32>().sqrt();
    let flat = LIGHT[2] / len;
    ((-g[0] * LIGHT[0] - g[1] * LIGHT[1] + LIGHT[2]) / n / len).max(0.0) / flat
}

/// How much more light a shiny surface with height gradient `g` mirrors to
/// the eye than one lying flat.
fn highlight(g: [f32; 2]) -> f32 {
    (mirrored(g) - mirrored([0.0; 2])).max(0.0)
}

/// How much of the light it mirrors at all, from 0 to 1.
fn mirrored(g: [f32; 2]) -> f32 {
    let len = LIGHT.map(|v| v * v).iter().sum::<f32>().sqrt();
    // Halfway between the light and the eye, which looks straight down.
    let half = [LIGHT[0] / len, LIGHT[1] / len, LIGHT[2] / len + 1.0];
    let size = half.map(|v| v * v).iter().sum::<f32>().sqrt();
    let n = (g[0] * g[0] + g[1] * g[1] + 1.0).sqrt();
    ((-g[0] * half[0] - g[1] * half[1] + half[2]) / n / size).max(0.0).powi(24)
}

/// What a cloth comes to overall: every [`tile`] of it is made to the same
/// measure, so that none looks lighter or darker than another.
#[derive(Clone, Copy, Debug)]
pub struct Tone {
    /// The brightest shade that isn't cut off, dyed and (denim's) weft.
    most: f32,
    weft: f32,
    /// The strongest highlight.
    spec: f32,
    /// The darkest and lightest `tint` there is.
    lo: f32,
    hi: f32,
    /// The average `tint` where the cloth takes the color (not the weft).
    pub dyed: f32,
    /// The average `tint` and `glow`: what's seen from too far to make out
    /// the weave.
    pub mean: (f32, f32),
}

fn srgb(v: f32) -> f32 {
    v.max(0.0).powf(1.0 / 2.2)
}

/// How light a point looks, its slope `g` lit. (Softened: slopes are steep,
/// and stitches have to stand out from them.)
fn shade(t: &Texel, g: [f32; 2]) -> f32 {
    t.mult * (0.5 + 0.5 * light(g).min(1.6))
}

impl Tone {
    pub fn of(cloth: Cloth) -> Tone {
        let n = 256;
        let mut seen = Vec::with_capacity(n * n);
        points(cloth, 1, n, 0..n, |t, g| seen.push((*t, g)));
        let dyed = |t: &Texel| t.weft < 0.5;
        // As bright as it gets, but for the few brightest points (which
        // would leave the rest of a white cloth gray).
        let mut shades: Vec<f32> = seen.iter().filter(|(t, _)| dyed(t)).map(|(t, g)| shade(t, *g)).collect();
        shades.sort_by(f32::total_cmp);
        let most = shades.get(shades.len() * 9 / 10).copied().unwrap_or(1.0).max(1e-6);
        let weft = seen.iter().map(|(t, g)| shade(t, *g) * t.weft).fold(1e-6, f32::max);
        let spec = seen.iter().map(|(_, g)| highlight(*g)).fold(0.05, f32::max);
        let mut tone = Tone {
            // (Shiny cloth is a little darker, so a white one's highlights
            // show.)
            most: most * (1.0 + 0.2 * cloth.shine()),
            weft,
            spec,
            lo: 0.0,
            hi: 1.0,
            dyed: 1.0,
            mean: (1.0, 0.0),
        };
        let tints: Vec<f32> =
            seen.iter().filter(|(t, _)| dyed(t)).map(|(t, g)| tone.tint_glow(cloth, t, *g).0).collect();
        tone.lo = tints.iter().copied().fold(1.0, f32::min);
        tone.hi = tints.iter().copied().fold(0.0, f32::max);
        tone.dyed = tints.iter().sum::<f32>() / tints.len().max(1) as f32;
        let sum = seen.iter().map(|(t, g)| tone.tint_glow(cloth, t, *g)).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
        tone.mean = (sum.0 / seen.len() as f32, sum.1 / seen.len() as f32);
        tone
    }

    /// A point's tint and glow (see [`Tile`]).
    fn tint_glow(&self, cloth: Cloth, t: &Texel, g: [f32; 2]) -> (f32, f32) {
        let s = shade(t, g);
        let tint = srgb(s * (1.0 - t.weft) / self.most).min(1.0);
        // The lit side of the yarns.
        let lit = ((tint - self.lo) / (self.hi - self.lo).max(1e-3)).clamp(0.0, 1.0).powi(2);
        let glow = if cloth.has_weft() {
            // The weft, and a little of the warp's sheen.
            t.weft * srgb(s / self.weft) + (1.0 - t.weft) * 0.15 * lit
        } else if cloth.shine() > 0.0 {
            0.25 * lit + 0.75 * highlight(g) / self.spec
        } else {
            lit
        };
        (tint, glow.min(1.0))
    }
}

/// The points of rows `rows` of a piece of `cloth` `reps` tiles across and
/// `n` points a side, each with its slope.
fn points(cloth: Cloth, reps: i32, n: usize, rows: std::ops::Range<usize>, mut each: impl FnMut(&Texel, [f32; 2])) {
    let step = TILE * reps as f32 / n as f32;
    let row = |j: i64| -> Vec<Texel> {
        let v = (j as f32 + 0.5) * step;
        (0..n).map(|i| cloth.at(reps, (i as f32 + 0.5) * step, v)).collect()
    };
    let (mut up, mut here) = (row(rows.start as i64 - 1), row(rows.start as i64));
    for j in rows {
        let down = row(j as i64 + 1);
        for i in 0..n {
            let g = [
                (here[(i + 1) % n].h - here[(i + n - 1) % n].h) / (2.0 * step),
                (down[i].h - up[i].h) / (2.0 * step),
            ];
            each(&here[i], g);
        }
        (up, here) = (here, down);
    }
}

/// A repeating picture of a cloth, good for any color: what's seen is
/// `color × tint + glow`, in sRGB values from 0 to 255. `tint` is the
/// cloth's own light and shade; `glow` doesn't take the color (denim's
/// white weft; on the others, the light the raised fibres catch, for dark
/// cloth, whose shade doesn't show; and on shiny ones, their highlights).
pub struct Tile {
    /// Pixels a side.
    pub n: usize,
    pub tint: Vec<u8>,
    pub glow: Vec<u8>,
}

/// The finest a tile is, pixels a millimeter.
pub const FINEST: f32 = 64.0;

/// `cloth`, `reps` tiles of it across, in `n` pixels a side: made on up to
/// `threads` threads. Below [`FINEST`], each pixel is the average of four
/// points (or fine yarns would shimmer).
pub fn tile(cloth: Cloth, tone: &Tone, reps: i32, n: usize, threads: usize) -> Tile {
    let fine = if n as f32 / (TILE * reps as f32) < FINEST { 2 } else { 1 };
    let (mut tint, mut glow) = (vec![0u8; n * n], vec![0u8; n * n]);
    let rows = n.div_ceil(threads.max(1));
    let part = |from: usize, tint: &mut [u8], glow: &mut [u8]| {
        let count = tint.len() / n;
        let mut sums = vec![(0.0f32, 0.0f32); n];
        let mut k = 0;
        points(cloth, reps, n * fine, from * fine..(from + count) * fine, |t, g| {
            let (a, b) = tone.tint_glow(cloth, t, g);
            let sum = &mut sums[k % (n * fine) / fine];
            *sum = (sum.0 + a, sum.1 + b);
            k += 1;
            if k % (n * fine * fine) == 0 {
                let at = (k / (n * fine * fine) - 1) * n;
                let byte = |v: f32| (v / (fine * fine) as f32 * 255.0).round().clamp(0.0, 255.0) as u8;
                for (i, s) in sums.iter_mut().enumerate() {
                    (tint[at + i], glow[at + i]) = (byte(s.0), byte(s.1));
                    *s = (0.0, 0.0);
                }
            }
        });
    };
    std::thread::scope(|s| {
        for (i, (t, g)) in tint.chunks_mut(rows * n).zip(glow.chunks_mut(rows * n)).enumerate() {
            let part = &part;
            s.spawn(move || part(i * rows, t, g));
        }
    });
    Tile { n, tint, glow }
}

/// How far across [`folds`] and [`sheen`] are before it repeats, mm.
pub const FOLDS: f32 = 240.0;

/// The broad, soft unevenness of cloth that's lying down (0 to 255), `n`
/// pixels a side: too big for a tile, where it would be seen to repeat.
pub fn folds(n: usize) -> Vec<u8> {
    let (reps, step) = ((FOLDS / TILE) as i32, FOLDS / n as f32);
    (0..n * n)
        .map(|k| {
            let (u, v) = ((k % n) as f32 * step, (k / n) as f32 * step);
            let f = 0.65 * vnoise(reps, u, v, 24.0, 150) + 0.35 * vnoise(reps, u, v, 10.0, 151);
            (smoothstep(0.15, 0.85, f) * 255.0).round() as u8
        })
        .collect()
}

/// The light along the long folds of a shiny cloth (0 to 255), `n` pixels
/// a side.
pub fn sheen(n: usize) -> Vec<u8> {
    let (reps, step) = ((FOLDS / TILE) as i32, FOLDS / n as f32);
    (0..n * n)
        .map(|k| {
            let (u, v) = ((k % n) as f32 * step, (k / n) as f32 * step);
            // Leaning bands, wandering and uneven in strength.
            let wander = 1.3 * vnoise(reps, u, v, 80.0, 160) + 0.35 * vnoise(reps, u, v, 40.0, 161);
            let band = 0.5 + 0.5 * (2.0 * PI * ((7.0 * u + 3.0 * v) / FOLDS + wander)).sin();
            let strength = 0.35 + 0.65 * vnoise(reps, u, v, 60.0, 162);
            (band.powi(2) * strength * 255.0).round() as u8
        })
        .collect()
}

/// How much darker `cloth` gets across its [`folds`], from 0 to 1.
pub fn folds_on(cloth: Cloth) -> f32 {
    match cloth {
        Cloth::Satin | Cloth::Denim | Cloth::Leather => 0.05,
        _ => 0.025,
    }
}

/// How brightly `cloth`'s [`sheen`] shows, from 0 to 1.
pub fn sheen_on(cloth: Cloth) -> f32 {
    if cloth == Cloth::Satin { 0.24 } else { 0.0 }
}

/// How strongly a cloth's [`Tile::glow`] shows on `color` (sRGB).
pub fn glow_on(cloth: Cloth, color: [u8; 3]) -> f32 {
    let [r, g, b] = color.map(|v| v as f32 / 255.0);
    let luma = 0.3 * r + 0.59 * g + 0.11 * b;
    if cloth.has_weft() {
        // (Never so white that it hides thread on a dark cloth, nor dirty
        // on a white one.)
        return 0.35 + 0.6 * luma;
    }
    let matt = 0.17 * (1.0 - smoothstep(0.0, 0.45, luma));
    matt.max(0.25 * cloth.shine())
}

/// The color to tint a tile with (`mean`: its [`Tone::dyed`]) for it to look
/// `color` overall: a little lighter, as far as that goes without changing
/// its hue.
pub fn lifted(color: [u8; 3], mean: f32) -> [u8; 3] {
    let most = color.into_iter().max().unwrap_or(0).max(1) as f32;
    let k = (1.0 / mean.max(0.1)).min(255.0 / most);
    color.map(|v| (v as f32 * k).round().min(255.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cloth_meets_itself_at_its_edges_and_only_there() {
        for cloth in Cloth::ALL {
            for reps in [1, 2, 4] {
                let span = TILE * reps as f32;
                for (u, v) in [(0.13, 0.71), (3.3, 5.9), (7.77, 0.02)] {
                    let a = cloth.at(reps, u, v);
                    // (Each way by itself: a twill that's broken at the
                    // edge still meets itself along the diagonal.)
                    for b in [cloth.at(reps, u + span, v), cloth.at(reps, u, v + span)] {
                        assert!((a.h - b.h).abs() < 2e-3, "{cloth:?} height");
                        assert!((a.mult - b.mult).abs() < 5e-3, "{cloth:?} brightness");
                        assert!((a.weft - b.weft).abs() < 1e-3, "{cloth:?} weft");
                    }
                }
            }
            // Within a bigger piece, no tile is the same as the next.
            let apart = (0..200).map(|k| k as f32 * 0.037).map(|x| {
                (cloth.at(4, x, 2.0 * x).mult - cloth.at(4, x + TILE, 2.0 * x).mult).abs()
            });
            assert!(apart.sum::<f32>() / 200.0 > 0.005, "{cloth:?} repeats every tile");
        }
    }

    /// However it's divided between threads, a tile is the same, and its
    /// bigger pieces are as light as its small ones.
    #[test]
    fn tiles_are_alike_at_every_size() {
        for cloth in Cloth::ALL {
            let tone = Tone::of(cloth);
            let one = tile(cloth, &tone, 1, 128, 1);
            let four = tile(cloth, &tone, 1, 128, 3);
            assert!(one.tint == four.tint && one.glow == four.glow, "{cloth:?}");
            let mean = |t: &Tile| t.tint.iter().map(|&v| v as f32).sum::<f32>() / t.tint.len() as f32;
            let wide = tile(cloth, &tone, 4, 256, 4);
            assert!((mean(&one) - mean(&wide)).abs() < 8.0, "{cloth:?}: {} {}", mean(&one), mean(&wide));
        }
    }

    #[test]
    fn names_are_unique_and_read_back() {
        for c in Cloth::ALL {
            assert_eq!(Cloth::by_name(c.name()), Some(c));
        }
        assert_eq!(Cloth::by_name("velvet"), None);
    }

    /// Black, white and bright cloth all show their weave, and none so
    /// strongly that it competes with the thread.
    #[test]
    fn the_weave_shows_in_every_color() {
        for cloth in Cloth::ALL {
            let tone = Tone::of(cloth);
            let t = tile(cloth, &tone, 1, 256, 4);
            let mean = tone.dyed;
            for color in [[0, 0, 0], [20, 20, 24], [255, 255, 255], [220, 20, 30], [20, 60, 220], [250, 210, 0]] {
                let base = lifted(color, mean).map(|v| v as f32);
                let glow = 255.0 * glow_on(cloth, color);
                let ch = (0..3).max_by(|&a, &b| base[a].total_cmp(&base[b])).unwrap();
                let seen: Vec<f32> = t.tint.iter().zip(&t.glow).map(|(&a, &b)| ((base[ch] * a as f32 + glow * b as f32) / 255.0).min(255.0)).collect();
                let m = seen.iter().sum::<f32>() / seen.len() as f32;
                let dev = (seen.iter().map(|v| (v - m).powi(2)).sum::<f32>() / seen.len() as f32).sqrt();
                assert!(dev > 2.0, "{cloth:?} on {color:?}: {dev:.1} is flat");
                assert!(cloth.has_weft() || dev < 35.0, "{cloth:?} on {color:?}: {dev:.1} is harsh");
            }
        }
    }
}
