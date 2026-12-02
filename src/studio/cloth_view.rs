//! The fabric under the design: its weave or knit ([`zigzag::cloth`]),
//! tinted with the preview color.
//!
//! A small piece of fabric repeated is seen to repeat when zoomed out, so
//! each [`Level`](Size::Level) of zoom has a piece twice as wide as the one
//! closer in, in as many pixels: about a screenful, whatever the zoom. Two
//! fade into each other as the view goes from one to the next. Shading too
//! broad for any of them ([`zigzag::cloth::folds`]) is a layer of its own.
//!
//! Pieces are made on threads when a view first needs them, kept as
//! textures, and the ones unused longest dropped. They fit every color,
//! which is only the tint they're drawn with, so a frame costs a few
//! rectangles however the view or the color changes. They're egui's own
//! shapes, so OpenGL, wgpu and the CPU stitch painter's canvas all draw the
//! same. Until a piece is ready, the nearest there is shows, or the plain
//! color.

use crate::canvas::{View, color32};
use eframe::egui::{self, Color32, Rect, Sense, Stroke, TextureHandle, TextureOptions, Vec2};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use zigzag::cloth::{Cloth, FINEST, FOLDS, TILE, Tone, folds_on, glow_on, lifted, sheen_on, smoothstep};
use zigzag::i18n::{tr, trc};

/// A piece's pixels a side, and the closest one's width in tiles.
const PIECE_PX: usize = 1024;
const PIECE_TILES: i32 = 2;
/// The level furthest out (512 mm a piece: all that the view's least zoom
/// needs).
const LAST: u8 = 5;
/// Pieces kept, of all the fabrics' (8 MB each).
const KEEP: usize = 8;
/// A piece whose turn to be made comes when no frame has wanted it for
/// this many (the view has moved on) isn't made.
const STALE_FRAMES: u64 = 30;
/// A swatch's piece is one tile, small: opening the library makes one of
/// each fabric.
const SWATCH_PX: usize = 128;
/// How close swatches show the fabric, points a millimeter.
const SWATCH_SCALE: f32 = 6.0;
/// How tall the library gets before it scrolls, points.
const LIBRARY_H: f32 = 380.0;

/// What the preview is on: a color, and the fabric it tints (none: the
/// color alone).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    pub color: [u8; 3],
    pub look: Option<Cloth>,
}

