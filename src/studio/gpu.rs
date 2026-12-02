//! Stitches drawn by the GPU.
//!
//! Each color block's thread segments go into a vertex buffer once, in
//! design units, and stay there until the block changes (a new plan).
//! Every frame is then a handful of uniforms per block: panning, zooming,
//! dragging and scaling never touch the stitch data, and the stitch player
//! just draws fewer instances. The shader turns each segment into a quad
//! of the thread's width and shades it like a round thread (or a thin
//! contrasting line, in the Lines view), with antialiased edges.
//!
//! This module is the part both renderers share: which blocks are on the
//! GPU, and what each frame draws ([`FrameDraw`]). The drawing itself is
//! [`opengl`] (glow, GLSL) or, with the `wgpu` feature and
//! `ZIGZAG_RENDERER=wgpu`, [`webgpu`] (wgpu, WGSL: Metal, Vulkan, DX12),
//! which has no OpenGL in it, for the iPad.
//!
//! The painter's [`crate::canvas::draw_design_cached`] remains for the
//! tests (no GPU there) and for a context without the needed GL.

mod opengl;
#[cfg(feature = "wgpu")]
mod webgpu;

use crate::canvas::{DrawOptions, StitchView, View, color32, contrasting};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use zigzag::design::Design;
use zigzag::geom::P;

/// Frames a block's buffers may go unused before they're freed.
const KEEP_FRAMES: u64 = 240;

/// The GPU side of the stitch renderer: owned by the studio, shared with
/// each frame's paint callback.
pub struct StitchGpu {
    backend: Backend,
    /// Per slot (the design, the design as sent to the machine): each
    /// block's content hash, for the plan generation it was hashed from.
    keys: Vec<Option<(u64, Vec<u64>)>>,
}

enum Backend {
    Gl(Arc<Mutex<opengl::GlState>>),
    #[cfg(feature = "wgpu")]
    Wgpu(Arc<Mutex<webgpu::WgpuState>>),
}

/// The blocks on the GPU, `B` being a backend's buffers for one.
struct Store<B> {
    blocks: HashMap<u64, Resident<B>>,
    /// Uploaded on the render thread at the next paint: (key, the frame
    /// it was last wanted, its segments and points).
    pending: Vec<(u64, u64, Vec<f32>, Vec<f32>)>,
    /// Upload every block again at the next paint (the upload bench).
    flush: bool,
}

struct Resident<B> {
    bufs: B,
    n_segs: u32,
    n_pts: u32,
    used: u64,
}

impl<B> Store<B> {
    fn new() -> Self {
        Store {
            blocks: HashMap::new(),
            pending: Vec::new(),
            flush: false,
        }
    }

    /// This frame draws block `key`: keep it, or have it uploaded.
    fn want(&mut self, key: u64, blk: &zigzag::design::Block, frame: u64) {
        if let Some(b) = self.blocks.get_mut(&key)
            && !self.flush
        {
            b.used = frame;
        } else if let Some(p) = self.pending.iter_mut().find(|p| p.0 == key) {
            p.1 = frame;
        } else {
            let (segs, pts) = block_data(blk);
            self.pending.push((key, frame, segs, pts));
        }
    }

    /// Before a frame's wants: uploads waiting while no paint ran (a canvas
    /// hidden, say) that no frame since wanted are dropped, so a design
    /// changing meanwhile doesn't pile up its every version.
    fn drop_unwanted(&mut self, frame: u64) {
        self.pending.retain(|p| p.1 + 2 >= frame);
    }

    /// Block `key` is the design's but not drawn this frame (the player
    /// hasn't reached it, or it's hidden): kept if it's here, not uploaded.
    fn keep(&mut self, key: u64, frame: u64) {
        if let Some(b) = self.blocks.get_mut(&key) {
            b.used = frame;
        }
    }

    /// On the render thread: make the pending blocks' buffers (`make`),
    /// and hand blocks unused for a while to `free`.
    fn sync(
        &mut self,
        frame: u64,
        mut make: impl FnMut(&[f32], &[f32]) -> Option<B>,
        mut free: impl FnMut(B),
    ) {
        let pending = std::mem::take(&mut self.pending);
        if std::mem::take(&mut self.flush) {
            for (_, b) in self.blocks.drain() {
                free(b.bufs);
            }
        }
        if !pending.is_empty() {
            let at = std::time::Instant::now();
            let mut bytes = 0;
            for (key, _, segs, pts) in pending {
                let Some(bufs) = make(&segs, &pts) else {
                    continue;
                };
                bytes += 4 * (segs.len() + pts.len());
                self.blocks.insert(
                    key,
                    Resident {
                        bufs,
                        n_segs: (segs.len() / 4) as u32,
                        n_pts: (pts.len() / 2) as u32,
                        used: frame,
                    },
                );
            }
            bench::uploaded(bytes, at.elapsed());
        }
        let stale: Vec<u64> = self
            .blocks
            .iter()
            .filter(|(_, b)| b.used + KEEP_FRAMES < frame)
            .map(|(k, _)| *k)
            .collect();
        for k in stale {
            if let Some(b) = self.blocks.remove(&k) {
                free(b.bufs);
            }
        }
    }

