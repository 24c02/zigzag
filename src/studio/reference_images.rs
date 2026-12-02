//! Studio-only raster work and GPU textures. One bounded worker, no fetching.
use crate::app::Studio;
use base64::{Engine, engine::general_purpose::STANDARD};
use eframe::egui::{self, Color32, Pos2, Rect};
use std::path::PathBuf;
use std::sync::{Arc, Weak, mpsc};
use vectorcraft_trace::Raster;
use zigzag::document::references::ImagePlacement;
use zigzag::{i18n::tr, tr};

const MAX_BYTES: usize = 32 << 20;
const MAX_TEXTURES: usize = 16;
const MAX_TEXTURE_BYTES: usize = 64 << 20;

enum Job {
    Decode(Arc<str>),
    Import(PathBuf, u32),
}
struct Pixels {
    size: [usize; 2],
    original_size: [u32; 2],
    rgba: Vec<u8>,
}
enum Reply {
    Decode(Arc<str>, Result<Pixels, String>),
    Import(u32, Result<(Arc<str>, Pixels), ImportError>),
}
struct Entry {
    source: Weak<str>,
    texture: Option<egui::TextureHandle>,
    bytes: usize,
    aspect: f64,
}
#[derive(Default)]
pub(crate) struct Images {
    worker: Option<(mpsc::SyncSender<Job>, mpsc::Receiver<Reply>)>,
    cache: Vec<Entry>, // least recently used first; failed decodes are memoized too
    visible: Vec<Weak<str>>,
    layer_visible: Vec<(Weak<str>, u64)>,
    deferred: Vec<Weak<str>>,
    pending: Option<Arc<str>>,
    importing: Option<u32>,
    cancelled_import: bool,
    import_request: Option<(PathBuf, u32)>,
    imported: Option<(u32, Result<(Arc<str>, Pixels), ImportError>)>,
    /// Their opacity being set (see [`Strength`]).
    pub(crate) strength: Option<Strength>,
    pub(crate) geometry: std::cell::RefCell<Option<(u64, Vec<ImagePlacement>)>>,
}

#[derive(Debug, PartialEq)]
enum ImportError {
    Read,
    TooLarge,
    Invalid,
    Worker,
}
impl ImportError {
    fn message(&self) -> String {
        (match self {
            Self::Read => {
                zigzag::tr!("Couldn't read the reference image. Check that the file is available.")
            }
            Self::TooLarge => {
                zigzag::tr!("The reference image is too large. Choose a file smaller than 32 MB.")
            }
            Self::Invalid => zigzag::tr!(
                "Couldn't import the reference image. Choose a PNG, JPEG, WebP, GIF, BMP or TIFF image."
            ),
            Self::Worker => zigzag::tr!("Couldn't import the reference image. Please try again."),
        }).to_owned()
    }
}

fn pixels(bytes: &[u8]) -> Result<Pixels, String> {
    if bytes.len() > MAX_BYTES {
        return Err("image file is too large".into());
    }
    let r = Raster::decode(bytes).map_err(|e| e.to_string())?;
    // Bound GPU storage as well as decoder allocations. This work stays on the worker.
    let k = (2048. / r.width.max(r.height) as f64).min(1.);
    let size = [
        (r.width as f64 * k).max(1.) as usize,
        (r.height as f64 * k).max(1.) as usize,
    ];
    let mut rgba = Vec::with_capacity(size[0] * size[1] * 4);
    for y in 0..size[1] {
        for x in 0..size[0] {
            rgba.extend_from_slice(&r.pixel(
                (x * r.width as usize / size[0]) as u32,
                (y * r.height as usize / size[1]) as u32,
            ));
        }
    }
    Ok(Pixels {
        size,
        original_size: [r.width, r.height],
        rgba,
    })
}
fn decode(source: &str) -> Result<Pixels, String> {
    if source.len() > MAX_BYTES * 4 / 3 + 128 {
        return Err("embedded image is too large".into());
    }
    let data = zigzag::document::references::embedded_raster_data(source)
        .ok_or("not a supported embedded raster")?;
    // (Inkscape and others break the data into lines, which the XML reader
    // hands over as spaces.)
    let bytes = if data.bytes().any(|b| b.is_ascii_whitespace()) {
        let packed: Vec<u8> = data.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        STANDARD.decode(packed)
    } else {
        STANDARD.decode(data)
    }
    .map_err(|e| e.to_string())?;
    pixels(&bytes)
}
fn import(path: &std::path::Path) -> Result<(Arc<str>, Pixels), ImportError> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| ImportError::Read)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ImportError::Read)?;
    if bytes.len() > MAX_BYTES {
        return Err(ImportError::TooLarge);
    }
    let pixels = pixels(&bytes).map_err(|_| ImportError::Invalid)?;
    // The SVG owns the original compressed data, not a lossy preview.
    // BMP/TIFF need conversion to a portable SVG raster format.
    let (mime, data) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("png", bytes)
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        ("jpeg", bytes)
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        ("webp", bytes)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        ("gif", bytes)
    } else {
        let png = Raster::new(
            pixels.size[0] as u32,
            pixels.size[1] as u32,
            pixels.rgba.clone(),
        )
        .map_err(|_| ImportError::Invalid)?
        .encode_png();
        if png.is_empty() {
            return Err(ImportError::Invalid);
        }
        ("png", png)
    };
    Ok((
        Arc::from(format!(
            "data:image/{mime};base64,{}",
            STANDARD.encode(data)
        )),
        pixels,
    ))
}
impl Images {
    fn start(&mut self, ctx: &egui::Context) {
        if self.worker.is_some() {
            return;
        }
        let (tx, jobs) = mpsc::sync_channel(1);
        let (replies, rx) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("reference-images".into())
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    // (A decoder that panics on some odd file fails that
                    // picture, not every one after it.)
                    let reply = match job {
                        Job::Decode(source) => {
                            let result = zigzag::design::caught(|| decode(&source))
                                .unwrap_or_else(|_| Err("the image couldn't be read".into()));
                            Reply::Decode(source, result)
                        }
                        Job::Import(path, tab) => Reply::Import(
                            tab,
                            zigzag::design::caught(|| import(&path))
                                .unwrap_or(Err(ImportError::Invalid)),
                        ),
                    };
                    if replies.send(reply).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .expect("reference image worker");
        self.worker = Some((tx, rx));
    }
    fn set_visible(&mut self, visible: Vec<Weak<str>>) {
        if self.visible.len() != visible.len()
            || self.visible.iter().zip(&visible).any(|(a, b)| !a.ptr_eq(b))
        {
            self.visible = visible;
            self.deferred.clear();
        }
    }