impl Ground {
    pub fn of(s: &zigzag::document::Settings) -> Ground {
        Ground { color: s.cloth, look: s.cloth_look }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Size {
    Swatch,
    /// From 0, the closest.
    Level(u8),
}

impl Size {
    /// How many tiles across, and pixels.
    fn piece(self) -> (i32, usize) {
        match self {
            Size::Swatch => (1, SWATCH_PX),
            Size::Level(k) => (PIECE_TILES << k, PIECE_PX),
        }
    }
}

/// A piece of a fabric, as textures.
struct Piece {
    tint: TextureHandle,
    glow: TextureHandle,
    /// Its width, mm.
    span: f32,
    tone: Tone,
}

struct Entry {
    /// None: being made (or there was no thread to make it on).
    piece: Option<Arc<Piece>>,
    /// The frame it was last wanted in.
    used: u64,
}

/// The textures of [`zigzag::cloth::folds`] and [`zigzag::cloth::sheen`].
#[derive(Clone)]
struct Folds {
    dark: TextureHandle,
    sheen: TextureHandle,
}

#[derive(Default)]
struct Store {
    pieces: HashMap<(Cloth, Size), Entry>,
    tones: HashMap<Cloth, Tone>,
    folds: Option<Folds>,
    folds_making: bool,
    last_level_frame: u64,
}

/// The fabrics made so far. One for the whole window (in egui's memory),
/// shared by every tab and panel.
#[derive(Clone, Default)]
struct Shared {
    store: Arc<Mutex<Store>>,
    /// Held while a level's piece is made: one at a time, each on a few
    /// threads.
    turn: Arc<Mutex<()>>,
}

impl Shared {
    fn of(ctx: &egui::Context) -> Shared {
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Shared>(egui::Id::NULL).clone())
    }

    /// (Nothing of egui's is called, made or dropped while it's held:
    /// those take locks of their own, and the frame waits on this one.)
    fn lock(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// A texture that's added to what's under it (no alpha) or, `dark`, that
/// darkens it (only alpha).
fn texture(ctx: &egui::Context, n: usize, v: &[u8], color: fn(u8) -> Color32) -> TextureHandle {
    let image = egui::ColorImage::new([n, n], v.iter().map(|&v| color(v)).collect());
    ctx.load_texture("cloth", image, TextureOptions::LINEAR_REPEAT)
}

fn added(v: u8) -> Color32 {
    Color32::from_rgba_premultiplied(v, v, v, 0)
}

fn make(ctx: &egui::Context, cloth: Cloth, size: Size, tone: Tone) -> Piece {
    let (reps, n) = size.piece();
    // (Not all of them: the app is drawing meanwhile.)
    let threads = match size {
        Size::Swatch => 1,
        Size::Level(_) => std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 4)),
    };
    let tile = zigzag::cloth::tile(cloth, &tone, reps, n, threads);
    Piece {
        tint: texture(ctx, n, &tile.tint, Color32::from_gray),
        glow: texture(ctx, n, &tile.glow, added),
        span: TILE * reps as f32,
        tone,
    }
}

/// `cloth`'s piece of `size`, if it's ready; if not, it's begun.
fn piece(ctx: &egui::Context, cloth: Cloth, size: Size) -> Option<Arc<Piece>> {
    let shared = Shared::of(ctx);
    let frame = ctx.cumulative_frame_nr();
    let mut store = shared.lock();
    if size != Size::Swatch {
        store.last_level_frame = store.last_level_frame.max(frame);
    }
    if let Some(e) = store.pieces.get_mut(&(cloth, size)) {
        e.used = frame;
        return e.piece.clone();
    }
    store.pieces.insert((cloth, size), Entry { piece: None, used: frame });
    drop(store);
    let (theirs, ctx) = (shared.clone(), ctx.clone());
    let spawned = std::thread::Builder::new().name("cloth".into()).spawn(move || {
        let key = (cloth, size);
        let level = size != Size::Swatch;
        let _turn = level.then(|| theirs.turn.lock().unwrap_or_else(|e| e.into_inner()));
        let now = ctx.cumulative_frame_nr();
        if level {
            let mut store = theirs.lock();
            let last_level = store.last_level_frame;
            if store
                .pieces
                .get(&key)
                .is_some_and(|e| e.used + STALE_FRAMES < now || e.used + 2 < last_level)
            {
                store.pieces.remove(&key);
                return;
            }
        }
        let cached_tone = theirs.lock().tones.get(&cloth).copied();
        let tone = match cached_tone {
            Some(t) => t,
            None => {
                let t = Tone::of(cloth);
                theirs.lock().tones.entry(cloth).or_insert(t);
                t
            }
        };
        let made = Arc::new(make(&ctx, cloth, size, tone));
        let make_folds = {
            let mut store = theirs.lock();
            if store.folds.is_none() && !store.folds_making {
                store.folds_making = true;
                true
            } else {
                false
            }
        };
        let folds = make_folds.then(|| {
            let (n, dark) = (256, |v| Color32::from_black_alpha(v));
            Folds {
                dark: texture(&ctx, n, &zigzag::cloth::folds(n), dark),
                sheen: texture(&ctx, n, &zigzag::cloth::sheen(n), added),
            }
        });
        let now = ctx.cumulative_frame_nr();
        let (mut spare, mut dropped) = (folds, Vec::new());
        let mut store = theirs.lock();
        if make_folds {
            store.folds_making = false;
        }
        if store.folds.is_none() {
            store.folds = spare.take();
        }
        if let Some(e) = store.pieces.get_mut(&key) {
            e.piece = Some(made);
        }
        // The longest unused make way (none that's on show).
        loop {
            let levels = store.pieces.iter().filter(|(k, e)| k.1 != Size::Swatch && e.piece.is_some());
            if levels.clone().count() <= KEEP {
                break;
            }
            let oldest = levels.filter(|(_, e)| e.used + 2 < now).min_by_key(|(_, e)| e.used).map(|(k, _)| *k);
            let Some(oldest) = oldest else { break };
            dropped.extend(store.pieces.remove(&oldest));
        }
        drop(store);
        drop((spare, dropped));
        ctx.request_repaint();
    });
    if spawned.is_err() {
        shared.lock().pieces.remove(&(cloth, size));
    }
    None
}

/// The pieces to draw at `ppm` pixels a millimeter: the nearest level's
/// and, coming up to the next one out, that and how far it's faded in.
fn pieces(ctx: &egui::Context, cloth: Cloth, ppm: f32) -> Option<(Arc<Piece>, Option<(Arc<Piece>, f32)>)> {
    let x = (FINEST / (0.75 * ppm.max(1e-3))).log2().clamp(0.0, LAST as f32);
    let k = x as u8;
    let fade = if k < LAST { smoothstep(0.7, 1.0, x.fract()) } else { 0.0 };
    let near = piece(ctx, cloth, Size::Level(k));
    let far = (fade > 0.0).then(|| piece(ctx, cloth, Size::Level(k + 1))).flatten();
    match (near, far) {
        (Some(n), f) => Some((n, f.map(|f| (f, fade)))),
        (None, Some(f)) => Some((f, None)),
        (None, None) => {
            // Until it's made: the nearest to it there is.
            let shared = Shared::of(ctx);
            let store = shared.lock();
            let ready = (0..=LAST).filter_map(|l| {
                let p = store.pieces.get(&(cloth, Size::Level(l)))?.piece.clone()?;
                Some((l.abs_diff(k), p))
            });
            ready.min_by_key(|(d, _)| *d).map(|(_, p)| (p, None))
        }
    }
}

/// Fill `r` (rounded by `radius`) with the fabric, its weave at its real
/// size and fixed to the design, seen through `view` (whose canvas is
/// `canvas`).
pub fn fill(painter: &egui::Painter, r: Rect, radius: f32, canvas: Rect, view: &View, on: Ground) {
    let mm = |p| {
        let q = view.to_design(canvas, p);
        egui::pos2(q.x as f32 / 10.0, q.y as f32 / 10.0)
    };
    let part = Rect::from_min_max(mm(r.min), mm(r.max));
    let ppm = view.scale * painter.ctx().pixels_per_point();
    match on.look.and_then(|c| Some((c, pieces(painter.ctx(), c, ppm)?))) {
        Some((c, (near, far))) => paint(painter, r, radius, part, ppm, (c, on.color), &near, far),
        None => _ = painter.rect_filled(r, radius, color32(on.color)),
    }
}

/// Fill `r` with `part` (mm) of a cloth in a color, at `ppm` pixels a
/// millimeter: from a piece and, over it, another and how far that one's
/// faded in.
#[allow(clippy::too_many_arguments)]
fn paint(
    painter: &egui::Painter,
    r: Rect,
    radius: f32,
    part: Rect,
    ppm: f32,
    (cloth, color): (Cloth, [u8; 3]),
    near: &Piece,
    far: Option<(Arc<Piece>, f32)>,
) {
    let tone = near.tone;
    let detail = smoothstep(1.5, 3.5, cloth.pitch() * ppm);
    let base = lifted(color, tone.dyed);
    let glow = glow_on(cloth, color);
    let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    let draw = |texture: &TextureHandle, span: Vec2, color: Color32| {
        let uv = Rect::from_min_max((part.min.to_vec2() / span).to_pos2(), (part.max.to_vec2() / span).to_pos2());
        painter.add(egui::epaint::RectShape::filled(r, radius, color).with_texture(texture.id(), uv));
    };
    if detail > 0.0 {
        let fade = far.as_ref().map_or(0.0, |f| f.1);
        draw(&near.tint, Vec2::splat(near.span), color32(base));
        if let Some((far, _)) = &far {
            let [cr, cg, cb] = base.map(|v| byte(v as f32 / 255.0 * fade));
            let tint = Color32::from_rgba_premultiplied(cr, cg, cb, byte(fade));
            draw(&far.tint, Vec2::splat(far.span), tint);
            draw(&far.glow, Vec2::splat(far.span), Color32::from_gray(byte(glow * fade)));
        }
        if fade < 1.0 && glow > 0.0 {
            draw(&near.glow, Vec2::splat(near.span), Color32::from_gray(byte(glow * (1.0 - fade))));
        }
    }
    if detail < 1.0 {
        // Too far off to make out the weave: its average, faded in.
        let far = base.map(|v| v as f32 / 255.0 * tone.mean.0 + glow * tone.mean.1);
        let [red, green, blue] = far.map(byte);
        let color = Color32::from_rgba_unmultiplied(red, green, blue, byte(1.0 - detail));
        painter.rect_filled(r, radius, color);
    }
    let folds = Shared::of(painter.ctx()).lock().folds.clone();
    if let Some(folds) = folds {
        let k = byte(folds_on(cloth));
        // (Premultiplied: only the texture's alpha counts.)
        draw(&folds.dark, Vec2::splat(FOLDS), Color32::from_rgba_premultiplied(k, k, k, k));
        let sheen = sheen_on(cloth);
        if sheen > 0.0 {
            draw(&folds.sheen, Vec2::splat(FOLDS), Color32::from_gray(byte(sheen)));
        }
    }
}

/// What a fabric is called.
fn name(look: Option<Cloth>) -> &'static str {
    look.map_or(tr("No Fabric"), |c| trc("cloth", c.title()))
}