    /// Bytes of stitch data on the GPU.
    fn bytes(&self) -> usize {
        self.blocks
            .values()
            .map(|b| 16 * b.n_segs as usize + 8 * b.n_pts as usize)
            .sum()
    }
}

/// One block's draw for a frame.
struct Cmd {
    key: u64,
    /// Segments (and points) to draw: fewer than the block has when the
    /// player is part way through it.
    segs: u32,
    pts: u32,
    color: [f32; 4],
    /// Design → canvas points: linear part (column major) and origin.
    lin: [f32; 4],
    origin: [f32; 2],
}

struct FrameDraw {
    cmds: Vec<Cmd>,
    size: [f32; 2],
    ppp: f32,
    /// Half the thread width, points.
    half: f32,
    /// Round-thread shading (else a flat line).
    shade: bool,
    /// Needle points' radius (points), in the Lines view when zoomed in.
    point_r: Option<f32>,
}

impl FrameDraw {
    /// Antialiasing: one device pixel (in points), and that as a fraction
    /// of the half width.
    fn px_aa(&self) -> (f32, f32) {
        let px = 1.0 / self.ppp.max(0.5);
        (px, (px / self.half).clamp(0.05, 1.0))
    }
}

/// Whether this build has the wgpu renderer (the `wgpu` feature, part of
/// `gui`).
pub const HAS_WGPU: bool = cfg!(feature = "wgpu");

/// Set on a launch that fell back to the other renderer (see `main`):
/// the status bar's message.
pub const FALLBACK_ENV: &str = "ZIGZAG_RENDERER_FALLBACK";

/// What draws the window: eframe's renderer, picked at launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renderer {
    Wgpu,
    OpenGl,
}

impl Renderer {
    pub fn other(self) -> Renderer {
        match self {
            Renderer::Wgpu => Renderer::OpenGl,
            Renderer::OpenGl => Renderer::Wgpu,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Renderer::Wgpu => "wgpu",
            Renderer::OpenGl => "opengl",
        }
    }

    pub fn eframe(self) -> eframe::Renderer {
        match self {
            #[cfg(feature = "wgpu")]
            Renderer::Wgpu => eframe::Renderer::Wgpu,
            _ => eframe::Renderer::Glow,
        }
    }
}

/// A renderer's name in Settings and the status bar: wgpu by what it
/// draws with on this system.
pub fn label(r: Renderer) -> &'static str {
    match r {
        Renderer::OpenGl => "OpenGL",
        Renderer::Wgpu if cfg!(any(target_os = "macos", target_os = "ios")) => "Metal",
        Renderer::Wgpu if cfg!(windows) => "DirectX",
        Renderer::Wgpu => "Vulkan",
    }
}

/// The renderer a choice in Settings comes to on this computer (OpenGL
/// whenever the build has no wgpu).
pub fn resolve(choice: crate::settings::RendererChoice) -> Renderer {
    use crate::settings::RendererChoice;
    let r = match choice {
        RendererChoice::Automatic => crate::automatic_renderer(std::env::consts::OS),
        RendererChoice::Wgpu => Renderer::Wgpu,
        RendererChoice::OpenGl => Renderer::OpenGl,
    };
    if HAS_WGPU { r } else { Renderer::OpenGl }
}

/// The renderer to launch with: `ZIGZAG_RENDERER` (`wgpu` or `opengl`,
/// for testing) if set, else the choice in Settings.
pub fn launch_renderer(choice: crate::settings::RendererChoice) -> Renderer {
    let forced = std::env::var("ZIGZAG_RENDERER")
        .ok()
        .and_then(|v| crate::settings::RendererChoice::from_id(&v.to_ascii_lowercase()));
    resolve(forced.unwrap_or(choice))
}

