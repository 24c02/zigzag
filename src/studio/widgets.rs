//! Small custom widgets and formatting helpers.

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use zigzag::params::{Kind, Params};
use zigzag::svg::{Geometry, Shape};
use zigzag::{i18n::tr, tr};

/// A stitch type's name, in English: it's also what agents are told (MCP
/// results), so it's translated where it's shown (`kind_label`).
pub fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Fill => "Fill",
        Kind::Satin => "Satin",
        Kind::Run => "Run",
        Kind::Skip => "Off",
        Kind::Contour => "Contour",
        Kind::Blanket => "Blanket",
        Kind::Applique => "Appliqué",
        Kind::Manual => "Manual",
        Kind::Meander => "Meander",
        Kind::Ripple => "Ripple",
        Kind::Cross => "Cross-stitch",
        Kind::Tartan => "Tartan",
        Kind::Motif => "Motif",
    }
}

/// A stitch type's name as it's shown, in the language in use.
pub fn kind_label(k: Kind) -> &'static str {
    tr(kind_name(k))
}

pub fn kind_help(k: Kind, on_filled_shape: bool) -> &'static str {
    match (k, on_filled_shape) {
        (Kind::Fill, _) => {
            tr("Tatami fill: rows of stitches that cover an area. Best for shapes wider than ~7 mm. (F)")
        }
        (Kind::Satin, true) => {
            tr("Satin column across the shape (narrow shapes, letters, rings), or a satin border along its outline. (S)")
        }
        (Kind::Satin, false) => {
            tr("Satin column: smooth, shiny zigzag 1–7 mm wide. Great for lettering and borders. (S)")
        }
        (Kind::Run, true) => tr("Running stitch along the outline: a thin line. (R)"),
        (Kind::Run, false) => tr("Running stitch: a thin line for details and fine outlines. (R)"),
        (Kind::Skip, _) => tr("Don't stitch this object. (X)"),
        (Kind::Contour, _) => {
            tr("Contour fill: rows that follow the outline inward, like ripples, or a spiral out from the center. Good for organic shapes. (C)")
        }
        (Kind::Blanket, true) => {
            tr("Blanket (E-stitch) edge: a line with prongs into the shape. Classic appliqué and patch edge. (B)")
        }
        (Kind::Blanket, false) => tr("Blanket (E-stitch): a line with prongs to one side. (B)"),
        (Kind::Applique, _) => {
            tr("Appliqué: sews a placement line, stops for you to lay fabric, tacks it down, stops for you to trim, then covers the edge with satin.")
        }
        (Kind::Manual, _) => {
            tr("Manual: every point of the path is a needle point, exactly as drawn. Used for imported machine files and hand digitizing. (M)")
        }
        (Kind::Meander, _) => {
            tr("Meander: one wandering line through the shape, quilting style. Light and soft; good on thin fabric and for large areas.")
        }
        (Kind::Ripple, _) => {
            tr("Ripple: open running-stitch rows following the outline, like ripples on water, or one spiral from the center.")
        }
        (Kind::Cross, _) => tr("Cross-stitch: a grid of X's, like hand cross-stitch. Flat and blocky."),
        (Kind::Tartan, _) => {
            tr("Tartan: woven stripes in several threads. Set the stripes below; each thread sews as its own color.")
        }
        (Kind::Motif, _) => {
            tr("Motif fill: your own small drawing repeated over the shape in rows of running stitch. Draw a line, select it with the shape, and choose Use as Motif.")
        }
    }
}

/// Every stitch type, in the order the Stitch panel shows them.
pub const ALL_KINDS: [Kind; 13] = [
    Kind::Fill,
    Kind::Satin,
    Kind::Run,
    Kind::Contour,
    Kind::Blanket,
    Kind::Applique,
    Kind::Meander,
    Kind::Ripple,
    Kind::Cross,
    Kind::Tartan,
    Kind::Motif,
    Kind::Manual,
    Kind::Skip,
];

