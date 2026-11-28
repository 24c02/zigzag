//! Comparing the stitch renderers (OpenGL and wgpu, see `gpu`) in the real
//! window. Off unless the studio is started with `ZIGZAG_BENCH=<mode>`:
//!
//! - `pan`: the view pans in a circle and zooms in and out, every frame;
//! - `player`: the stitch player runs through the design, over and over;
//! - `upload`: as `pan`, every block uploaded to the GPU again each frame
//!   (the cost of a new plan, every frame).
//!
//! Frames aren't paced by the display while it runs (no vsync), so their
//! times are what the CPU and GPU take. Once the first stitches are drawn
//! and a second has passed, it measures for `ZIGZAG_BENCH_SECS` (default
//! 8), prints one `bench:` line on stderr and quits. `ZIGZAG_GPU_REPEAT=n`
//! draws the stitches n times a frame, so the GPU's share shows.

use crate::app::Studio;
use eframe::egui;
use std::time::{Duration, Instant};

/// Frames go as fast as they can (the bench is on).
/// (`ZIGZAG_VSYNC=1` keeps the display's pacing for a bench; `=0` drops
/// it without one.)
pub fn unpaced() -> bool {
    match std::env::var("ZIGZAG_VSYNC").as_deref() {
        Ok("0") => true,
        Ok("1") => false,
        _ => std::env::var_os("ZIGZAG_BENCH").is_some(),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Pan,
    Player,
    Upload,
}

pub struct RenderBench {
    mode: Mode,
    secs: f64,
    /// When measuring starts (after the warm-up), and the view then.
    start: Option<(Instant, crate::canvas::View)>,
    last: Option<Instant>,
    frames: Vec<f64>,
    cpu: Vec<f64>,
    paint: Vec<f64>,
    upload_ms: f64,
    upload_bytes: u64,
    done: bool,
}

impl RenderBench {
    pub fn from_env() -> Option<Self> {
        let mode = match std::env::var("ZIGZAG_BENCH").ok()?.as_str() {
            "player" => Mode::Player,
            "upload" => Mode::Upload,
            _ => Mode::Pan,
        };
        Some(RenderBench {
            mode,
            secs: std::env::var("ZIGZAG_BENCH_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(8.0),
            start: None,
            last: None,
            frames: Vec::new(),
            cpu: Vec::new(),
            paint: Vec::new(),
            upload_ms: 0.0,
            upload_bytes: 0,
            done: false,
        })
    }

    /// Once a frame, before the UI: move the view or the player, and
    /// record the frame before.
    pub fn tick(&mut self, s: &mut Studio, ctx: &egui::Context, cpu: Option<f32>) {
        ctx.request_repaint();
        if self.done {
            return;
        }
        let now = Instant::now();
        let Some(first) = crate::gpu::bench::first_stitches() else {
            if crate::gpu::bench::since_start() > Duration::from_secs(60) {
                self.done = true;
                eprintln!(
                    "bench: no stitches drawn on the GPU in 60 s ({}; status: {})",
                    if s.gpu.is_some() {
                        "GPU renderer made"
                    } else {
                        "no GPU renderer"
                    },
                    s.status
                );
                std::process::exit(0);
            }
            return;
        };
        let (start, view) = match self.start {
            Some(v) => v,
            None => {
                // A second to settle (the plan in, the view fitted).
                if crate::gpu::bench::since_start() < first + Duration::from_secs(1) {
                    return;
                }
                crate::gpu::bench::take();
                crate::gpu::bench::take_gpu();
                self.start = Some((now, s.view));
                self.last = Some(now);
                (now, s.view)
            }
        };
        let (bytes, upload, paint) = crate::gpu::bench::take();
        if let Some(l) = self.last.replace(now)
            && now > start
        {
            self.frames.push((now - l).as_secs_f64() * 1e3);
            self.cpu.push(cpu.unwrap_or(0.0) as f64 * 1e3);
            self.paint.push(paint.as_secs_f64() * 1e3);
            self.upload_ms += upload.as_secs_f64() * 1e3;
            self.upload_bytes += bytes;
        }
        let t = (now - start).as_secs_f64();
        if t >= self.secs {
            self.done = true;
            self.report(s);
            std::process::exit(0);
        }
        match self.mode {
            Mode::Pan | Mode::Upload => {
                // A circle a quarter of the view across, in 2 s; zoom 0.6×
                // to 1.6× and back in 3 s.
                let w = ctx.content_rect().width() as f64 / view.scale as f64 * 10.0;
                let a = t * std::f64::consts::TAU / 2.0;
                s.view.center = zigzag::geom::P {
                    x: view.center.x + 0.12 * w * a.cos(),
                    y: view.center.y + 0.12 * w * a.sin(),
                };
                let z = 1.1 + 0.5 * (t * std::f64::consts::TAU / 3.0).sin();
                s.view.scale = view.scale * z as f32;
                if self.mode == Mode::Upload
                    && let Some(g) = &s.gpu
                {
                    g.borrow_mut().forget_all();
                }
            }
            Mode::Player => {
                // The whole design in 4 s, then again.
                let total = s.design.stitch_count().max(1);
                let p = ((t / 4.0).fract() * total as f64) as usize;
                s.player = Some(p.max(1));
            }
        }
    }

    fn report(&self, s: &Studio) {
        let (gpu, gpu_n) = crate::gpu::bench::take_gpu();
        let mut f = self.frames.clone();
        f.sort_by(f64::total_cmp);
        let n = f.len().max(1);
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        let pct = |p: f64| f.get(((n - 1) as f64 * p) as usize).copied().unwrap_or(0.0);
        let renderer = match &s.gpu {
            Some(g) => g.borrow().backend_name(),
            None => "CPU",
        };
        let gpu_mb = s
            .gpu
            .as_ref()
            .map(|g| g.borrow().bytes() as f64 / 1e6)
            .unwrap_or(0.0);
        let mode = match self.mode {
            Mode::Pan => "pan",
            Mode::Player => "player",
            Mode::Upload => "upload",
        };
        eprintln!(
            "bench: renderer={renderer} mode={mode} repeat={} stitches={} blocks={} gpu_mb={gpu_mb:.2} first_ms={:.0} frames={} mean_ms={:.3} median_ms={:.3} p95_ms={:.3} max_ms={:.3} fps={:.1} cpu_ms={:.3} paint_cpu_ms={:.3} upload_ms_per_frame={:.3} upload_mb_per_frame={:.2} gpu_ms={:.3} gpu_samples={}",
            crate::gpu::bench::repeat(),
            s.design.stitch_count(),
            s.design.blocks.len(),
            crate::gpu::bench::first_stitches()
                .map(|d| d.as_secs_f64() * 1e3)
                .unwrap_or(-1.0),
            f.len(),
            mean(&f),
            pct(0.5),
            pct(0.95),
            f.last().copied().unwrap_or(0.0),
            1e3 / mean(&f).max(1e-9),
            mean(&self.cpu),
            mean(&self.paint),
            self.upload_ms / n as f64,
            self.upload_bytes as f64 / 1e6 / n as f64,
            gpu.as_secs_f64() * 1e3 / gpu_n.max(1) as f64,
            gpu_n,
        );
    }
}