    fn make_room(&mut self, bytes: usize) -> bool {
        self.prune();
        while self.cache.iter().filter(|e| e.texture.is_some()).count() >= MAX_TEXTURES
            || self.cache.iter().map(|e| e.bytes).sum::<usize>() + bytes > MAX_TEXTURE_BYTES
        {
            // Keep everything still being drawn. Evict an inactive tab's
            // oldest texture first. A full visible working set must not
            // evict and re-decode itself every frame.
            let Some(i) = self.cache.iter().position(|e| {
                e.texture.is_some() && !self.visible.iter().any(|v| v.ptr_eq(&e.source))
            }) else {
                return false;
            };
            self.cache.remove(i);
        }
        true
    }

    fn insert(&mut self, ctx: &egui::Context, source: &Arc<str>, pixels: Result<Pixels, String>) {
        let weak = Arc::downgrade(source);
        let (texture, bytes, aspect) = match pixels {
            Ok(p) => {
                let bytes = p.rgba.len();
                if !self.make_room(bytes) {
                    self.deferred.push(weak);
                    return;
                }
                (
                    Some(ctx.load_texture(
                        "svg-image",
                        egui::ColorImage::from_rgba_unmultiplied(p.size, &p.rgba),
                        egui::TextureOptions::LINEAR,
                    )),
                    bytes,
                    p.original_size[0] as f64 / p.original_size[1] as f64,
                )
            }
            Err(_) => (None, 0, 1.),
        };
        self.cache.push(Entry {
            source: weak,
            texture,
            bytes,
            aspect,
        });
        self.prune();
    }

    fn prune(&mut self) {
        self.cache.retain(|e| e.source.strong_count() != 0);
        self.deferred.retain(|e| e.strong_count() != 0);
    }

    fn unavailable(&self, source: &Arc<str>) -> bool {
        let weak = Arc::downgrade(source);
        self.deferred.iter().any(|e| e.ptr_eq(&weak))
            || self
                .cache
                .iter()
                .any(|e| e.texture.is_none() && e.source.ptr_eq(&weak))
    }

    fn poll(&mut self, ctx: &egui::Context) {
        loop {
            let reply = match self.worker.as_ref().map(|(_, rx)| rx.try_recv()) {
                Some(Ok(reply)) => Some(reply),
                Some(Err(mpsc::TryRecvError::Disconnected)) => {
                    // Its thread is gone: what it was on fails, and the
                    // next picture starts another.
                    self.worker = None;
                    if let Some(source) = self.pending.take() {
                        self.insert(ctx, &source, Err("the image couldn't be read".into()));
                    }
                    if let Some(tab) = self.importing.take()
                        && !std::mem::take(&mut self.cancelled_import)
                    {
                        self.imported = Some((tab, Err(ImportError::Worker)));
                    }
                    None
                }
                _ => None,
            };
            match reply {
                Some(Reply::Decode(source, p)) => {
                    self.pending = None;
                    self.insert(ctx, &source, p);
                }
                Some(Reply::Import(tab, result)) => {
                    self.importing = None;
                    if !std::mem::take(&mut self.cancelled_import) {
                        self.imported = Some((tab, result));
                    }
                }
                None => break,
            }
        }
        if let Some((path, tab)) = self.import_request.take() {
            // (Another, if the last one's thread is gone.)
            self.start(ctx);
            match self
                .worker
                .as_ref()
                .unwrap()
                .0
                .try_send(Job::Import(path, tab))
            {
                Ok(()) => self.importing = Some(tab),
                Err(mpsc::TrySendError::Full(Job::Import(path, tab))) => {
                    self.import_request = Some((path, tab))
                }
                Err(_) => self.imported = Some((tab, Err(ImportError::Worker))),
            }
        }
        self.prune();
    }
    pub(crate) fn cancel_import_for(&mut self, tab: u32) {
        if self
            .import_request
            .as_ref()
            .is_some_and(|(_, rec)| *rec == tab)
        {
            self.import_request = None;
        }
        if self.imported.as_ref().is_some_and(|(rec, _)| *rec == tab) {
            self.imported = None;
        }
        if self.importing == Some(tab) {
            self.cancelled_import = true;
        }
    }

    pub(crate) fn import_busy(&self) -> bool {
        self.importing.is_some() || self.imported.is_some() || self.import_request.is_some()
    }
    fn texture(
        &mut self,
        ctx: &egui::Context,
        source: &Arc<str>,
    ) -> Option<(egui::TextureHandle, f64)> {
        if let Some(i) = self
            .cache
            .iter()
            .position(|e| e.source.upgrade().is_some_and(|s| Arc::ptr_eq(&s, source)))
        {
            let entry = self.cache.remove(i);
            let texture = entry.texture.clone().map(|t| (t, entry.aspect));
            self.cache.push(entry);
            return texture;
        }
        if self.unavailable(source) {
            return None;
        }
        if self.pending.is_none() && self.importing.is_none() && self.import_request.is_none() {
            if !self.make_room(0) {
                self.deferred.push(Arc::downgrade(source));
                return None;
            }
            self.start(ctx);
            if self
                .worker
                .as_ref()
                .unwrap()
                .0
                .try_send(Job::Decode(source.clone()))
                .is_ok()
            {
                self.pending = Some(source.clone());
            }
        }
        None
    }
}

/// Images' opacity being set with a slider: how they're drawn meanwhile.
/// (The document changes once it's let go: one undo step.)
pub(crate) struct Strength {
    /// The document it's in (its recovery number): another's images can
    /// have the same ids.
    rec: u32,
    ids: Vec<String>,
    to: f32,
}

impl Studio {
    /// How strongly an image is drawn now, 0 to 1.
    fn image_strength(&self, image: &ImagePlacement) -> f32 {
        match &self.images.strength {
            Some(s) if s.rec == self.session.rec && s.ids.contains(&image.id) => s.to,
            _ => image.strength(),
        }
    }

    /// How strongly it's drawn, as a whole percentage.
    pub(crate) fn image_percent(&self, image: &ImagePlacement) -> u32 {
        (self.image_strength(image) * 100.).round() as u32
    }