/// The fabrics to choose from: none first.
fn looks() -> impl Iterator<Item = Option<Cloth>> {
    std::iter::once(None).chain(Cloth::ALL.map(Some))
}

/// A piece of the fabric in `r`, outlined as a thread's swatch is.
fn swatch(ui: &egui::Ui, r: Rect, on: Ground, selected: bool, hovered: bool) {
    let p = crate::theme::pal_ui(ui);
    let painter = ui.painter();
    let part = Rect::from_min_size(egui::Pos2::ZERO, r.size() / SWATCH_SCALE);
    let ppm = SWATCH_SCALE * ui.ctx().pixels_per_point();
    match on.look.and_then(|c| Some((c, piece(ui.ctx(), c, Size::Swatch)?))) {
        Some((c, piece)) => paint(painter, r, 3.0, part, ppm, (c, on.color), &piece, None),
        None if on.look.is_none() => crate::threads::paint_none(painter, r, 3.0, &p),
        None => _ = painter.rect_filled(r, 3.0, color32(on.color)),
    }
    // (No fabric's has its own outline.)
    let border = if !selected && on.look.is_none() {
        Stroke::NONE
    } else if selected {
        Stroke::new(2.0, p.accent)
    } else {
        Stroke::new(1.0, Color32::from_black_alpha(45))
    };
    painter.rect_stroke(r, 3.0, border, egui::StrokeKind::Inside);
    if hovered {
        painter.rect_stroke(r.expand(1.0), 4.0, Stroke::new(1.5, p.text), egui::StrokeKind::Outside);
    }
}

