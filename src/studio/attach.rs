//! Images in the Agent panel's prompt: pasted (⌘V with an image on the
//! clipboard) or dropped on the panel. Each is kept as a PNG beside the
//! chats (no more than 2048 px on a side), shown as a thumbnail above the
//! prompt until it's sent, then in the chat, and given to the agent with
//! the prompt (and its file named, so `trace_image` can trace it).

use crate::app::Studio;
use eframe::egui::{self, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use zigzag::trace::Image;
use zigzag::{i18n::tr, tr};

/// The longest side an image is given to the agent at.
const MOST: f32 = 2048.0;
/// A thumbnail above the prompt: its longest side (points).
pub const THUMB: f32 = 44.0;
/// The biggest an image is shown (in the chat), points: its texture is
/// made for that, at twice the pixels.
const SHOWN: f32 = 160.0;

/// `img` as PNG bytes.
fn png_of(img: &egui::ColorImage) -> Option<Vec<u8>> {
    let [w, h] = img.size;
    let rgba: Vec<u8> = img
        .pixels
        .iter()
        .flat_map(|c| c.to_srgba_unmultiplied())
        .collect();
    let r = vectorcraft_trace::Raster::new(w as u32, h as u32, rgba).ok()?;
    Some(r.encode_png())
}

/// An image file's bytes (any format tracing reads) as a PNG no bigger
/// than [`MOST`] on a side.
pub fn as_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = Image::decode(bytes).ok()?;
    png_of(&crate::trace_ui::thumbnail(&img, Vec2::splat(MOST / 2.0)))
}

/// Frames a cached chat thumbnail may go unused before it's evicted.
const THUMB_KEEP_FRAMES: u64 = 600;
/// How often the thumbnail cache sweeps stale entries (in frames).
const THUMB_SWEEP_INTERVAL: u64 = 120;

struct ThumbEntry {
    texture: Option<egui::TextureHandle>,
    last_frame: u64,
}

#[derive(Default)]
struct ThumbCache {
    entries: HashMap<PathBuf, ThumbEntry>,
    last_sweep: u64,
}

impl ThumbCache {
    fn sweep_if_due(&mut self, frame: u64) {
        if frame.saturating_sub(self.last_sweep) >= THUMB_SWEEP_INTERVAL {
            self.last_sweep = frame;
            self.entries
                .retain(|_, e| frame.saturating_sub(e.last_frame) <= THUMB_KEEP_FRAMES);
        }
    }

    fn get(&mut self, path: &Path, frame: u64) -> Option<Option<egui::TextureHandle>> {
        self.sweep_if_due(frame);
        let entry = self.entries.get_mut(path)?;
        entry.last_frame = frame;
        Some(entry.texture.clone())
    }

    fn insert(&mut self, path: PathBuf, texture: Option<egui::TextureHandle>, frame: u64) {
        self.entries.insert(
            path,
            ThumbEntry {
                texture,
                last_frame: frame,
            },
        );
    }
}

fn thumb_cache(ctx: &egui::Context) -> Arc<Mutex<ThumbCache>> {
    let id = egui::Id::unique("agent-image-cache");
    if let Some(c) = ctx.data(|d| d.get_temp::<Arc<Mutex<ThumbCache>>>(id)) {
        return c;
    }
    let c = Arc::new(Mutex::new(ThumbCache::default()));
    ctx.data_mut(|d| d.insert_temp(id, Arc::clone(&c)));
    c
}

/// Kept image `path`'s thumbnail, made once and kept in egui's memory.
pub fn thumb(ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
    let frame = ctx.cumulative_frame_nr();
    let cache = thumb_cache(ctx);
    if let Some(hit) = cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(path, frame)
    {
        return hit;
    }
    let t = std::fs::read(path)
        .ok()
        .and_then(|b| Image::decode(&b).ok())
        .map(|img| {
            ctx.load_texture(
                format!("agent-image-{}", path.display()),
                crate::trace_ui::thumbnail(&img, Vec2::splat(SHOWN)),
                egui::TextureOptions::LINEAR,
            )
        });
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(path.to_path_buf(), t.clone(), frame);
    t
}

/// Draw kept image `path` as a thumbnail `side` points at most.
pub fn show(ui: &mut egui::Ui, path: &Path, side: f32) -> egui::Response {
    match thumb(ui.ctx(), path) {
        Some(t) => {
            let s = t.size_vec2();
            let k = side / s.x.max(s.y).max(1.0);
            ui.add(
                egui::Image::new(&t)
                    .fit_to_exact_size(s * k)
                    .corner_radius(6),
            )
        }
        None => ui.label(tr("(image)")),
    }
}

impl Studio {
    /// Where pasted and dropped images are kept: beside the chats (or, with
    /// none kept, in a folder of the system's for passing things on).
    pub(crate) fn images_dir(&self) -> PathBuf {
        self.agent
            .store
            .dir()
            // (Chats not kept: nor are their pictures.)
            .filter(|_| self.prefs.agent_history)
            .map(|d| d.join("images"))
            .unwrap_or_else(|| std::env::temp_dir().join("zigzag-agent-images"))
    }