/// Why a stitch type an object can't take is dimmed in the Stitch panel
/// (only a line can't take one: the types that cover an area).
pub fn kind_unavailable(k: Kind) -> String {
    format!(
        "{}\n{}",
        kind_blurb(k),
        tr!(
            "{name} covers an area, so it needs a filled shape. This object is a line.",
            name = kind_label(k)
        )
    )
}

pub fn allowed_kinds(s: &Shape) -> Vec<Kind> {
    match s.geometry {
        Geometry::Fill { .. } => ALL_KINDS.to_vec(),
        Geometry::Stroke { .. } => vec![
            Kind::Satin,
            Kind::Run,
            Kind::Blanket,
            Kind::Manual,
            Kind::Skip,
        ],
    }
}

pub fn normalize_angle(deg: f64) -> f64 {
    // Rows have no direction: 30° and 210° are the same fill.
    // (Not by stepping there: an agent's 1e300 would never arrive.)
    let d = deg.rem_euclid(180.0);
    if d > 90.0 { d - 180.0 } else { d }
}

pub fn fmt_int(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// (`mixed`: see [`crate::theme::check_of`].) Whether it was clicked.
pub fn underlay_box(ui: &mut egui::Ui, p: &mut Params, label: &str, mixed: bool) -> bool {
    let mut on = p.underlay_on();
    let clicked = crate::theme::check_of(ui, &mut on, label, mixed).changed();
    if clicked {
        p.underlay = Some(on);
    }
    clicked
}

/// Stitch-type tile: a painted preview of the stitch over its name.
/// A stitch type as a compact icon button (the Stitch panel's row): the
/// same look whether or not anything is selected. Its tooltip names it.
/// Dragged along the row, it moves (see [`stitch_type_row`]), whether or
/// not it can be picked.
pub fn kind_button(ui: &mut egui::Ui, k: Kind, selected: bool, enabled: bool) -> egui::Response {
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::drag()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), sense);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, kind_label(k))
    });
    let p = crate::theme::pal_ui(ui);
    let painter = ui.painter();
    if selected {
        painter.rect_filled(
            rect,
            6.0,
            p.accent.gamma_multiply(if p.dark { 0.28 } else { 0.14 }),
        );
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(1.2, p.accent),
            egui::StrokeKind::Inside,
        );
    } else if resp.hovered() && (enabled || resp.dragged()) {
        // (Not as if it could be clicked, when it can't.)
        painter.rect_filled(rect, 6.0, p.hover);
    }
    let fg = if selected {
        p.accent
    } else if resp.hovered() && enabled {
        p.text
    } else {
        p.secondary
    };
    draw_kind_icon(painter, rect.shrink(6.0), k, fg);
    resp
}

/// A stitch type as one choice of a few in a panel's row: its icon, as a
/// panel's other icon buttons look. Its tooltip names it.
pub fn kind_choice(ui: &mut egui::Ui, k: Kind, selected: bool) -> egui::Response {
    let size = crate::theme::PANEL_ICON;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, kind_label(k))
    });
    let p = crate::theme::pal_ui(ui);
    let bg = if selected || resp.is_pointer_button_down_on() {
        Some(p.pressed)
    } else if resp.hovered() || resp.has_focus() {
        Some(p.hover)
    } else {
        None
    };
    if let Some(bg) = bg {
        ui.painter().rect_filled(rect, 6.0, bg);
    }
    let ink = if selected { p.accent } else { p.secondary };
    draw_kind_icon(ui.painter(), rect.shrink(size * 0.22), k, ink);
    resp.on_hover_text(kind_label(k))
}