/// A swatch of the preview's fabric, beside its color: click it for the
/// library of them, as pictures or (`list`) by name. Whether that was
/// switched.
pub fn picker(ui: &mut egui::Ui, s: &mut zigzag::document::Settings, list: &mut bool) -> bool {
    let was = *list;
    let on = Ground::of(s);
    // (As big as the color beside it.)
    let (r, button) = ui.allocate_exact_size(ui.spacing().interact_size, Sense::click());
    button.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {}", tr("Preview fabric"), name(on.look)))
    });
    if ui.is_rect_visible(r) {
        swatch(ui, r, on, false, button.hovered());
    }
    let popup = egui::Popup::from_toggle_button_response(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    popup.show(|ui| {
        use crate::theme::space;
        ui.set_width(crate::threads::PICKER_W);
        ui.spacing_mut().item_spacing.y = space::S;
        ui.horizontal(|ui| {
            let title = egui::RichText::new(tr("Preview fabric")).size(13.0).strong();
            ui.label(title.color(crate::theme::pal_ui(ui).text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if crate::library::view_button(ui, false, !*list).clicked() {
                    *list = false;
                }
                if crate::library::view_button(ui, true, *list).clicked() {
                    *list = true;
                }
            });
        });
        egui::ScrollArea::vertical()
            .id_salt(("preview-fabrics", *list))
            .max_height(LIBRARY_H)
            .auto_shrink([false, true])
            .show(ui, |ui| if *list { by_name(ui, s) } else { as_pictures(ui, s) });
    });
    button.on_hover_text(tr("The fabric to preview on, in that color (saved with the design; doesn't change the stitches)"));
    *list != was
}