    /// Attach an image to the prompt. It's read, made a PNG of a size to
    /// send and written beside the chats off this thread (a big scan
    /// takes a moment), and is with the prompt once that's done: see
    /// [`Studio::take_attached`].
    fn attach(&mut self, from: From) {
        let dir = self.images_dir();
        let make = move || -> Result<PathBuf, String> {
            let (png, what) = match from {
                From::File(p) => {
                    let what = p.display().to_string();
                    let bytes = std::fs::read(&p).map_err(|e| format!("{what}: {e}"))?;
                    (as_png(&bytes), Some(what))
                }
                From::Pasted(img) => (png_of(&img).and_then(|b| as_png(&b)), None),
            };
            let png = png.ok_or_else(|| match &what {
                Some(file) => tr!(
                    "Couldn't attach {file}: it isn't an image that can be read.",
                    file = file
                ),
                None => tr("Couldn't attach that: it isn't an image that can be read.").to_string(),
            })?;
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join(format!("{}.png", crate::history::new_id()));
            std::fs::write(&path, png).map_err(|e| match &what {
                Some(file) => tr!("Couldn't attach {file}: {error}", file = file, error = e),
                None => tr!("Couldn't attach that: {error}", error = e),
            })?;
            Ok(path)
        };
        let (tx, rx) = std::sync::mpsc::channel();
        if cfg!(test) {
            // (In step with the test.)
            let _ = tx.send(make());
        } else {
            std::thread::spawn(move || {
                let _ = tx.send(make());
            });
        }
        self.agent.attaching.push((self.session.rec, rx));
        self.agent.focus = true;
        self.take_attached();
    }

    /// The images that have been made ready since last frame join their
    /// prompts (each the prompt of the document it was attached in).
    /// True while some are still being made.
    pub(crate) fn take_attached(&mut self) -> bool {
        let mut waiting = Vec::new();
        for (rec, rx) in std::mem::take(&mut self.agent.attaching) {
            match rx.try_recv() {
                Ok(Ok(path)) => {
                    if rec == self.session.rec {
                        self.agent.attach.push(path);
                    } else if let Some(i) = self.tab_of(rec) {
                        self.tabs.list[i].chat.attach_later(path);
                    } else {
                        // (Its document was closed meanwhile.)
                        let _ = std::fs::remove_file(path);
                    }
                }
                Ok(Err(why)) => self.status = why,
                Err(std::sync::mpsc::TryRecvError::Empty) => waiting.push((rec, rx)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
            }
        }
        self.agent.attaching = waiting;
        !self.agent.attaching.is_empty()
    }

    /// Attach a pasted image.
    pub(crate) fn attach_pasted(&mut self, img: &egui::ColorImage) -> bool {
        self.attach(From::Pasted(img.clone()));
        true
    }

    /// Attach an image file dropped on the panel.
    pub(crate) fn attach_file(&mut self, path: &Path) -> bool {
        self.attach(From::File(path.to_path_buf()));
        true
    }
}

/// Where an image being attached comes from.
enum From {
    File(PathBuf),
    Pasted(egui::ColorImage),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_image_is_kept_as_a_png_no_bigger_than_its_limit() {
        let big = egui::ColorImage::from_rgba_unmultiplied(
            [3000, 1000],
            &[200, 30, 40, 255].repeat(3000 * 1000),
        );
        let png = png_of(&big).unwrap();
        let small = as_png(&png).unwrap();
        let back = Image::decode(&small).unwrap();
        let (w, h) = back.size();
        assert!(w <= MOST as u32 && h <= MOST as u32, "{w}×{h}");
        assert!((w as f32 / h as f32 - 3.0).abs() < 0.05, "same shape");
        assert!(as_png(b"not an image").is_none());
    }

    #[test]
    fn thumb_cache_keeps_all_visible_images_and_evicts_unused_after_600_frames() {
        let mut cache = ThumbCache::default();
        let paths: Vec<PathBuf> = (0..40)
            .map(|i| PathBuf::from(format!("/tmp/attach-test-{i}.png")))
            .collect();
        // 40 images all used on the same frame must all stay cached (no 32-entry thrash).
        for p in &paths {
            assert!(cache.get(p, 10).is_none());
            cache.insert(p.clone(), None, 10);
        }
        assert_eq!(cache.entries.len(), 40);
        for p in &paths {
            assert!(cache.get(p, 10).is_some(), "must stay cached on same frame");
        }
        // Still within 600 frames: keep all 40 even when swept.
        assert!(cache.get(&paths[0], 610).is_some());
        assert_eq!(cache.entries.len(), 40);
        // Past 600 frames unused (731 - 10 = 721 > 600, and 731 - 610 = 121 >= 120):
        // paths[0] was touched at 610 (age 121 <= 600), the other 39 are evicted.
        assert!(cache.get(&paths[0], 731).is_some());
        assert_eq!(cache.entries.len(), 1);
        assert!(cache.entries.contains_key(&paths[0]));
    }
}