impl StitchGpu {
    /// Set up on the GL context (at app start). Err: the context can't
    /// do it, and the painter draws the stitches instead.
    pub fn new(gl: Arc<eframe::glow::Context>) -> Result<Self, String> {
        Ok(Self::with(Backend::Gl(Arc::new(Mutex::new(
            opengl::GlState::new(gl)?,
        )))))
    }

    /// Set up on wgpu's device (at app start). Err: as [`StitchGpu::new`].
    #[cfg(feature = "wgpu")]
    pub fn new_wgpu(rs: &eframe::egui_wgpu::RenderState) -> Result<Self, String> {
        Ok(Self::with(Backend::Wgpu(Arc::new(Mutex::new(
            webgpu::WgpuState::new(rs)?,
        )))))
    }

    fn with(backend: Backend) -> Self {
        StitchGpu {
            backend,
            keys: vec![None, None],
        }
    }

    /// Which renderer draws, for the status bar and the benches.
    pub fn backend_name(&self) -> &'static str {
        match &self.backend {
            Backend::Gl(_) => "OpenGL",
            #[cfg(feature = "wgpu")]
            Backend::Wgpu(_) => "wgpu",
        }
    }

    /// Free everything on the GPU (app exit).
    pub fn destroy(&mut self) {
        match &self.backend {
            Backend::Gl(s) => {
                if let Ok(mut s) = s.lock() {
                    s.destroy();
                }
            }
            #[cfg(feature = "wgpu")]
            Backend::Wgpu(s) => {
                if let Ok(mut s) = s.lock() {
                    s.store.blocks.clear();
                }
            }
        }
    }

    /// Forget every block, so the next frame uploads them all again (the
    /// upload bench).
    pub fn forget_all(&mut self) {
        match &self.backend {
            Backend::Gl(s) => {
                if let Ok(mut s) = s.lock() {
                    s.store.flush = true;
                }
            }
            #[cfg(feature = "wgpu")]
            Backend::Wgpu(s) => {
                if let Ok(mut s) = s.lock() {
                    s.store.flush = true;
                }
            }
        }
    }

    /// Bytes of stitch data on the GPU.
    pub fn bytes(&self) -> usize {
        match &self.backend {
            Backend::Gl(s) => s.lock().map(|s| s.store.bytes()).unwrap_or(0),
            #[cfg(feature = "wgpu")]
            Backend::Wgpu(s) => s.lock().map(|s| s.store.bytes()).unwrap_or(0),
        }
    }

    /// Draw the design's stitches into `rect` (the painter's clip
    /// applies). `slot` tells designs apart (0: the document's plan, 1:
    /// the plan sent to the machine) and `generation` changes whenever
    /// that design does. Returns where the last stitch drawn is, for
    /// the needle.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        view: &View,
        d: &Design,
        opt: &DrawOptions,
        slot: usize,
        generation: u64,
    ) -> Option<Pos2> {
        // (The window's frame, however many times a frame draws stitches:
        // the sewing view and review panes draw more than once.)
        let frame = painter.ctx().cumulative_frame_nr();
        if self.keys.len() <= slot {
            self.keys.resize(slot + 1, None);
        }
        let fresh = matches!(&self.keys[slot], Some((g, k)) if *g == generation && k.len() == d.blocks.len());
        if !fresh {
            self.keys[slot] = Some((generation, d.blocks.iter().map(block_key).collect()));
        }
        let keys: &[u64] = self.keys[slot]
            .as_ref()
            .map(|(_, k)| k.as_slice())
            .unwrap_or(&[]);

        let s = view.scale as f64 / 10.0;
        let w = (opt.thread_mm * view.scale).max(1.0);
        let lines = opt.view == StitchView::Lines;
        let ppp = painter.ctx().pixels_per_point();
        let detail = crate::canvas::detail(painter.ctx());
        let point_r = (lines && crate::canvas::needle_points(detail, view))
            .then(|| (view.scale * 0.06).clamp(1.2, 2.2));
        let mut remaining = opt.limit;
        let mut cmds = Vec::with_capacity(d.blocks.len());
        let mut wanted = Vec::with_capacity(d.blocks.len());
        let mut kept = Vec::new();
        let mut last: Option<Pos2> = None;
        let mut jumps: Vec<egui::Shape> = Vec::new();
        let jump_stroke = Stroke::new(1.0, Color32::from_gray(140));

        for (k, blk) in d.blocks.iter().enumerate() {
            if remaining == 0 {
                kept.push(keys.get(k).copied().unwrap_or(0));
                continue;
            }
            if opt.hides_block(d, k) {
                kept.push(keys.get(k).copied().unwrap_or(0));
                remaining = remaining.saturating_sub(blk.runs.iter().map(|r| r.pts.len()).sum());
                last = None;
                continue;
            }
            // The gesture's transform, when this block is being moved.
            let (m, moved) = match &opt.moving {
                Some((on, m)) if on.get(k).copied().unwrap_or(false) => (*m, true),
                _ => (zigzag::geom::IDENTITY, false),
            };
            let at = |p: P| view.to_screen(rect, zigzag::geom::affine_apply(m, p));
            let key = keys.get(k).copied().unwrap_or(0);
            wanted.push((key, blk));
            // How much of the block the player shows, and the jumps
            // between its runs (thin dashed lines, drawn by the painter).
            let mut n_segs = 0u32;
            let mut n_pts = 0u32;
            for run in &blk.runs {
                if remaining == 0 {
                    break;
                }
                let n = run.pts.len().min(remaining);
                remaining -= n;
                n_segs += n.saturating_sub(1) as u32;
                n_pts += n as u32;
                if let (Some(a), Some(&b)) = (last, run.pts.first())
                    && opt.show_jumps
                {
                    let b = at(b);
                    if a.distance(b) > 1.0 {
                        crate::canvas::dashed_within(
                            &mut jumps,
                            &[a, b],
                            painter.clip_rect(),
                            jump_stroke,
                            4.0,
                            3.0,
                        );
                    }
                }
                last = n
                    .checked_sub(1)
                    .and_then(|i| run.pts.get(i))
                    .map(|&p| at(p))
                    .or(last);
            }
            let color = if lines {
                contrasting(blk.color, opt.background)
            } else {
                color32(blk.color)
            };
            let c = color.to_normalized_gamma_f32();
            // Design p → canvas point: C + s·(A·p + t − c), relative to rect.min.
            let cx = (rect.center().x - rect.min.x) as f64;
            let cy = (rect.center().y - rect.min.y) as f64;
            let vc = view.center;
            let through = |m: zigzag::geom::Affine| Cmd {
                key,
                segs: n_segs,
                pts: n_pts,
                color: c,
                lin: [
                    (s * m[0]) as f32,
                    (s * m[1]) as f32,
                    (s * m[2]) as f32,
                    (s * m[3]) as f32,
                ],
                origin: [
                    (cx + s * (m[4] - vc.x)) as f32,
                    (cy + s * (m[5] - vc.y)) as f32,
                ],
            };
            // (A copy being dragged off: where it was as well, under it.)
            if moved && opt.copy {
                cmds.push(through(zigzag::geom::IDENTITY));
            }
            cmds.push(through(m));
        }

        let draw = FrameDraw {
            cmds,
            // (The whole rect's size: the shaders map onto it. egui clamps a
            // callback's viewport to the screen, so a rect running off it
            // would draw squashed; the canvas's never does.)
            size: [rect.width(), rect.height()],
            ppp,
            // (Half a device pixel wider than nominal, as the painter's
            // feathered strokes are.)
            half: if lines {
                0.75 / ppp.max(0.5)
            } else {
                w / 2.0 + 0.5 / ppp.max(0.5)
            },
            shade: !lines && crate::canvas::shaded(detail, w),
            point_r,
        };
        let shape = match &self.backend {
            Backend::Gl(state) => {
                let mut st = state.lock().ok()?;
                st.store.drop_unwanted(frame);
                for (key, blk) in wanted {
                    st.store.want(key, blk, frame);
                }
                for key in kept {
                    st.store.keep(key, frame);
                }
                drop(st);
                opengl::callback(state.clone(), rect, draw, frame)
            }
            #[cfg(feature = "wgpu")]
            Backend::Wgpu(state) => {
                let mut st = state.lock().ok()?;
                st.store.drop_unwanted(frame);
                for (key, blk) in wanted {
                    st.store.want(key, blk, frame);
                }
                for key in kept {
                    st.store.keep(key, frame);
                }
                drop(st);
                webgpu::callback(state.clone(), rect, draw, frame)
            }
        };
        painter.add(shape);
        painter.extend(jumps);
        last
    }
}