/// The library as swatches, in even columns that fill the width.
fn as_pictures(ui: &mut egui::Ui, s: &mut zigzag::document::Settings) {
    const COLS: usize = 4;
    let gap = crate::theme::space::S;
    let side = ((ui.available_width() - (COLS - 1) as f32 * gap) / COLS as f32).floor();
    ui.spacing_mut().item_spacing = Vec2::splat(gap);
    for row in looks().collect::<Vec<_>>().chunks(COLS) {
        ui.horizontal(|ui| {
            for &look in row {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
                let selected = s.cloth_look == look;
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name(look)));
                if ui.is_rect_visible(r) {
                    swatch(ui, r, Ground { color: s.cloth, look }, selected, resp.hovered());
                }
                if resp.on_hover_text(name(look)).clicked() {
                    s.cloth_look = look;
                }
            }
        });
    }
}

/// The library by name: a row each, with a small swatch.
fn by_name(ui: &mut egui::Ui, s: &mut zigzag::document::Settings) {
    let p = crate::theme::pal_ui(ui);
    ui.spacing_mut().item_spacing.y = 0.0;
    for look in looks() {
        let size = Vec2::new(ui.available_width(), 30.0);
        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
        let selected = s.cloth_look == look;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name(look)));
        if resp.clicked() {
            s.cloth_look = look;
        }
        if !ui.is_rect_visible(r) {
            continue;
        }
        if selected || resp.hovered() {
            ui.painter().rect_filled(r, 5.0, if selected { p.pressed } else { p.hover });
        }
        let tile = Rect::from_min_size(r.min + Vec2::new(4.0, 4.0), Vec2::new(36.0, 22.0));
        swatch(ui, tile, Ground { color: s.cloth, look }, selected, false);
        ui.painter().text(
            egui::pos2(tile.right() + crate::theme::space::S, r.center().y),
            egui::Align2::LEFT_CENTER,
            name(look),
            egui::FontId::proportional(13.0),
            p.text,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Studio;
    use egui_kittest::Harness;

    /// The hoop's textured rectangles (the fabric's) in the last frame:
    /// each one's texture and how much of it shows.
    fn textured(h: &Harness<'_, Studio>) -> Vec<(egui::TextureId, Rect)> {
        h.output()
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.width() > 200.0 => {
                    r.brush.as_ref().map(|b| (b.fill_texture_id, b.uv))
                }
                _ => None,
            })
            .collect()
    }

    /// Frames until the piece for the view as it is now is on show.
    fn settle(h: &mut Harness<'_, Studio>) {
        for _ in 0..3000 {
            h.run_steps(1);
            let shared = Shared::of(&h.ctx);
            let making = shared.lock().pieces.values().any(|e| e.piece.is_none());
            if !making && !textured(h).is_empty() {
                h.run_steps(2);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the fabric never showed");
    }

    /// The fabric is made off the frame and then kept: the same textures
    /// for another color, and nothing planned differently.
    #[test]
    fn the_fabric_is_made_once_and_tinted_for_any_color() {
        let path = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
        let mut h = Harness::builder().with_size(Vec2::new(1400.0, 900.0)).build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(Some(path), None),
        );
        h.run_steps(3);
        assert!(textured(&h).is_empty(), "plain color until one is picked");
        let files = |s: &Studio| zigzag::formats::dst::write_dst(&s.design);
        let before = files(h.state());

        h.state_mut().doc.settings.cloth = [20, 60, 220];
        h.state_mut().doc.settings.cloth_look = Some(Cloth::Jersey);
        settle(&mut h);
        let made = textured(&h);
        h.run_steps(3);
        assert!(files(h.state()) == before, "the preview changed the stitches");

        h.state_mut().doc.settings.cloth = [250, 210, 0];
        h.run_steps(1);
        assert_eq!(textured(&h)[0], made[0], "another color is only another tint");

        // Its size is the hoop's, in mm, however close the view is; and a
        // wider view has a wider piece, so it isn't seen to repeat.
        let hoop = h.state().doc.settings.hoop.0 as f32;
        let span = |h: &Harness<'_, Studio>| hoop / textured(h)[0].1.width();
        let whole = |span: f32| (0..=LAST).any(|k| (TILE * (PIECE_TILES << k) as f32 - span).abs() < 0.5);
        h.state_mut().view.scale = 40.0;
        settle(&mut h);
        let close = span(&h);
        h.state_mut().view.scale = 5.0;
        settle(&mut h);
        let wide = span(&h);
        assert!(whole(close) && whole(wide) && wide > 4.0 * close, "{close} {wide}");

        h.state_mut().doc.settings.cloth_look = None;
        h.run_steps(2);
        assert!(textured(&h).is_empty());
    }

    /// Going quickly through every fabric and zoom, as a pointer and a
    /// wheel would: nothing waits for good, views gone by aren't made, and
    /// only so many pieces are kept.
    #[test]
    fn many_fabrics_and_zooms_in_a_hurry() {
        let ctx = egui::Context::default();
        let frame = |looks: &[Cloth], scale: f32| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let r = Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(400.0));
                let view = View { scale, ..View::default() };
                for &c in looks {
                    let on = Ground { color: [20, 60, 220], look: Some(c) };
                    fill(ui.painter(), r, 4.0, r, &view, on);
                    swatch(ui, r, on, false, false);
                }
            });
            out.textures_delta.clear();
        };
        for k in 0..3 * Cloth::ALL.len() {
            frame(&[Cloth::ALL[k % Cloth::ALL.len()]], [2.0, 9.0, 30.0, 100.0][k % 4]);
        }
        let shared = Shared::of(&ctx);
        let last = Cloth::Satin;
        for _ in 0..6000 {
            frame(&[last], 9.0);
            if !shared.lock().pieces.values().any(|e| e.piece.is_none()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let store = shared.lock();
        assert!(store.pieces.values().all(|e| e.piece.is_some()), "still waiting");
        assert!(store.pieces.keys().any(|k| k.0 == last && k.1 != Size::Swatch));
        let levels = store.pieces.keys().filter(|k| k.1 != Size::Swatch).count();
        assert!(levels <= KEEP, "{levels} kept");
    }

    /// The swatch beside the color opens the library; its fabrics are
    /// there as pictures, and by name once that's switched to.
    #[test]
    fn the_library_picks_a_fabric_by_picture_or_by_name() {
        use egui_kittest::kittest::Queryable;
        let state = (zigzag::document::Settings::default(), false);
        let mut h = Harness::builder().with_size(Vec2::new(400.0, 500.0)).build_ui_state(
            |ui, (s, list): &mut (zigzag::document::Settings, bool)| {
                picker(ui, s, list);
            },
            state,
        );
        h.run_steps(2);
        assert!(h.query_by_label("Denim").is_none());
        h.get_by_label("Preview fabric: No Fabric").click();
        h.run_steps(3);
        h.get_by_label("Denim").click();
        h.run_steps(3);
        assert_eq!(h.state().0.cloth_look, Some(Cloth::Denim));
        // Still open, to try another: by name now.
        h.get_by_label("As List").click();
        h.run_steps(3);
        assert!(h.state().1);
        for c in Cloth::ALL {
            h.get_by_label(c.title());
        }
        h.get_by_label("Sweater").click();
        h.run_steps(3);
        assert_eq!(h.state().0.cloth_look, Some(Cloth::Sweater));
        h.get_by_label("No Fabric").click();
        h.run_steps(3);
        assert_eq!(h.state().0.cloth_look, None);
        assert_eq!(h.state().0.fabric, zigzag::document::Settings::default().fabric);
    }
}