/// The larger stitch-type tile for a selected object: the same icon, with
/// its name under it. `w` × `h` points. Dimmed, and not to be clicked,
/// when the object can't take that type (`enabled` false).
pub fn kind_tile(
    ui: &mut egui::Ui,
    k: Kind,
    selected: bool,
    enabled: bool,
    w: f32,
    h: f32,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), sense);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, kind_label(k))
    });
    let p = crate::theme::pal_ui(ui);
    let painter = ui.painter();
    if !enabled {
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(1.0, p.separator.gamma_multiply(0.6)),
            egui::StrokeKind::Inside,
        );
        let icon = Rect::from_center_size(
            Pos2::new(rect.center().x, rect.top() + crate::theme::space::S + 9.0),
            Vec2::splat(18.0),
        );
        draw_kind_icon(painter, icon, k, p.tertiary);
        tile_name(painter, rect, kind_label(k), p.tertiary);
        return resp;
    }
    let (bg, border) = if selected {
        (
            p.accent.gamma_multiply(if p.dark { 0.28 } else { 0.14 }),
            Stroke::new(1.2, p.accent),
        )
    } else if resp.hovered() {
        (p.hover, Stroke::new(1.0, p.control_border))
    } else {
        (Color32::TRANSPARENT, Stroke::new(1.0, p.separator))
    };
    painter.rect_filled(rect, 6.0, bg);
    painter.rect_stroke(rect, 6.0, border, egui::StrokeKind::Inside);
    let fg = if selected {
        p.accent
    } else if resp.hovered() {
        p.text
    } else {
        p.secondary
    };
    // Icon in the upper part, name along the bottom.
    let icon = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.top() + crate::theme::space::S + 9.0),
        Vec2::splat(18.0),
    );
    draw_kind_icon(painter, icon, k, fg);
    tile_name(
        painter,
        rect,
        kind_label(k),
        if selected { p.accent } else { p.text },
    );
    resp
}

/// The tile after the stitch types' when those selected are sewn in
/// several: a question mark, lit as the one in use is. Not to be clicked:
/// the others are, to sew them all one way.
pub fn several_kinds_tile(ui: &mut egui::Ui, w: f32, h: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let name = tr("Multiple");
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, true, name));
    let p = crate::theme::pal_ui(ui);
    let painter = ui.painter();
    let fill = p.accent.gamma_multiply(if p.dark { 0.28 } else { 0.14 });
    painter.rect_filled(rect, 6.0, fill);
    painter.rect_stroke(rect, 6.0, Stroke::new(1.2, p.accent), egui::StrokeKind::Inside);
    painter.text(
        Pos2::new(rect.center().x, rect.top() + crate::theme::space::S + 9.0),
        egui::Align2::CENTER_CENTER,
        "?",
        egui::FontId::proportional(18.0),
        p.accent,
    );
    tile_name(painter, rect, name, p.accent);
    resp
}

/// A tile's name along its bottom, on one line: at 11 points, or smaller
/// (down to 9) when that's too wide for the tile, as in a narrow panel;
/// shortened with "…" when it's wider still (a long translation). The
/// tile's tooltip says what it is in full.
fn tile_name(painter: &egui::Painter, rect: Rect, name: &str, c: Color32) {
    let wide = painter
        .layout_no_wrap(name.to_string(), egui::FontId::proportional(11.0), c)
        .size()
        .x;
    let room = rect.width() - 6.0;
    let size = if wide <= room { 11.0 } else { (11.0 * room / wide).max(9.0) };
    let mut job =
        egui::text::LayoutJob::simple_singleline(name.to_string(), egui::FontId::proportional(size), c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 4.0);
    let galley = painter.layout_job(job);
    let at = Pos2::new(
        rect.center().x - galley.size().x / 2.0,
        rect.bottom() - crate::theme::space::S - galley.size().y,
    );
    painter.galley(at, galley, c);
}

/// The line a stitch type's icon is drawn with.
/// (Whole pixels wide, like the other icons' lines.)
fn kind_stroke(p: &egui::Painter, c: Color32) -> Stroke {
    let ppp = p.pixels_per_point();
    Stroke::new((1.3 * ppp).round().max(1.0) / ppp, c)
}

