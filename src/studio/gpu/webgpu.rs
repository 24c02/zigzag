//! The stitch renderer on wgpu (WGSL): see [`super`]. The same drawing as
//! [`super::opengl`], shader for shader, with no OpenGL in it: Metal on
//! the Mac and the iPad, Vulkan or DX12 elsewhere.
//!
//! Per draw, the uniforms the GL renderer sets one by one are a 64-byte
//! slot in a uniform buffer, picked with a dynamic offset; the quad's
//! corner comes from the vertex index.

use super::{FrameDraw, Store, bytes};
use eframe::egui::{self, Rect};
use eframe::egui_wgpu::{self, wgpu};
use std::num::NonZeroU64;
use std::sync::{Arc, Mutex};
use wgpu::util::DeviceExt;

const SHADER: &str = r#"
struct U {
    lin: vec4<f32>,
    color: vec4<f32>,
    origin: vec2<f32>,
    size: vec2<f32>,
    hw: f32,
    aa: f32,
    px: f32,
    shade: f32,
};
@group(0) @binding(0) var<uniform> u: U;

// The target takes linear values (an sRGB format): egui prefers not.
override LINEAR: bool = false;

// The quad's corner: which end of the segment (0 or 1), which side (±1).
fn corner(i: u32) -> vec2<f32> {
    return vec2<f32>(f32(i >> 1u), f32(i & 1u) * 2.0 - 1.0);
}

fn to_canvas(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(u.lin.x * p.x + u.lin.z * p.y, u.lin.y * p.x + u.lin.w * p.y) + u.origin;
}

fn to_clip(p: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(p.x / u.size.x * 2.0 - 1.0, 1.0 - p.y / u.size.y * 2.0, 0.0, 1.0);
}

fn linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c < vec3<f32>(0.04045));
}

fn out_color(c: vec3<f32>, a: f32) -> vec4<f32> {
    var rgb = c;
    if LINEAR {
        rgb = linear(c);
    }
    return vec4<f32>(rgb * a, a);
}

struct SegOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) t: f32,
    @location(1) s: f32,
    @location(2) @interpolate(flat) len: f32,
    @location(3) @interpolate(flat) hi: f32,
};

@vertex
fn seg_vs(@builtin(vertex_index) vi: u32, @location(0) a: vec2<f32>, @location(1) b: vec2<f32>) -> SegOut {
    let cr = corner(vi);
    let end = cr.x;
    let side = cr.y;
    let sa = to_canvas(a);
    let sb = to_canvas(b);
    let d = sb - sa;
    let len = length(d);
    let dir = select(vec2<f32>(1.0, 0.0), d / max(len, 1e-5), len > 1e-5);
    let n = vec2<f32>(-dir.y, dir.x);
    // Each stitch a little shorter than its span, so the needle points
    // show between them (thread only); half a pixel past that for the
    // feathered ends.
    let inset = u.shade * min((u.hw - 0.5 * u.px) * 0.6, len * 0.2);
    let along = end * 2.0 - 1.0;
    let p = mix(sa, sb, end) + dir * (along * (0.5 * u.px - inset)) + n * (u.hw * side);
    var o: SegOut;
    o.pos = to_clip(p);
    o.t = side;
    o.len = len - 2.0 * inset;
    o.s = end * (o.len + u.px) - 0.5 * u.px;
    // Light from the top left: the highlight sits on that side.
    o.hi = select(0.28, -0.28, n.x + n.y > 0.0);
    return o;
}