    /// Once the slider's been let go: what it was set to, in the document.
    fn keep_image_strength(&mut self, ctx: &egui::Context) {
        if self.images.strength.is_none() {
            return;
        }
        // (The slider can still move in the frame it's let go in.)
        if ctx.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
            return;
        }
        let Some(s) = self.images.strength.take().filter(|s| s.rec == self.session.rec) else {
            return;
        };
        let percent = |v: f32| (v * 100.).round() as u32;
        if self
            .image_placements()
            .iter()
            .filter(|i| s.ids.contains(&i.id))
            .all(|i| percent(i.strength()) == percent(s.to))
        {
            return;
        }
        if let Err(e) = self.structural(|d| d.set_image_strength(&s.ids, s.to)) {
            self.status = tr!("Couldn't change it: {error}", error = e);
        }
    }

    /// A slider for how strongly the images `ids` are drawn, showing
    /// `image`'s.
    pub(crate) fn image_strength_slider(
        &mut self,
        ui: &mut egui::Ui,
        image: &ImagePlacement,
        ids: &[String],
    ) {
        ui.horizontal(|ui| {
            ui.add_space(10.);
            let mut v = f64::from(self.image_percent(image));
            let name = ui.label(tr("Opacity"));
            let r = crate::theme::slider_of(ui, &mut v, false, 0.0..=100.0, 1.0)
                .labelled_by(name.id);
            if r.changed() && crate::theme::slid(&r) {
                self.images.strength = Some(Strength {
                    rec: self.session.rec,
                    ids: ids.to_vec(),
                    to: (v / 100.) as f32,
                });
                ui.ctx().request_repaint();
            }
            ui.label(format!("{}%", self.image_percent(image)));
            ui.add_space(6.);
        });
    }

    /// Hide or lock images (`on`), or show or unlock them.
    pub(crate) fn flag_images(&mut self, ids: &[String], lock: bool, on: bool) {
        if let Err(e) = self.structural(|d| d.image_flag(ids, lock, on)) {
            self.status = tr!("Couldn't change it: {error}", error = e);
        } else if on {
            self.layout.images.retain(|id| !ids.contains(id));
        }
    }

    /// The menu of an image's row in Layers (its ⋮ in a compact one, or a
    /// right-click), as a layer's is: for the image, or all the selected
    /// ones when it's one of them. What's locked or hidden can't be
    /// selected, so that and its opacity are set here.
    pub(crate) fn image_menu_items(&mut self, ui: &mut egui::Ui, image: &ImagePlacement) {
        use crate::commands::Action as A;
        use crate::flyout::{RowIcon, menu_row, menu_separator};
        use crate::icons::Icon;
        ui.spacing_mut().item_spacing.y = 0.;
        let selected = self.selected_images();
        let free = selected.contains(&image.id);
        let ids = if free { selected } else { vec![image.id.clone()] };
        for (lock, on, set, unset, set_icon, unset_icon) in [
            (false, image.hidden, tr("Hide"), tr("Show"), Icon::EyeOff, Icon::Eye),
            (true, image.locked, tr("Lock"), tr("Unlock"), Icon::Lock, Icon::Lock),
        ] {
            let (label, icon) = if on { (unset, unset_icon) } else { (set, set_icon) };
            if menu_row(ui, RowIcon::Icon(icon), label, "", false, true).clicked() {
                self.flag_images(&ids, lock, !on);
                ui.close();
            }
        }
        menu_separator(ui);
        self.image_strength_slider(ui, image, &ids);
        if free {
            menu_separator(ui);
            self.action_row(ui, A::FlipH, tr("Flip Horizontal"), RowIcon::Icon(Icon::FlipH));
            self.action_row(ui, A::FlipV, tr("Flip Vertical"), RowIcon::Icon(Icon::FlipV));
            menu_separator(ui);
            if menu_row(ui, RowIcon::Icon(Icon::Close), tr("Delete"), "", false, true).clicked() {
                self.delete_selection();
                ui.close();
            }
        }
    }

    pub(crate) fn reject_busy_reference_import(&mut self) -> bool {
        if self.images.import_busy() {
            self.status =
                zigzag::tr!("A reference image is already being imported. Wait for it to finish.")
                    .to_owned();
            return true;
        }
        false
    }

    pub(crate) fn import_reference(&mut self, path: PathBuf) {
        if self.reject_busy_reference_import() {
            return;
        }
        let Some(ctx) = self.egui_ctx.clone() else {
            return;
        };
        self.images.start(&ctx);
        self.images.import_request = Some((path, self.session.rec));
        ctx.request_repaint();
    }
    pub(crate) fn poll_images(&mut self, ctx: &egui::Context) {
        self.images.poll(ctx);
        self.keep_image_strength(ctx);
        let Some((tab, _)) = &self.images.imported else {
            return;
        };
        if self.tab_of(*tab).is_none() {
            self.images.imported = None;
            return;
        }
        if self.session.rec != *tab
            || self.drag.is_some()
            || self.path_edit.drag.is_some()
            || self.editing
            || self.layout.fields.is_some()
            || self.layout.offset_dialog.is_some()
            || self.layout.cleanup_dialog.is_some()
        {
            // Complete the active gesture first: its snapshot predates the
            // import and would otherwise replace the new document.
            return;
        }
        let (_, result) = self.images.imported.take().unwrap();
        match result {
            Ok((source, p)) => {
                // Fit the initial viewport to 80 mm, retaining the source's aspect.
                let scale = 800. / p.original_size[0].max(p.original_size[1]) as f64;
                match self.structural(|d| {
                    let id = d.add_reference(
                        source.clone(),
                        p.original_size[0] as f64 * scale,
                        p.original_size[1] as f64 * scale,
                    )?;
                    // In the middle of the hoop (where it's added), and
                    // locked there: it's to trace over, and a drag meant
                    // for the artwork would put the two out of line.
                    d.image_flag(&[id], true, true)
                }) {
                    Ok(()) => {
                        self.images.insert(ctx, &source, Ok(p));
                        self.status = tr("Reference image added and locked. Right-click it in Layers to unlock it or change its opacity.").into();
                    }
                    Err(_) => self.status = ImportError::Worker.message(),
                }
            }
            Err(e) => self.status = e.message(),
        }
    }
    pub(crate) fn image_placements(&self) -> Vec<ImagePlacement> {
        let mut memo = self.images.geometry.borrow_mut();
        if memo.as_ref().is_none_or(|(rev, _)| *rev != self.doc.rev()) {
            *memo = Some((self.doc.rev(), self.doc.images().unwrap_or_default()));
        }
        memo.as_ref().unwrap().1.clone()
    }
    pub(crate) fn image_selectable_on_canvas(&self, i: &ImagePlacement) -> bool {
        !i.hidden
            && !i.locked
            && i.source.embedded_raster
            && !self.images.unavailable(&i.source.source)
    }

    pub(crate) fn pick_image(&self, p: zigzag::geom::P) -> Option<String> {
        self.image_placements()
            .into_iter()
            .rev()
            .find(|i| {
                if !self.image_selectable_on_canvas(i) {
                    return false;
                }
                let a = i.corners[0];
                let u = i.corners[1] - a;
                let v = i.corners[3] - a;
                let q = p - a;
                let det = u.x * v.y - u.y * v.x;
                let x = (q.x * v.y - q.y * v.x) / det;
                let y = (u.x * q.y - u.y * q.x) / det;
                (0. ..=1.).contains(&x) && (0. ..=1.).contains(&y)
            })
            .map(|i| i.id)
    }
    pub(crate) fn select_image(&mut self, id: String, add: bool) {
        use crate::layout::SelectionId;
        let id = SelectionId::Image(id);
        let mut selection = if add {
            self.selection_ids()
        } else {
            Vec::new()
        };
        if let Some(at) = selection.iter().position(|i| i == &id) {
            selection.remove(at);
        } else {
            selection.push(id);
        }
        self.set_selection_ids(&selection);
    }
    /// Reuse the canvas texture for layer previews, including hidden images.
    pub(crate) fn paint_image_thumb(
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        image: &ImagePlacement,
        cloth: Color32,
    ) {
        if !painter.clip_rect().intersects(rect) {
            return;
        }
        painter.rect_filled(rect, 3., cloth);
        if image.source.embedded_raster {
            let source = Arc::downgrade(&image.source.source);
            let frame = painter.ctx().cumulative_frame_nr();
            if let Some((_, used)) = self
                .images
                .layer_visible
                .iter_mut()
                .find(|(s, _)| s.ptr_eq(&source))
            {
                *used = frame;
            } else {
                self.images.layer_visible.push((source.clone(), frame));
                painter.ctx().request_repaint();
            }
            if let Some(entry) = self.images.cache.iter().find(|e| e.source.ptr_eq(&source))
                && let Some(t) = &entry.texture
            {
                let aspect = entry.aspect as f32;
                let side = rect.size();
                let size = if aspect >= 1. {
                    egui::vec2(side.x, side.y / aspect)
                } else {
                    egui::vec2(side.x * aspect, side.y)
                };
                painter.image(
                    t.id(),
                    Rect::from_center_size(rect.center(), size),
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                    Color32::WHITE,
                );
            } else {
                crate::icons::paint(
                    painter,
                    rect.shrink(3.),
                    crate::icons::Icon::Page,
                    Color32::GRAY,
                );
            }
        }
        painter.rect_stroke(
            rect,
            3.,
            egui::Stroke::new(1., Color32::from_black_alpha(40)),
            egui::StrokeKind::Inside,
        );
    }

    pub(crate) fn paint_images(&mut self, painter: &egui::Painter, rect: Rect) {
        let mut placements = Vec::new();
        for image in self.image_placements() {
            if image.hidden || !image.source.embedded_raster {
                continue;
            }
            let mut corners = image.corners;
            if let Some(drag) = &self.drag
                && drag.images.contains(&image.id)
            {
                corners = corners.map(|p| zigzag::geom::affine_apply(drag.m, p));
            }
            let screen = corners.map(|p| self.view.to_screen(rect, p));
            let bounds = screen
                .iter()
                .fold(Rect::NOTHING, |b, &p| b.union(Rect::from_min_max(p, p)));
            if !rect.intersects(bounds) {
                continue;
            }
            placements.push((image, corners));
        }
        let frame = painter.ctx().cumulative_frame_nr();
        self.images
            .layer_visible
            // (Seen this frame or the last: a floating panel's rows are
            // drawn after the canvas, so theirs are always a frame old.)
            .retain(|(s, used)| s.strong_count() != 0 && frame.saturating_sub(*used) <= 1);
        let mut visible: Vec<_> = placements
            .iter()
            .map(|(i, _)| Arc::downgrade(&i.source.source))
            .collect();
        for (source, _) in &self.images.layer_visible {
            if !visible.iter().any(|v| v.ptr_eq(source)) {
                visible.push(source.clone());
            }
        }
        self.images.set_visible(visible);
        for (image, mut corners) in placements {
            let Some((texture, ratio)) = self.images.texture(painter.ctx(), &image.source.source)
            else {
                continue;
            };
            let (mut lo, mut hi) = (Pos2::ZERO, Pos2::new(1., 1.));
            if image.aspect != "none" {
                let u = corners[1] - corners[0];
                let v = corners[3] - corners[0];
                let viewport = image.viewport[0] / image.viewport[1];
                let slice = image.aspect.contains("slice");
                let align = |min: &str, max: &str| {
                    if image.aspect.contains(min) {
                        0.
                    } else if image.aspect.contains(max) {
                        1.
                    } else {
                        0.5
                    }
                };
                let ax = align("xMin", "xMax");
                let ay = align("YMin", "YMax");
                let (sx, sy) = if (ratio > viewport) ^ slice {
                    (1., viewport / ratio)
                } else {
                    (ratio / viewport, 1.)
                };
                if slice {
                    let (sx, sy) = (1. / sx, 1. / sy);
                    lo = Pos2::new(((1. - sx) * ax) as f32, ((1. - sy) * ay) as f32);
                    hi = lo + egui::vec2(sx as f32, sy as f32);
                } else {
                    let a = corners[0] + u * ((1. - sx) * ax) + v * ((1. - sy) * ay);
                    corners = [a, a + u * sx, a + u * sx + v * sy, a + v * sy];
                }
            }
            let mut mesh = egui::Mesh::with_texture(texture.id());
            let color = Color32::from_white_alpha((self.image_strength(&image) * 255.).round() as u8);
            for (p, uv) in
                corners
                    .into_iter()
                    .zip([lo, Pos2::new(hi.x, lo.y), hi, Pos2::new(lo.x, hi.y)])
            {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: self.view.to_screen(rect, p),
                    uv,
                    color,
                });
            }
            mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
            painter.add(mesh);
        }
        let sources: Vec<_> = self
            .images
            .layer_visible
            .iter()
            .filter_map(|(s, _)| s.upgrade())
            .collect();
        for source in sources {
            let _ = self.images.texture(painter.ctx(), &source);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{History, Tool};
    use crate::layout::{DragMods, SelectionId};
    use std::time::{Duration, Instant};
    use zigzag::document::Document;
    use zigzag::geom::{P, translation};

    fn source() -> Arc<str> {
        Arc::from(format!(
            "data:image/png;base64,{}",
            STANDARD.encode(Raster::from_fn(4, 2, |_, _| [200, 100, 50, 255]).encode_png())
        ))
    }
    fn studio() -> Studio {
        let mut s = Studio::with_file(None, None);
        s.set_document(Document::empty());
        s.egui_ctx = Some(egui::Context::default());
        s.tool = Tool::Select;
        s
    }
    fn add(s: &mut Studio) -> String {
        let mut id = String::new();
        s.structural(|d| {
            id = d.add_reference(source(), 200., 100.)?;
            Ok(())
        })
        .unwrap();
        s.set_selection_ids(&[SelectionId::Image(id.clone())]);
        id
    }
    fn texture(s: &mut Studio) -> egui::TextureId {
        let ctx = s.egui_ctx.clone().unwrap();
        let src = s.doc.references[0].source.clone();
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            s.images.poll(&ctx);
            if let Some((t, _)) = s.images.texture(&ctx, &src) {
                return t.id();
            }
            assert!(Instant::now() < until, "worker didn't complete");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn reference_only_edits_and_history_keep_populated_stitch_plan() {
        let mut s = studio();
        let circles = (0..60)
            .map(|i| {
                format!(
                    r#"<circle id="c{i}" cx="{}" cy="{}" r="2"/>"#,
                    (i % 10) * 6,
                    (i / 10) * 6
                )
            })
            .collect::<String>();
        s.set_document(Document::from_svg(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">{circles}</svg>"#), "populated", None).unwrap());
        s.replan();
        assert!(s.design.stitch_count() > 0);
        let plans = s.replans;
        let stitches = s.design.stitch_count();
        let a = add(&mut s);
        let b = add(&mut s);
        s.plan_now();
        s.structural(|d| d.image_flag(&[a.clone()], true, true))
            .unwrap();
        s.structural(|d| d.image_flag(&[a.clone()], false, true))
            .unwrap();
        s.structural(|d| {
            d.reorder_image(&a, &b, true)?;
            Ok(())
        })
        .unwrap();
        s.set_selection_ids(&[SelectionId::Image(b.clone())]);
        s.begin_drag(None, P::default());
        s.update_drag(P::new(40., 20.), DragMods::default());
        s.end_drag();
        s.structural(|d| d.delete_images(&[a.clone()])).unwrap();
        assert!(!s.dirty);
        s.plan_now();
        while !s.undo.is_empty() {
            assert!(s.apply_history(History::Undo));
            assert!(!s.dirty);
            s.plan_now();
        }
        while !s.redo.is_empty() {
            assert!(s.apply_history(History::Redo));
            assert!(!s.dirty);
            s.plan_now();
        }
        assert_eq!(s.replans, plans);
        assert_eq!(s.design.stitch_count(), stitches);

        // The same transform carrying embroidery still replans, including history.
        let uid = s.doc.shapes[0].uid;
        s.set_selection_ids(&[SelectionId::Image(b.clone()), SelectionId::Shape(uid)]);
        assert!(s.transform_selected(translation(P::new(20., 30.)), "Moved"));
        assert!(s.dirty);
        s.plan_now();
        assert_eq!(s.replans, plans + 1);
        s.apply_history(History::Undo);
        s.plan_now();
        assert_eq!(s.replans, plans + 2);
        s.apply_history(History::Redo);
        s.plan_now();
        assert_eq!(s.replans, plans + 3);
        // Reference edits must not hide in-place embroidery or hoop settings.
        s.structural(|d| {
            d.shapes[0].params.kind = Some(zigzag::params::Kind::Skip);
            d.settings.hoop = (90., 90.);
            d.image_flag(&[b], true, true)
        })
        .unwrap();
        assert!(s.dirty);
        s.plan_now();
        assert_eq!(s.replans, plans + 4);
    }

    #[test]
    fn reference_optimization_preserves_renaming_and_history_names() {
        let mut s = studio();
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect id="original" width="10" height="10"/></svg>"#;
        s.set_document(Document::from_svg(svg, "art", None).unwrap());
        s.replan();
        add(&mut s);
        s.structural(|d| d.rename(0, "renamed")).unwrap();
        s.plan_now();
        assert_eq!(s.names[0], "renamed");
        assert!(s.apply_history(History::Undo));
        s.plan_now();
        assert_eq!(s.names[0], "original");
        assert!(s.apply_history(History::Redo));
        s.plan_now();
        assert_eq!(s.names[0], "renamed");
    }

    #[test]
    fn reference_edit_during_background_plan_keeps_pending_result() {
        let mut s = studio();
        s.set_document(Document::from_svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="10" height="10"/></svg>"#, "art", None).unwrap());
        s.replan();
        let id = add(&mut s);
        let plans = s.replans;
        s.doc.shapes[0].params.kind = Some(zigzag::params::Kind::Run);
        s.dirty = true;
        s.planner.slow = true;
        let ctx = s.egui_ctx.clone().unwrap();
        s.plan_changes(&ctx);
        assert!(s.planner.pending);
        s.structural(|d| d.image_flag(&[id], false, true)).unwrap();
        assert!(!s.dirty);
        assert!(s.planner.pending);
        let until = Instant::now() + Duration::from_secs(5);
        while s.planner.pending {
            s.take_plan();
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(s.replans, plans + 1);
        assert_eq!(s.design.stitch_count(), s.doc.plan().stitch_count());
    }

    #[test]
    fn reference_import_errors_are_localized_and_busy_import_is_explicit() {
        let mut s = studio();
        s.import_reference(PathBuf::from("first.png"));
        s.import_reference(PathBuf::from("second.png"));
        assert_eq!(
            s.images.import_request.as_ref().unwrap().0,
            PathBuf::from("first.png")
        );
        assert_eq!(
            s.status,
            zigzag::tr!("A reference image is already being imported. Wait for it to finish.")
        );
        s.run_action(crate::commands::Action::ImportReference);
        assert!(s.status.contains("already being imported"));
        s.images.import_request = None;
        for error in [
            ImportError::Read,
            ImportError::TooLarge,
            ImportError::Invalid,
            ImportError::Worker,
        ] {
            let expected = error.message();
            s.images.imported = Some((s.session.rec, Err(error)));
            s.poll_images(&s.egui_ctx.clone().unwrap());
            assert_eq!(s.status, expected);
            assert!(s.doc.references.is_empty());
            assert!(s.undo.is_empty());
        }
        assert_eq!(
            import(std::path::Path::new("/no/such/image.png")).err(),
            Some(ImportError::Read)
        );
        let file =
            std::env::temp_dir().join(format!("zigzag-reference-invalid-{}", std::process::id()));
        std::fs::write(&file, b"invalid raster").unwrap();
        assert_eq!(import(&file).err(), Some(ImportError::Invalid));
        let large = std::fs::OpenOptions::new().write(true).open(&file).unwrap();
        large.set_len(MAX_BYTES as u64 + 1).unwrap();
        drop(large);
        assert_eq!(import(&file).err(), Some(ImportError::TooLarge));
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn reference_images_full_visible_cache_does_not_redecode_until_view_changes() {
        let ctx = egui::Context::default();
        let mut cache = Images::default();
        let sources: Vec<_> = (0..=MAX_TEXTURES)
            .map(|i| Arc::<str>::from(format!("image-{i}")))
            .collect();
        cache.set_visible(sources.iter().map(Arc::downgrade).collect());
        let pixels = || Pixels {
            size: [1, 1],
            original_size: [1, 1],
            rgba: vec![255; 4],
        };
        for src in &sources[..MAX_TEXTURES] {
            cache.insert(&ctx, src, Ok(pixels()));
        }
        let first = cache.texture(&ctx, &sources[0]).unwrap().0.id();
        let extra = sources.last().unwrap();
        for _ in 0..100 {
            assert!(cache.texture(&ctx, extra).is_none());
            assert!(
                cache.pending.is_none(),
                "over-budget image must not repeatedly decode"
            );
            assert_eq!(cache.texture(&ctx, &sources[0]).unwrap().0.id(), first);
        }
        assert_eq!(cache.deferred.len(), 1);
        cache.set_visible(vec![Arc::downgrade(extra)]);
        assert!(!cache.unavailable(extra));
        cache.insert(&ctx, extra, Ok(pixels()));
        assert!(cache.texture(&ctx, extra).is_some());
        assert_eq!(
            cache.cache.iter().filter(|e| e.texture.is_some()).count(),
            MAX_TEXTURES
        );
    }

    #[test]
    fn reference_images_import_waits_for_drag_and_cancels_when_document_is_replaced() {
        let mut s = studio();
        let id = add(&mut s);
        let ctx = s.egui_ctx.clone().unwrap();
        let reply = || {
            Ok((
                source(),
                Pixels {
                    size: [4, 2],
                    original_size: [4, 2],
                    rgba: vec![255; 32],
                },
            ))
        };
        s.begin_drag(None, P::default());
        s.images.imported = Some((s.session.rec, reply()));
        s.poll_images(&ctx);
        assert_eq!(s.doc.images().unwrap().len(), 1);
        assert!(
            s.images.imported.is_some(),
            "import waits for the existing gesture"
        );
        s.update_drag(P::new(50., 20.), DragMods::default());
        s.end_drag();
        s.poll_images(&ctx);
        assert_eq!(s.doc.images().unwrap().len(), 2);
        assert!(s.doc.images().unwrap().iter().any(|i| i.id == id));
        s.images.imported = Some((s.session.rec, reply()));
        s.set_document(Document::empty());
        s.poll_images(&ctx);
        assert!(
            s.doc.images().unwrap().is_empty(),
            "stale import cannot enter the replacement document"
        );
    }

    #[test]
    fn reference_images_layers_reorder_and_transform_panel() {
        use egui_kittest::{Harness, kittest::Queryable};
        let mut doc = Document::empty();
        let a = doc.add_reference(source(), 200., 100.).unwrap();
        let b = doc.add_reference(source(), 100., 100.).unwrap();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400., 1000.))
            .with_step_dt(1. / 60.)
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] =
            Some(crate::dock::PanelId::Objects);
        h.state_mut().dock.reveal(crate::dock::PanelId::Transform);
        h.state_mut().set_document(doc);
        h.run_steps(5);
        let mut rows: Vec<_> = h.query_all_by_label("Image").map(|n| n.rect()).collect();
        rows.sort_by(|a, b| a.center().y.total_cmp(&b.center().y));
        assert_eq!(rows.len(), 2);
        let from = Pos2::new(rows[0].left() + 112., rows[0].center().y);
        let to = Pos2::new(rows[1].left() + 112., rows[1].bottom() - 3.);
        h.hover_at(from);
        h.run_steps(1);
        h.drag_at(from);
        h.run_steps(1);
        for k in 1..=4 {
            h.hover_at(from + (to - from) * (k as f32 / 4.));
            h.run_steps(1);
        }
        h.drop_at(to);
        h.run_steps(4);
        let order = |s: &Studio| {
            s.doc
                .images()
                .unwrap()
                .into_iter()
                .map(|i| i.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(order(h.state()), vec![b.clone(), a.clone()]);
        assert_eq!(h.state().undo.len(), 1);
        assert_eq!(h.state().selected_images(), vec![b.clone()]);
        assert!(
            h.query_by_label("X").is_some(),
            "native position field for reference"
        );
        assert!(
            h.query_by_label("Rotation angle").is_some(),
            "native rotate field for reference"
        );
        let before = h.state().doc.images().unwrap()[0].corners;
        h.get_by_label("Flip Horizontal").click();
        h.run_steps(3);
        assert_ne!(h.state().doc.images().unwrap()[0].corners, before);
        assert_eq!(h.state().undo.len(), 2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(3);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(3);
        assert_eq!(order(h.state()), vec![a, b]);
    }

    #[test]
    fn reference_images_canvas_and_layer_controls_use_real_pointer_events() {
        use egui_kittest::{Harness, kittest::Queryable};
        let mut doc = Document::empty();
        let id = doc.add_reference(source(), 200., 100.).unwrap();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400., 900.))
            .with_step_dt(1. / 60.)
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] =
            Some(crate::dock::PanelId::Objects);
        h.state_mut().set_document(doc);
        h.state_mut().tool = Tool::Select;
        h.run_steps(4);
        let click = |h: &mut Harness<'_, Studio>, pos: Pos2| {
            h.hover_at(pos);
            h.run_steps(1);
            h.drag_at(pos);
            h.run_steps(1);
            h.drop_at(pos);
            h.run_steps(4);
        };
        let row = h.get_by_label("Image").rect();
        let center = h
            .state()
            .view
            .to_screen(h.state().canvas_rect, P::default());
        click(&mut h, center);
        assert_eq!(h.state().selected_images(), vec![id.clone()]);
        let before = h.state().doc.images().unwrap()[0].bounds();
        let end = center + egui::vec2(40., 20.);
        h.hover_at(center);
        h.drag_at(center);
        h.run_steps(1);
        h.hover_at(end);
        h.run_steps(2);
        h.drop_at(end);
        h.run_steps(4);
        assert!(
            (h.state().doc.images().unwrap()[0].bounds().center() - before.center()).len() > 1.
        );
        assert_eq!(h.state().undo.len(), 1);
        let moved = h.state().doc.images().unwrap()[0].corners;
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(4);
        assert!(
            (h.state().doc.images().unwrap()[0].bounds().center() - before.center()).len() < 0.01
        );
        h.state_mut().apply_history(History::Redo);
        h.run_steps(2);
        assert_eq!(h.state().doc.images().unwrap()[0].corners, moved);
        h.state_mut().apply_history(History::Undo);
        h.run_steps(2);
        let handle = h
            .state()
            .selection_screen_rect(h.state().canvas_rect)
            .unwrap()
            .right_bottom();
        let target = handle + egui::vec2(30., 15.);
        h.hover_at(handle);
        h.drag_at(handle);
        h.run_steps(1);
        h.hover_at(target);
        h.run_steps(2);
        h.drop_at(target);
        h.run_steps(4);
        assert!(h.state().doc.images().unwrap()[0].bounds().width() > before.width());
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(4);
        // The eye and lock are the same columns as the regular Layers list.
        click(&mut h, Pos2::new(row.left() + 27., row.center().y));
        assert!(h.state().doc.images().unwrap()[0].locked);
        assert!(!h.state().has_selection());
        click(&mut h, Pos2::new(row.left() + 27., row.center().y));
        assert!(!h.state().doc.images().unwrap()[0].locked);
        click(&mut h, Pos2::new(row.left() + 9., row.center().y));
        assert!(h.state().doc.images().unwrap()[0].hidden);
        click(&mut h, Pos2::new(row.left() + 9., row.center().y));
        assert!(!h.state().doc.images().unwrap()[0].hidden);
    }

    #[test]
    fn reference_images_fit_to_hoop_keeps_backdrop_aligned_and_selection_local() {
        let uri = source();
        let xml = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="200mm" viewBox="0 0 200 200"><image id="ref" width="180" height="180" href="{uri}" data-locked="true"/><rect id="art" width="180" height="180" fill="red"/></svg>"#
        );
        let mut s = studio();
        s.set_document(Document::from_svg(&xml, "fit", None).unwrap());
        let before = s.doc.to_svg().unwrap();
        let scale = s.fit_to_hoop(true).unwrap();
        assert!(scale < 1.);
        let image = s.doc.images().unwrap()[0].bounds();
        let art = crate::app::shape_bounds(&s.doc.shapes[0]);
        assert!((image.width() - art.width()).abs() < 0.01);
        assert!((image.center() - art.center()).len() < 0.01);
        assert_eq!(s.undo.len(), 1);
        s.apply_history(History::Undo);
        assert_eq!(s.doc.to_svg().unwrap(), before);
        s.doc.image_flag(&["ref".into()], true, false).unwrap();
        s.set_selection_ids(&[SelectionId::Image("ref".into())]);
        let art = crate::app::shape_bounds(&s.doc.shapes[0]);
        assert!(s.fit_to_hoop(false).is_some());
        let after = crate::app::shape_bounds(&s.doc.shapes[0]);
        assert!((after.width() - art.width()).abs() < 0.01);
        assert!((after.center() - art.center()).len() < 0.01);
    }

    #[test]
    fn reference_images_mixed_selection_moves_in_one_history_step() {
        let mut s = studio();
        s.set_document(Document::from_svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect id="art" width="10" height="10" fill="red"/></svg>"#, "mixed", None).unwrap());
        let id = add(&mut s);
        let uid = s.doc.shapes[0].uid;
        s.set_selection_ids(&[SelectionId::Shape(uid), SelectionId::Image(id)]);
        let before = s.doc.to_svg().unwrap();
        let shape = crate::app::shape_bounds(&s.doc.shapes[0]);
        let image = s.doc.images().unwrap()[0].bounds();
        let steps = s.undo.len();
        assert!(s.transform_selected(translation(P::new(30., 40.)), "Moved"));
        assert_eq!(s.undo.len(), steps + 1);
        assert_eq!(s.selection_ids().len(), 2);
        assert!(
            (crate::app::shape_bounds(&s.doc.shapes[0]).center()
                - shape.center()
                - P::new(30., 40.))
            .len()
                < 0.001
        );
        assert!(
            (s.doc.images().unwrap()[0].bounds().center() - image.center() - P::new(30., 40.))
                .len()
                < 0.001
        );
        assert_eq!(s.doc.shapes.len(), 1);
        s.apply_history(History::Undo);
        assert_eq!(s.doc.to_svg().unwrap(), before);
    }

    #[test]
    fn reference_images_import_worker_downscales_and_keeps_the_destination_tab() {
        let mut s = studio();
        let file = std::env::temp_dir().join(format!(
            "zigzag-reference-import-{}.png",
            std::process::id()
        ));
        std::fs::write(
            &file,
            Raster::from_fn(4096, 2, |_, _| [20, 40, 60, 255]).encode_png(),
        )
        .unwrap();
        s.import_reference(file.clone());
        s.poll_images(&s.egui_ctx.clone().unwrap());
        assert!(s.doc.images().unwrap().is_empty());
        s.new_tab();
        let until = Instant::now() + Duration::from_secs(5);
        while s.images.imported.is_none() {
            s.poll_images(&s.egui_ctx.clone().unwrap());
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            s.doc.images().unwrap().is_empty(),
            "worker can't import into another tab"
        );
        s.switch_tab(0);
        s.poll_images(&s.egui_ctx.clone().unwrap());
        let original = std::fs::read(&file).unwrap();
        std::fs::remove_file(file).unwrap();
        assert_eq!(s.doc.images().unwrap().len(), 1);
        let stored = s.doc.references[0].source.split_once(',').unwrap().1;
        assert_eq!(STANDARD.decode(stored).unwrap(), original);
        assert_eq!(
            s.images.cache[0].texture.as_ref().unwrap().size(),
            [2048, 1]
        );
        assert_eq!(s.undo.len(), 1);
        s.apply_history(History::Undo);
        assert!(s.doc.images().unwrap().is_empty());
        s.apply_history(History::Redo);
        assert_eq!(s.doc.images().unwrap().len(), 1);
    }

    #[test]
    fn an_imported_reference_is_centered_and_locked_in_one_step() {
        let mut s = studio();
        let file = std::env::temp_dir().join(format!(
            "zigzag-reference-locked-{}.png",
            std::process::id()
        ));
        std::fs::write(&file, Raster::from_fn(40, 20, |_, _| [20, 40, 60, 255]).encode_png())
            .unwrap();
        s.import_reference(file.clone());
        let until = Instant::now() + Duration::from_secs(5);
        while s.doc.images().unwrap().is_empty() {
            s.poll_images(&s.egui_ctx.clone().unwrap());
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(2));
        }
        std::fs::remove_file(file).unwrap();
        let image = s.doc.images().unwrap()[0].clone();
        assert!(image.locked && !image.hidden);
        assert!(image.bounds().center().len() < 0.01, "in the middle of the hoop");
        assert_eq!(s.pick_image(P::default()), None, "a drag there is the artwork's");
        assert!(!s.has_selection());
        assert!(s.status.contains("locked"), "{}", s.status);
        assert_eq!(s.undo.len(), 1);
        s.apply_history(History::Undo);
        assert!(s.doc.images().unwrap().is_empty());
    }

    #[test]
    fn an_opacity_being_set_is_its_own_documents() {
        let mut s = studio();
        let id = add(&mut s);
        let steps = s.undo.len();
        let set = |s: &mut Studio, to| {
            s.images.strength = Some(Strength {
                rec: s.session.rec,
                ids: vec![id.clone()],
                to,
            });
        };
        let ctx = s.egui_ctx.clone().unwrap();
        // The same as it is: no undo step.
        set(&mut s, 0.35);
        s.keep_image_strength(&ctx);
        assert!(s.images.strength.is_none());
        assert_eq!(s.undo.len(), steps);
        // Another tab, whose image has the same id.
        set(&mut s, 0.8);
        s.new_tab();
        s.set_document(Document::empty());
        assert_eq!(add(&mut s), id);
        let image = s.image_placements()[0].clone();
        s.images.strength = Some(Strength {
            rec: s.session.rec + 1000,
            ids: vec![id.clone()],
            to: 0.8,
        });
        assert_eq!(s.image_percent(&image), 35);
        s.keep_image_strength(&ctx);
        assert_eq!(s.image_placements()[0].shown, None);
        // Or another document in this tab.
        set(&mut s, 0.8);
        assert_eq!(s.image_percent(&image), 80, "shown meanwhile");
        s.set_document(Document::empty());
        assert!(s.images.strength.is_none());
    }

    #[test]
    fn reference_images_lock_hide_delete_and_import_are_ordinary_undo_steps() {
        let mut s = studio();
        let id = add(&mut s);
        let center = s.selection_bounds().center();
        s.run_action(crate::commands::Action::Lock);
        assert!(s.doc.images().unwrap()[0].locked);
        assert_eq!(s.pick_image(center), None);
        assert!(!s.has_selection());
        s.apply_history(History::Undo);
        assert!(!s.doc.images().unwrap()[0].locked);
        s.set_selection_ids(&[SelectionId::Image(id.clone())]);
        s.run_action(crate::commands::Action::Hide);
        assert!(s.doc.images().unwrap()[0].hidden);
        assert_eq!(s.pick_image(center), None);
        assert!(!s.transform_selected(translation(P::new(10., 0.)), "Moved"));
        s.apply_history(History::Undo);
        s.set_selection_ids(&[SelectionId::Image(id)]);
        s.delete_selection();
        assert!(s.doc.images().unwrap().is_empty());
        s.apply_history(History::Undo);
        assert_eq!(s.doc.images().unwrap().len(), 1);
        s.apply_history(History::Undo); // image insertion
        assert!(s.doc.images().unwrap().is_empty());
        s.apply_history(History::Redo);
        assert_eq!(s.doc.images().unwrap().len(), 1);
    }

    #[test]
    fn reference_images_lazy_worker_texture_reuse_across_real_tab_switches() {
        let mut s = studio();
        add(&mut s);
        assert!(
            s.images.worker.is_none(),
            "inserting doesn't decode on UI thread"
        );
        let source = s.doc.references[0].source.clone();
        let id = texture(&mut s);
        let snapshot = s.doc.clone();
        s.new_tab();
        s.images.poll(s.egui_ctx.as_ref().unwrap());
        assert_eq!(s.images.cache.len(), 1);
        s.switch_tab(0);
        assert!(Arc::ptr_eq(&source, &s.doc.references[0].source));
        assert_eq!(texture(&mut s), id);
        assert!(s.images.pending.is_none());
        assert!(Arc::ptr_eq(&snapshot.references, &s.doc.references));
        drop(snapshot);
        drop(source);
        s.set_document(Document::empty());
        s.images.prune();
        assert!(
            s.images.cache.is_empty(),
            "closed document releases its texture"
        );
    }

    #[test]
    fn reference_images_embedded_svg_hidden_external_invalid_and_repaint_lifecycle() {
        let ctx = egui::Context::default();
        let repaints = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = repaints.clone();
        ctx.set_request_repaint_callback(move |_| {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        let uri = source();
        let input = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><image x="5" y="10" width="30" height="20" href="{uri}"/><image width="30" height="20" href="https://example.invalid/private.png"/></svg>"#
        );
        let mut s = studio();
        s.set_document(Document::from_svg(&input, "embedded", None).unwrap());
        s.egui_ctx = Some(ctx.clone());
        assert!(s.images.worker.is_none());
        assert_eq!(s.doc.images().unwrap().len(), 2);
        let painter = ctx.layer_painter(egui::LayerId::background());
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(400., 400.));
        let image_id = s.doc.images().unwrap()[0].id.clone();
        s.doc.image_flag(&[image_id.clone()], false, true).unwrap();
        s.paint_images(&painter, rect);
        assert!(
            s.images.worker.is_none(),
            "hidden and external images don't start a decoder"
        );
        s.doc.image_flag(&[image_id], false, false).unwrap();
        s.paint_images(&painter, rect);
        assert!(s.images.worker.is_some());
        let texture = texture(&mut s);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            s.paint_images(ui.painter(), rect);
        });
        output.textures_delta.clear();
        let meshes: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == texture => Some(mesh),
                _ => None,
            })
            .collect();
        assert_eq!(
            meshes.len(),
            1,
            "ordinary embedded SVG image is painted; external image isn't"
        );
        assert_eq!(meshes[0].vertices.len(), 4);
        assert!(
            meshes[0].vertices.iter().all(|v| v.color.a() == 89),
            "reference is dimmed"
        );
        assert!(repaints.load(std::sync::atomic::Ordering::Relaxed) > 0);
        let invalid: Arc<str> = Arc::from("data:image/png;base64,aW52YWxpZA==");
        assert!(decode(&invalid).is_err());
        assert!(decode("file:///tmp/private.png").is_err());
        assert!(decode("https://example.invalid/private.png").is_err());
        s.images.insert(&ctx, &invalid, Err("invalid".into()));
        assert!(s.images.texture(&ctx, &invalid).is_none());
        assert!(
            s.images.pending.is_none(),
            "failed source isn't retried every frame"
        );
    }
}