/// A reference image's icon, where a layer has its stitch type's (and
/// drawn with the same line, as wide): a picture between the corner marks
/// artwork's lined up by. It's there to trace, not sewn.
pub fn draw_reference_icon(p: &egui::Painter, center: Pos2, c: Color32) {
    const SIZE: Vec2 = Vec2::new(13.0, 11.0);
    let s = kind_stroke(p, c);
    let ppp = p.pixels_per_point();
    // (From a whole pixel, for its lines to be sharp.)
    let o = ((center - SIZE / 2.0).to_vec2() * ppp).round() / ppp;
    let r = Rect::from_min_size(o.to_pos2(), SIZE).shrink(s.width / 2.0);
    const ARM: Vec2 = Vec2::new(2.5, 2.0);
    const ROUND: f32 = 1.25;
    for (corner, x, y) in [
        (r.left_top(), 1.0, 1.0),
        (r.right_top(), -1.0, 1.0),
        (r.right_bottom(), -1.0, -1.0),
        (r.left_bottom(), 1.0, -1.0),
    ] {
        let at = |dx: f32, dy: f32| corner + Vec2::new(dx * x, dy * y);
        let mut pts = vec![at(0.0, ARM.y)];
        pts.extend((0..=4).map(|k| {
            let (sin, cos) = (k as f32 / 4.0 * std::f32::consts::FRAC_PI_2).sin_cos();
            at(ROUND * (1.0 - cos), ROUND * (1.0 - sin))
        }));
        pts.push(at(ARM.x, 0.0));
        p.add(egui::Shape::line(pts, s));
    }
    let hills = [(3.0, 7.7), (5.2, 4.4), (6.9, 6.6), (8.0, 5.3), (10.0, 7.7)];
    let hills = hills.map(|(x, y)| o.to_pos2() + Vec2::new(x, y));
    p.add(egui::Shape::line(hills.to_vec(), s));
}