@fragment
fn seg_fs(i: SegOut) -> @location(0) vec4<f32> {
    let t = abs(i.t);
    var a = (1.0 - smoothstep(1.0 - u.aa, 1.0, t)) * u.color.a;
    // Feathered ends, one pixel wide, centered on the stitch's end.
    a *= smoothstep(-0.5 * u.px, 0.5 * u.px, i.s) * smoothstep(-0.5 * u.px, 0.5 * u.px, i.len - i.s);
    var c = u.color.rgb;
    // The painter's thread: a darker line at full width, the color at
    // 72% of it, and a lighter line 22% wide (at least 0.8 pt), offset
    // toward the light, over the middle 70% of the stitch.
    let edge = smoothstep(0.72 - u.aa, 0.72 + u.aa, t);
    c = mix(c, c * 0.5, edge * u.shade);
    let hw = max(0.22, 0.4 / u.hw);
    var hi = 1.0 - smoothstep(hw - u.aa, hw + u.aa, abs(i.t - i.hi));
    let safe_len = max(i.len, 1e-3);
    let along = i.s / safe_len;
    hi *= smoothstep(0.15 - u.px / safe_len, 0.15, along) * (1.0 - smoothstep(0.85, 0.85 + u.px / safe_len, along));
    c = mix(c, mix(u.color.rgb, vec3<f32>(1.0), 0.45), hi * u.shade * (1.0 - edge));
    return out_color(c, a);
}

struct PtOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn pt_vs(@builtin(vertex_index) vi: u32, @location(0) a: vec2<f32>) -> PtOut {
    let cr = corner(vi);
    let c = vec2<f32>(cr.x * 2.0 - 1.0, cr.y);
    var o: PtOut;
    o.pos = to_clip(to_canvas(a) + c * u.hw);
    o.uv = c;
    return o;
}

@fragment
fn pt_fs(i: PtOut) -> @location(0) vec4<f32> {
    let d = length(i.uv);
    let a = (1.0 - smoothstep(1.0 - u.aa, 1.0, d)) * u.color.a;
    return out_color(u.color.rgb, a);
}
"#;

/// One draw's uniforms, as the shader's `U`.
const SLOT: u64 = 64;

pub(super) struct WgpuState {
    segs: wgpu::RenderPipeline,
    pts: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    /// Bytes between slots (the device's uniform offset alignment).
    stride: u64,
    /// Uniform buffers, one per paint callback in a frame (usually one).
    uniforms: Vec<Uniforms>,
    /// The next of `uniforms` a callback takes this frame.
    next: usize,
    /// Scratch buffer for uniform uploads, reused across frames.
    scratch: Vec<f32>,
    pub(super) store: Store<WgBufs>,
    timer: Option<Timer>,
}

struct Uniforms {
    buf: wgpu::Buffer,
    group: wgpu::BindGroup,
    slots: u64,
}

pub(super) struct WgBufs {
    segs: Option<wgpu::Buffer>,
    pts: Option<wgpu::Buffer>,
}

/// Wait for a future that wgpu resolves at once on native backends.
fn now<T>(f: impl std::future::Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

impl WgpuState {
    pub(super) fn new(rs: &egui_wgpu::RenderState) -> Result<Self, String> {
        let device = &rs.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("stitches"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stitches"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(SLOT),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stitches"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let linear = [("LINEAR", if rs.target_format.is_srgb() { 1.0 } else { 0.0 })];
        let pipeline = |vs: &str, fs: &str, stride: u64, attrs: &[wgpu::VertexAttribute]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("stitches"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: stride,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: attrs,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &linear,
                        ..Default::default()
                    },
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: rs.target_format,
                        // Premultiplied, as egui's own.
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &linear,
                        ..Default::default()
                    },
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let segs = pipeline(
            "seg_vs",
            "seg_fs",
            16,
            &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2],
        );
        let pts = pipeline(
            "pt_vs",
            "pt_fs",
            8,
            &wgpu::vertex_attr_array![0 => Float32x2],
        );
        if let Some(e) = now(scope.pop()) {
            return Err(format!("shader: {e}"));
        }
        let align = device.limits().min_uniform_buffer_offset_alignment as u64;
        Ok(WgpuState {
            segs,
            pts,
            layout,
            stride: SLOT.div_ceil(align) * align,
            uniforms: Vec::new(),
            next: 0,
            scratch: Vec::new(),
            store: Store::new(),
            timer: super::bench::timing().then_some(Timer {
                target: None,
                format: rs.target_format,
            }),
        })
    }

    /// A uniform buffer of at least `slots` slots for this callback: its
    /// index in `uniforms`.
    fn take_uniforms(&mut self, device: &wgpu::Device, slots: u64) -> usize {
        let i = self.next;
        self.next += 1;
        if self.uniforms.get(i).is_none_or(|u| u.slots < slots) {
            let slots = slots.next_power_of_two().max(16);
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("stitch uniforms"),
                size: slots * self.stride,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("stitch uniforms"),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &buf,
                        offset: 0,
                        size: NonZeroU64::new(SLOT),
                    }),
                }],
            });
            let u = Uniforms { buf, group, slots };
            if i < self.uniforms.len() {
                self.uniforms[i] = u;
            } else {
                self.uniforms.push(u);
            }
        }
        i
    }
}