/// A block's stitches, hashed (so its buffers can be kept while they're
/// the same).
fn block_key(blk: &zigzag::design::Block) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // (Not its colour: that's given with each draw, so a thread changed
    // or another chart chosen draws the same buffers.)
    blk.runs.len().hash(&mut h);
    for r in &blk.runs {
        r.pts.len().hash(&mut h);
        for p in &r.pts {
            p.x.to_bits().hash(&mut h);
            p.y.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

/// A block's segments (a, b per segment, in sewing order) and its points.
fn block_data(blk: &zigzag::design::Block) -> (Vec<f32>, Vec<f32>) {
    let n: usize = blk.runs.iter().map(|r| r.pts.len()).sum();
    let mut segs = Vec::with_capacity(n * 4);
    let mut pts = Vec::with_capacity(n * 2);
    for r in &blk.runs {
        for s in r.pts.windows(2) {
            segs.extend_from_slice(&[s[0].x as f32, s[0].y as f32, s[1].x as f32, s[1].y as f32]);
        }
        for p in &r.pts {
            pts.extend_from_slice(&[p.x as f32, p.y as f32]);
        }
    }
    (segs, pts)
}

fn bytes(v: &[f32]) -> &[u8] {
    // SAFETY: f32 has no padding or invalid bit patterns; the slice is
    // read, never written, for the upload.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

/// Measurements for comparing the renderers (`ZIGZAG_BENCH`, see
/// `crate::render_bench`): what was uploaded, and when stitches were
/// first drawn. Nearly free when no one reads them.
pub mod bench {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    static START: OnceLock<Instant> = OnceLock::new();
    static FIRST: OnceLock<Duration> = OnceLock::new();
    static BYTES: AtomicU64 = AtomicU64::new(0);
    static UPLOAD_NS: AtomicU64 = AtomicU64::new(0);
    static PAINT_NS: AtomicU64 = AtomicU64::new(0);
    static GPU_NS: AtomicU64 = AtomicU64::new(0);
    static GPU_N: AtomicU64 = AtomicU64::new(0);

    /// Whether to time the stitches on the GPU (`ZIGZAG_GPU_TIME=1`): a
    /// copy of each frame's draws into a texture, timed.
    pub fn timing() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| std::env::var_os("ZIGZAG_GPU_TIME").is_some())
    }

    /// A timed copy of a frame's stitches took `took` on the GPU.
    pub(super) fn gpu_time(took: Duration) {
        GPU_NS.fetch_add(took.as_nanos() as u64, Ordering::Relaxed);
        GPU_N.fetch_add(1, Ordering::Relaxed);
    }

    /// The GPU times since the last call: their total and how many.
    pub fn take_gpu() -> (Duration, u64) {
        (
            Duration::from_nanos(GPU_NS.swap(0, Ordering::Relaxed)),
            GPU_N.swap(0, Ordering::Relaxed),
        )
    }

    /// The process started (first thing in `main`).
    pub fn start() {
        let _ = START.set(Instant::now());
    }

    /// How many times each frame's stitches are drawn
    /// (`ZIGZAG_GPU_REPEAT`, for the bench: makes the GPU's share of a
    /// frame the stitches').
    pub fn repeat() -> usize {
        static R: OnceLock<usize> = OnceLock::new();
        *R.get_or_init(|| {
            std::env::var("ZIGZAG_GPU_REPEAT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(1usize)
                .max(1)
        })
    }

    pub(super) fn uploaded(bytes: usize, took: Duration) {
        BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
        UPLOAD_NS.fetch_add(took.as_nanos() as u64, Ordering::Relaxed);
    }

    /// A paint callback drew `n` segments, its CPU side taking `took`.
    pub(super) fn painted(n: u32, took: Duration) {
        PAINT_NS.fetch_add(took.as_nanos() as u64, Ordering::Relaxed);
        if n > 0
            && let Some(s) = START.get()
            && FIRST.set(s.elapsed()).is_ok()
            && std::env::var_os("ZIGZAG_BENCH").is_some()
        {
            eprintln!(
                "bench: first stitches drawn {:.0} ms after start",
                s.elapsed().as_secs_f64() * 1e3
            );
        }
    }

    /// Bytes uploaded, time spent uploading, and time in the paint
    /// callbacks (CPU side, uploads included), since the last call.
    pub fn take() -> (u64, Duration, Duration) {
        (
            BYTES.swap(0, Ordering::Relaxed),
            Duration::from_nanos(UPLOAD_NS.swap(0, Ordering::Relaxed)),
            Duration::from_nanos(PAINT_NS.swap(0, Ordering::Relaxed)),
        )
    }

    pub fn since_start() -> Duration {
        START.get().map(|s| s.elapsed()).unwrap_or_default()
    }

    pub fn first_stitches() -> Option<Duration> {
        FIRST.get().copied()
    }
}