pub fn draw_kind_icon(p: &egui::Painter, r: Rect, k: Kind, c: Color32) {
    let s = kind_stroke(p, c);
    let at = |x: f32, y: f32| Pos2::new(r.left() + x * r.width(), r.top() + y * r.height());
    match k {
        Kind::Fill => {
            // Staggered tatami rows.
            for row in 0..5 {
                let y = 0.1 + row as f32 * 0.2;
                let off = (row % 3) as f32 * 0.12;
                let mut x = 0.0;
                let mut pts = vec![at(0.0, y)];
                while x < 1.0 {
                    x = (x + 0.36 + if pts.len() == 1 { off - 0.12 } else { 0.0 }).min(1.0);
                    pts.push(at(x, y));
                }
                for w in pts.windows(2) {
                    p.line_segment([w[0] + Vec2::new(1.0, 0.0), w[1] - Vec2::new(1.0, 0.0)], s);
                }
            }
        }
        Kind::Satin => {
            let n = 9;
            let pts: Vec<Pos2> = (0..n)
                .map(|i| {
                    at(
                        i as f32 / (n - 1) as f32,
                        if i % 2 == 0 { 0.15 } else { 0.85 },
                    )
                })
                .collect();
            p.add(egui::Shape::line(pts, s));
        }
        Kind::Run => {
            let pts: Vec<Pos2> = (0..=4)
                .map(|i| at(i as f32 / 4.0, 0.5 + 0.25 * ((i as f32) * 1.3).sin()))
                .collect();
            for w in pts.windows(2) {
                p.line_segment([w[0].lerp(w[1], 0.12), w[1].lerp(w[0], 0.12)], s);
            }
            for q in pts {
                p.circle_filled(q, 1.5, c);
            }
        }
        Kind::Skip => {
            let cen = r.center();
            let rad = r.height().min(r.width()) * 0.4;
            p.circle_stroke(cen, rad, s);
            let d = Vec2::splat(rad * std::f32::consts::FRAC_1_SQRT_2);
            p.line_segment([cen - d, cen + d], s);
        }
        Kind::Contour => {
            for k in 0..3 {
                let inset = k as f32 * r.height().min(r.width()) * 0.16;
                p.rect_stroke(
                    r.shrink(inset + 1.0),
                    8.0 - k as f32 * 2.5,
                    s,
                    egui::StrokeKind::Inside,
                );
            }
        }
        Kind::Blanket => {
            p.line_segment([at(0.0, 0.8), at(1.0, 0.8)], s);
            for i in 0..5 {
                let x = 0.1 + i as f32 * 0.2;
                p.line_segment([at(x, 0.8), at(x, 0.2)], s);
            }
        }
        Kind::Applique => {
            let inner = r.shrink(5.0);
            let dash = Stroke::new(1.0, c.gamma_multiply(0.7));
            p.add(egui::Shape::dashed_line(
                &[
                    inner.left_top(),
                    inner.right_top(),
                    inner.right_bottom(),
                    inner.left_bottom(),
                    inner.left_top(),
                ],
                dash,
                3.0,
                2.0,
            ));
            p.rect_stroke(
                r.shrink(1.0),
                3.0,
                Stroke::new(3.0, c),
                egui::StrokeKind::Inside,
            );
        }
        Kind::Meander => {
            // A wandering line.
            let pts = [
                at(0.05, 0.85),
                at(0.1, 0.3),
                at(0.3, 0.25),
                at(0.35, 0.7),
                at(0.5, 0.75),
                at(0.55, 0.2),
                at(0.75, 0.15),
                at(0.8, 0.6),
                at(0.95, 0.65),
            ];
            let mut smooth = vec![pts[0]];
            for w in pts.windows(2) {
                smooth.push(w[0].lerp(w[1], 0.3));
                smooth.push(w[0].lerp(w[1], 0.7));
            }
            smooth.push(pts[pts.len() - 1]);
            p.add(egui::Shape::line(smooth, s));
        }
        Kind::Ripple => {
            // Three nested rounded shapes, far apart.
            for k in 0..3 {
                let inset = k as f32 * r.height().min(r.width()) * 0.22;
                p.rect_stroke(
                    r.shrink(inset + 1.0),
                    10.0 - k as f32 * 3.0,
                    Stroke::new(1.0, c),
                    egui::StrokeKind::Inside,
                );
            }
        }
        Kind::Cross => {
            for (x, y) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let d = 0.17;
                p.line_segment([at(x - d, y - d), at(x + d, y + d)], s);
                p.line_segment([at(x - d, y + d), at(x + d, y - d)], s);
            }
        }
        Kind::Tartan => {
            let thin = Stroke::new(1.0, c.gamma_multiply(0.6));
            for v in [0.25, 0.7] {
                p.line_segment(
                    [at(v, 0.05), at(v, 0.95)],
                    Stroke::new(3.0, c.gamma_multiply(0.5)),
                );
                p.line_segment(
                    [at(0.05, v), at(0.95, v)],
                    Stroke::new(3.0, c.gamma_multiply(0.5)),
                );
            }
            for v in [0.45, 0.9] {
                p.line_segment([at(v, 0.05), at(v, 0.95)], thin);
                p.line_segment([at(0.05, v), at(0.95, v)], thin);
            }
        }
        Kind::Motif => {
            // A little zigzag motif, repeated in rows.
            for (row, y) in [0.3f32, 0.75].into_iter().enumerate() {
                let shift = row as f32 * 0.17;
                let mut pts = Vec::new();
                for i in 0..4 {
                    let x = shift + i as f32 * 0.33 - 0.17;
                    pts.push(at(x.clamp(0.0, 1.0), y + 0.12));
                    pts.push(at((x + 0.17).clamp(0.0, 1.0), y - 0.12));
                }
                p.add(egui::Shape::line(pts, s));
            }
        }
        Kind::Manual => {
            let pts = [
                at(0.05, 0.75),
                at(0.3, 0.2),
                at(0.55, 0.65),
                at(0.8, 0.15),
                at(0.95, 0.5),
            ];
            p.add(egui::Shape::line(
                pts.to_vec(),
                Stroke::new(1.0, c.gamma_multiply(0.8)),
            ));
            for q in pts {
                p.circle_filled(q, 2.2, c);
            }
        }
    }
}