impl WgpuState {
    /// The bench's timed copy of the frame's draws (see [`Timer`]).
    fn timed_pass(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, i: usize, d: &FrameDraw) {
        let Some(mut timer) = self.timer.take() else {
            return;
        };
        let size = [
            ((d.size[0] * d.ppp).round() as u32).max(1),
            ((d.size[1] * d.ppp).round() as u32).max(1),
        ];
        if timer.target.as_ref().is_none_or(|(_, s)| *s != size) {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("stitch timer"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: timer.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            timer.target = Some((tex.create_view(&Default::default()), size));
        }
        if let Some((view, _)) = &timer.target {
            // The uniforms written, and the GPU idle.
            queue.submit([]);
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            let at = std::time::Instant::now();
            let mut encoder = device.create_command_encoder(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("stitch timer"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.draw_into(&mut pass, i, d);
            drop(pass);
            queue.submit([encoder.finish()]);
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            super::bench::gpu_time(at.elapsed());
        }
        self.timer = Some(timer);
    }

    /// The frame's draws, into `pass`, with uniform buffer `i`: the
    /// segments drawn.
    fn draw_into(&self, pass: &mut wgpu::RenderPass<'_>, i: usize, d: &FrameDraw) -> u32 {
        let u = &self.uniforms[i];
        let n = d.cmds.len();
        let mut drawn = 0;
        pass.set_pipeline(&self.segs);
        for _ in 0..super::bench::repeat() {
            for (k, c) in d.cmds.iter().enumerate() {
                let Some(b) = self.store.blocks.get(&c.key) else {
                    continue;
                };
                let m = c.segs.min(b.n_segs);
                let Some(buf) = b.bufs.segs.as_ref().filter(|_| m > 0) else {
                    continue;
                };
                pass.set_bind_group(0, &u.group, &[(k as u64 * self.stride) as u32]);
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..4, 0..m);
                drawn += m;
            }
        }
        if d.point_r.is_some() {
            pass.set_pipeline(&self.pts);
            for (k, c) in d.cmds.iter().enumerate() {
                let Some(b) = self.store.blocks.get(&c.key) else {
                    continue;
                };
                let m = c.pts.min(b.n_pts);
                let Some(buf) = b.bufs.pts.as_ref().filter(|_| m > 0) else {
                    continue;
                };
                pass.set_bind_group(0, &u.group, &[((n + k) as u64 * self.stride) as u32]);
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..4, 0..m);
            }
        }
        drawn
    }
}

/// GPU time of the stitches, for the bench (`ZIGZAG_GPU_TIME=1`): each
/// frame's draws again, into a texture of the canvas's size, in a pass of
/// their own, submitted alone with the GPU idle and waited for. The same
/// as the OpenGL renderer's, so the two compare (Apple's GPUs time only
/// whole passes, and OpenGL's timer queries miss a tiled pass's work).
struct Timer {
    target: Option<(wgpu::TextureView, [u32; 2])>,
    format: wgpu::TextureFormat,
}

/// The frame's paint callback.
pub(super) fn callback(
    state: Arc<Mutex<WgpuState>>,
    rect: Rect,
    draw: FrameDraw,
    frame: u64,
) -> egui::Shape {
    egui::Shape::Callback(egui_wgpu::Callback::new_paint_callback(
        rect,
        Paint {
            state,
            draw,
            frame,
            uniforms: Mutex::new(None),
            cpu: Mutex::new(std::time::Duration::ZERO),
        },
    ))
}

struct Paint {
    state: Arc<Mutex<WgpuState>>,
    draw: FrameDraw,
    frame: u64,
    /// Which of the state's uniform buffers `prepare` filled.
    uniforms: Mutex<Option<usize>>,
    /// CPU time `prepare` took.
    cpu: Mutex<std::time::Duration>,
}

impl egui_wgpu::CallbackTrait for Paint {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        _resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let at = std::time::Instant::now();
        let Ok(mut s) = self.state.lock() else {
            return Vec::new();
        };
        let buffer = |data: &[f32]| {
            (!data.is_empty()).then(|| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("stitches"),
                    contents: bytes(data),
                    usage: wgpu::BufferUsages::VERTEX,
                })
            })
        };
        s.store.sync(
            self.frame,
            |segs, pts| {
                Some(WgBufs {
                    segs: buffer(segs),
                    pts: buffer(pts),
                })
            },
            drop,
        );
        // A slot per block for the segments, and per block for the
        // needle points when they show.
        let d = &self.draw;
        let n = d.cmds.len() as u64;
        let slots = n * if d.point_r.is_some() { 2 } else { 1 };
        if slots > 0 {
            let i = s.take_uniforms(device, slots);
            let (px, aa) = d.px_aa();
            let floats = (s.stride / 4) as usize;
            let len = slots as usize * floats;
            s.scratch.clear();
            s.scratch.resize(len, 0.0);
            let data = &mut s.scratch;
            let mut put = |k: usize, c: &super::Cmd, hw: f32, aa: f32| {
                let o = k * floats;
                data[o..o + 4].copy_from_slice(&c.lin);
                data[o + 4..o + 8].copy_from_slice(&c.color);
                data[o + 8..o + 10].copy_from_slice(&c.origin);
                data[o + 10..o + 12].copy_from_slice(&d.size);
                data[o + 12] = hw;
                data[o + 13] = aa;
                data[o + 14] = px;
                data[o + 15] = if d.shade { 1.0 } else { 0.0 };
            };
            for (k, c) in d.cmds.iter().enumerate() {
                put(k, c, d.half, aa);
                if let Some(r) = d.point_r {
                    put(n as usize + k, c, r, (px / r).clamp(0.05, 1.0));
                }
            }
            queue.write_buffer(&s.uniforms[i].buf, 0, bytes(&s.scratch));
            if let Ok(mut u) = self.uniforms.lock() {
                *u = Some(i);
            }
            s.timed_pass(device, queue, i, d);
        }
        if let Ok(mut c) = self.cpu.lock() {
            *c = at.elapsed();
        }
        Vec::new()
    }

    fn finish_prepare(
        &self,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _encoder: &mut wgpu::CommandEncoder,
        _resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        // Every callback of the frame has its buffer: the next frame's
        // start from the first again.
        if let Ok(mut s) = self.state.lock() {
            s.next = 0;
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        _resources: &egui_wgpu::CallbackResources,
    ) {
        let at = std::time::Instant::now();
        let Ok(s) = self.state.lock() else {
            return;
        };
        let Some(Some(i)) = self.uniforms.lock().ok().map(|u| *u) else {
            return;
        };
        let drawn = s.draw_into(pass, i, &self.draw);
        let prep = self.cpu.lock().map(|c| *c).unwrap_or_default();
        super::bench::painted(drawn, prep + at.elapsed());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_guards_zero_length_and_premultiplies_in_linear_space() {
        assert!(!SHADER.contains("/ i.len"));
        assert!(SHADER.contains("let safe_len = max(i.len, 1e-3);"));
        assert!(SHADER.contains("rgb = linear(c);"));
        assert!(SHADER.contains("return vec4<f32>(rgb * a, a);"));
    }
}