/// What each stitch type is for, in a sentence.
pub fn kind_blurb(k: Kind) -> &'static str {
    match k {
        Kind::Fill => tr("Rows of stitches covering an area wider than ~7 mm."),
        Kind::Satin => tr("Glossy columns 1–7 mm wide: borders, letters, rings."),
        Kind::Run => tr("A line of stitches for details; triple run is bolder."),
        Kind::Contour => tr("Rows following the outline inward."),
        Kind::Blanket => tr("A line with prongs, for appliqué and patch edges."),
        Kind::Applique => tr("Fabric instead of stitches, with stops to place and trim it."),
        Kind::Manual => tr("Every point is a needle point, exactly as drawn."),
        Kind::Meander => tr("One wandering line, quilting style: light and soft."),
        Kind::Ripple => tr("Open rows following the outline, or one spiral."),
        Kind::Cross => tr("A grid of X's, like hand cross-stitch."),
        Kind::Tartan => tr("Woven stripes in several threads."),
        Kind::Motif => tr("Your own motif repeated in rows of running stitch."),
        Kind::Skip => tr("Not stitched."),
    }
}

/// The stitch types at a glance, with nothing selected: icons with
/// tooltips, faint, since there's nothing to choose one for (as
/// Illustrator's Align and Pathfinder are then). With `collapse` (the
/// Stitch panel's Auto-Adjust), in one row.
pub fn stitch_type_guide(ui: &mut egui::Ui, collapse: bool, order: &mut Vec<Kind>) -> bool {
    let kinds = [
        Kind::Fill,
        Kind::Satin,
        Kind::Run,
        Kind::Contour,
        Kind::Blanket,
        Kind::Applique,
        Kind::Meander,
        Kind::Ripple,
        Kind::Cross,
        Kind::Tartan,
        Kind::Motif,
    ];
    stitch_type_row(ui, &kinds, order, collapse, |ui, k| {
        // (In no scope, which wouldn't go on to the next line.)
        let was = ui.opacity();
        ui.multiply_opacity(0.4);
        let r = kind_button(ui, k, false, false);
        ui.set_opacity(was);
        r.on_hover_ui(|ui| {
            ui.label(egui::RichText::new(kind_label(k)).strong());
            ui.label(kind_blurb(k));
        })
    })
}

/// `kinds` in the order kept (`order`, every stitch type; those it
/// doesn't name at the end, as `kinds` has them).
pub fn in_order(kinds: &[Kind], order: &[Kind]) -> Vec<Kind> {
    let mut v: Vec<Kind> = order.iter().copied().filter(|k| kinds.contains(k)).collect();
    for &k in kinds {
        if !v.contains(&k) {
            v.push(k);
        }
    }
    v
}

/// Stitch types as icons in a row, in the order kept (`order`), each drawn
/// by `button`. With `collapse` (Auto-Adjust), as many as fit, then a
/// "…" tile that shows the rest (the less used, at the end) and folds
/// them away again. While every stitch
/// type is showing ("…" opened, or Auto-Adjust off), one dragged along the
/// row moves, a line showing where it'll go: `order` changes (every
/// stitch type, for the whole app: see `DockState::stitch_order`). As
/// Illustrator's Edit Toolbar (and VectorCraft's, `edit_toolbar.rs`):
/// tools rearrange only while the drawer of them all is open, so a click
/// meant for one never moves it. Whether one was moved.
pub fn stitch_type_row(
    ui: &mut egui::Ui,
    kinds: &[Kind],
    order: &mut Vec<Kind>,
    collapse: bool,
    mut button: impl FnMut(&mut egui::Ui, Kind) -> egui::Response,
) -> bool {
    let kinds = in_order(kinds, order);
    let gap = crate::theme::space::XS;
    let step = 30.0 + gap;
    let fit = if collapse {
        ((ui.available_width() + gap) / step).floor().max(2.0) as usize
    } else {
        kinds.len()
    };
    let more_id = egui::Id::unique("stitch-types-more");
    let all = ui.data(|d| d.get_temp::<bool>(more_id)).unwrap_or(false);
    let shown = if all || fit >= kinds.len() {
        kinds.len()
    } else {
        fit - 1
    };
    let can_move = shown == kinds.len();
    let mut toggle = false;
    let mut rects: Vec<(Kind, egui::Rect)> = Vec::new();
    let mut dragging: Option<Kind> = None;
    let mut dropped: Option<Kind> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(gap);
        for &k in &kinds[..shown] {
            let r = button(ui, k);
            if r.dragged() {
                dragging = Some(k);
            }
            if r.drag_stopped() {
                dropped = Some(k);
            }
            rects.push((k, r.rect));
        }
        if fit < kinds.len() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
            let label = if all {
                tr("Fewer Stitch Types")
            } else {
                tr("More Stitch Types")
            };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            // A tile as big as the stitch types', a shade darker.
            let p = crate::theme::pal_ui(ui);
            let (fill, ink) = if resp.hovered() {
                (p.pressed, p.text)
            } else {
                (p.control, p.secondary)
            };
            ui.painter().rect_filled(rect, 6.0, fill);
            crate::icons::paint(
                ui.painter(),
                egui::Rect::from_center_size(rect.center(), Vec2::splat(16.0)),
                if all {
                    crate::icons::Icon::ChevronLeft
                } else {
                    crate::icons::Icon::More
                },
                ink,
            );
            toggle = resp.on_hover_text(label).clicked();
        }
    });
    // Moving one: where the pointer is, a line between the stitch types it
    // would go between; let go, it goes there.
    let target = |at: egui::Pos2| -> usize {
        rects
            .iter()
            .position(|(_, r)| {
                at.y < r.bottom() + gap && (at.y < r.top() - gap || at.x < r.center().x)
            })
            .unwrap_or(rects.len())
    };
    let mut moved = false;
    if let Some(at) = ui.ctx().pointer_interact_pos().filter(|_| can_move) {
        if dragging.is_some() {
            let t = target(at);
            let x = match rects.get(t) {
                Some((_, r)) => (r.left() - gap / 2.0, *r),
                None => rects.last().map_or((0.0, egui::Rect::NOTHING), |(_, r)| (r.right() + gap / 2.0, *r)),
            };
            let p = crate::theme::pal_ui(ui);
            ui.painter().vline(x.0, x.1.y_range(), egui::Stroke::new(2.0, p.accent));
        }
        if let Some(k) = dropped {
            let t = target(at);
            let from = rects.iter().position(|(m, _)| *m == k).unwrap_or(0);
            let mut row: Vec<Kind> = rects.iter().map(|(m, _)| *m).collect();
            let to = if t > from { t - 1 } else { t };
            if to != from {
                row.remove(from);
                row.insert(to.min(row.len()), k);
                // (The new order of those shown, then the rest as they were:
                // every stitch type, those not in this row too.)
                let mut whole = row;
                for &m in kinds[shown..].iter().chain(order.iter()).chain(ALL_KINDS.iter()) {
                    if !whole.contains(&m) {
                        whole.push(m);
                    }
                }
                *order = whole;
                moved = true;
            }
        }
    }
    if toggle {
        ui.data_mut(|d| d.insert_temp(more_id, !all));
    }
    moved
}

/// A small color field: saturation/brightness square, hue strip and a hex
/// field. For the occasional custom color; threads come from palettes.
pub fn compact_color_picker(ui: &mut egui::Ui, c: &mut [u8; 3]) -> bool {
    use egui::ecolor::Hsva;
    use egui::epaint::Mesh;
    let hue_id = ui.make_persistent_id("compact-picker-hue");
    let mut hsva = Hsva::from(Color32::from_rgb(c[0], c[1], c[2]));
    // Grey and black have no hue: keep the last one so the field doesn't jump.
    if (hsva.s < 1e-3 || hsva.v < 1e-3)
        && let Some(h) = ui.data(|d| d.get_temp::<f32>(hue_id))
    {
        hsva.h = h;
    }
    let mut changed = false;
    let w = ui.available_width();
    let rgb = |h: f32, s: f32, v: f32| Color32::from(Hsva::new(h, s, v, 1.0));

    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 72.0), Sense::click_and_drag());
    let mut mesh = Mesh::default();
    const N: usize = 12;
    for yi in 0..=N {
        for xi in 0..=N {
            let (s, v) = (xi as f32 / N as f32, 1.0 - yi as f32 / N as f32);
            let pos = Pos2::new(r.left() + s * r.width(), r.top() + (1.0 - v) * r.height());
            mesh.colored_vertex(pos, rgb(hsva.h, s, v));
        }
    }
    for yi in 0..N {
        for xi in 0..N {
            let i = (yi * (N + 1) + xi) as u32;
            let j = i + (N + 1) as u32;
            mesh.add_triangle(i, i + 1, j);
            mesh.add_triangle(i + 1, j + 1, j);
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    if let Some(pos) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked())
    {
        hsva.s = ((pos.x - r.left()) / r.width()).clamp(0.0, 1.0);
        hsva.v = 1.0 - ((pos.y - r.top()) / r.height()).clamp(0.0, 1.0);
        changed = true;
    }
    let m = Pos2::new(
        r.left() + hsva.s * r.width(),
        r.top() + (1.0 - hsva.v) * r.height(),
    );
    ui.painter()
        .circle_stroke(m, 4.0, Stroke::new(1.5, Color32::WHITE));
    ui.painter()
        .circle_stroke(m, 5.0, Stroke::new(1.0, Color32::from_black_alpha(120)));
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Slider, true, tr("Saturation and brightness"))
    });

    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 12.0), Sense::click_and_drag());
    let mut mesh = Mesh::default();
    const H: usize = 36;
    for k in 0..=H {
        let h = k as f32 / H as f32;
        let x = r.left() + h * r.width();
        mesh.colored_vertex(Pos2::new(x, r.top()), rgb(h, 1.0, 1.0));
        mesh.colored_vertex(Pos2::new(x, r.bottom()), rgb(h, 1.0, 1.0));
    }
    for k in 0..H as u32 {
        let i = 2 * k;
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 3, i + 2);
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    if let Some(pos) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked())
    {
        hsva.h = ((pos.x - r.left()) / r.width()).clamp(0.0, 0.999);
        changed = true;
    }
    let x = r.left() + hsva.h * r.width();
    ui.painter().rect_stroke(
        Rect::from_center_size(Pos2::new(x, r.center().y), Vec2::new(5.0, 14.0)),
        2.0,
        Stroke::new(1.5, Color32::WHITE),
        egui::StrokeKind::Middle,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tr("Hue")));

    if changed {
        ui.data_mut(|d| d.insert_temp(hue_id, hsva.h));
        let out = Color32::from(hsva);
        *c = [out.r(), out.g(), out.b()];
    }

    // Hex, for typing an exact color.
    let text_id = ui.make_persistent_id("compact-picker-hex");
    let mut text = ui
        .data(|d| d.get_temp::<String>(text_id))
        .unwrap_or_else(|| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]));
    let r = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = crate::theme::space::S;
        ui.label(
            egui::RichText::new(tr("Hex"))
                .size(12.0)
                .color(crate::theme::pal_ui(ui).secondary),
        );
        ui.add(egui::TextEdit::singleline(&mut text).desired_width(80.0))
    });
    let r = r.inner;
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(text_id, text.clone()));
    } else {
        if r.lost_focus()
            && let Some(v) = crate::palettes::parse_hex(&text)
            && v != *c
        {
            *c = v;
            changed = true;
        }
        ui.data_mut(|d| d.remove::<String>(text_id));
    }
    changed
}
