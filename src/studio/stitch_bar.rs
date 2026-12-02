//! The stitch-out bar in the status bar: the sewing order as one stretch
//! per stop (a thread change, or a stop in the same thread such as an
//! appliqué's), each in its thread, sewn so far bright and the rest faded;
//! scrubbed by pressing or dragging along it, and stepped from stop to stop
//! At rest it's a thin line; pointed at, or while it plays, it opens up to show its stops.
//! (The buttons beside it, View › Previous Stop and Next Stop, or , and .)

use crate::app::Studio;
use crate::theme::pal_ui;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use zigzag::i18n::tr;

/// How near (in points) a press must be to where one stop ends for the
/// needle to land there exactly.
const SNAP: f32 = 4.0;

/// Room at either end of the bar for the needle's knob (its radius and
/// outline, with a point to spare) so it isn't cut off at the ends.
const INSET: f32 = 6.0;

/// How long the bar takes to open up as the stitch-out starts playing, and
/// to close when it stops (seconds).
const PLAY_EASE_S: f32 = 0.35;

/// How near (in points) the pointer must be to a break between stops for
/// its hover text to be the break's (what's done at the machine there).
const BREAK_HOVER: f32 = 3.0;

/// The gap (in points) between stops, with the bar opened up.
const STOP_GAP: f32 = 3.0;

/// The least of the bar a stop has (in points), half a gap either side of
/// it included: however few its stitches, it shows, the gaps all alike.
const STOP_LEAST: f32 = STOP_GAP + 3.0;

/// Where along `bar` each of `stops` (stitch numbers, from 0 to all of
/// them) is: as far as its stitches take it, but none less than `least`
/// from the next, the longer ones giving up the room. On whole pixels, so
/// that gaps of one width are drawn so.
fn stop_edges(stops: &[usize], bar: Rect, least: f32, ppp: f32) -> Vec<f32> {
    let counts: Vec<f32> = stops.windows(2).map(|w| (w[1] - w[0]) as f32).collect();
    // Those too short for their share have the least instead, which leaves
    // less to share out, and can make more of them too short.
    let mut short = vec![false; counts.len()];
    let per_stitch = loop {
        let given = short.iter().filter(|s| **s).count() as f32 * least;
        let rest: f32 = counts.iter().zip(&short).filter(|c| !c.1).map(|c| c.0).sum();
        let per = if rest > 0.0 { (bar.width() - given).max(0.0) / rest } else { 0.0 };
        let mut more = false;
        for (c, s) in counts.iter().zip(&mut short) {
            if !*s && c * per < least {
                *s = true;
                more = true;
            }
        }
        if !more {
            break per;
        }
    };
    let pixel = |x: f32| (x * ppp).round() / ppp;
    let mut x = bar.left();
    let mut edges = vec![x];
    for (c, s) in counts.iter().zip(&short) {
        x += if *s { least } else { c * per_stitch };
        // (Rounded, it can be a little past either end of the bar.)
        edges.push(pixel(x).max(bar.left()).min(bar.right()));
    }
    if let Some(last) = edges.last_mut().filter(|_| !counts.is_empty()) {
        *last = bar.right();
    }
    edges
}

/// Where stitch `i` is, between the `edges` of its stop.
fn x_at(stops: &[usize], edges: &[f32], i: usize) -> f32 {
    let k = stops.partition_point(|&s| s <= i).clamp(1, stops.len().max(2) - 1);
    let (Some((&a, &z)), Some((&l, &r))) =
        (stops.get(k - 1).zip(stops.get(k)), edges.get(k - 1).zip(edges.get(k)))
    else {
        return edges.first().copied().unwrap_or(0.0);
    };
    l + (r - l) * (i.min(z) - a) as f32 / (z - a).max(1) as f32
}

/// The stitch at `x`: [`x_at`] the other way.
fn stitch_at(stops: &[usize], edges: &[f32], x: f32) -> usize {
    let k = edges.partition_point(|&e| e <= x).clamp(1, edges.len().max(2) - 1);
    let (Some((&a, &z)), Some((&l, &r))) =
        (stops.get(k - 1).zip(stops.get(k)), edges.get(k - 1).zip(edges.get(k)))
    else {
        return 0;
    };
    let t = if r > l { ((x - l) / (r - l)).clamp(0.0, 1.0) } else { 0.0 };
    a + (t * (z - a) as f32).round() as usize
}

fn bar_id() -> egui::Id {
    egui::Id::unique("stitch-out bar")
}

/// Whether the bar has the keyboard's focus: the arrow keys are its own
/// then (a stitch back or on), not the selection's to be moved by.
pub(crate) fn has_keys(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.focused() == Some(bar_id()))
}

impl Studio {
    /// Cached `(stops, stop_blocks)` computed once per plan (`self.replans`).
    fn stops_and_blocks(&self) -> (std::rc::Rc<[usize]>, std::rc::Rc<[usize]>) {
        if let Some((plan, stops, blocks)) = self.stops_memo.borrow().as_ref()
            && *plan == self.replans
        {
            return (std::rc::Rc::clone(stops), std::rc::Rc::clone(blocks));
        }
        let mut at = vec![0];
        let mut blocks = Vec::new();
        let mut n = 0;
        for (k, b) in self.design.blocks.iter().enumerate() {
            let len: usize = b.runs.iter().map(|r| r.pts.len()).sum();
            if len > 0 {
                n += len;
                at.push(n);
                blocks.push(k);
            }
        }
        let stops: std::rc::Rc<[usize]> = at.into();
        let blocks: std::rc::Rc<[usize]> = blocks.into();
        *self.stops_memo.borrow_mut() = Some((
            self.replans,
            std::rc::Rc::clone(&stops),
            std::rc::Rc::clone(&blocks),
        ));
        (stops, blocks)
    }

    /// Where each stop begins in the sewing order, and the end: `[0, the
    /// first block's stitches, …, all of them]`. (Blocks with no stitches
    /// add nothing.)
    pub(crate) fn stops(&self) -> std::rc::Rc<[usize]> {
        self.stops_and_blocks().0
    }

    /// Move the needle to where the next stop begins (where the machine
    /// stops for it), or back to where this one or the last one began. Past
    /// the last stop it's the whole design.
    pub(crate) fn jump_stop(&mut self, forward: bool) {
        let stops = self.stops();
        let total = *stops.last().unwrap_or(&0);
        let pos = self.player.unwrap_or(total).min(total);
        let to = if forward {
            stops.iter().copied().find(|&s| s > pos).unwrap_or(total)
        } else {
            stops.iter().rev().copied().find(|&s| s < pos).unwrap_or(0)
        };
        self.playing = false;
        self.player = (to < total).then_some(to);
    }

    /// The bar, `width` wide.
    pub(crate) fn stitch_bar(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = pal_ui(ui);
        let (stops, blocks) = self.stops_and_blocks();
        let total = *stops.last().unwrap_or(&0);
        let enabled = total > 0;
        // (Under a name of its own: what else the arrow keys do, moving
        // the selection, asks whether the bar has them: `has_keys`.)
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
        let resp = ui.interact(
            rect,
            bar_id(),
            if enabled {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            },
        );
        let pos = self.player.unwrap_or(total).min(total);
        resp.widget_info(|| {
            let mut info =
                egui::WidgetInfo::labeled(egui::Role::Slider, enabled, tr("Stitch position"));
            info.value = Some(pos as f64);
            info
        });
        // At rest a thin line; pointed at or dragged, or while the
        // stitch-out plays, it opens up to show its stops and the needle's
        // knob.
        // (Quick under the pointer, so it's there to be pressed; a slower
        // ease as playing starts and stops, which is seen and not waited
        // for. Whichever has it further open.)
        let in_hand = ui.ctx().animate_bool_with_time(
            resp.id.with("open"),
            enabled && (resp.hovered() || resp.dragged() || resp.is_pointer_button_down_on()),
            0.12,
        );
        let playing = ui.ctx().animate_bool_with_time_and_easing(
            resp.id.with("playing"),
            enabled && self.playing,
            PLAY_EASE_S,
            egui::emath::easing::cubic_in_out,
        );
        let open = in_hand.max(playing);
        let lerp = |a: f32, b: f32| a + (b - a) * open;
        // The bar itself, inset so the needle's knob fits at either end.
        let bar = Rect::from_center_size(rect.center(), Vec2::new(width - 2.0 * INSET, lerp(3.0, 8.0)));
        // (Room for a gap between stops, opened up, when they're not too
        // many for one. Each has its place whether or not it's open: they
        // don't move as it opens.)
        let gaps = bar.width() / (stops.len() as f32) > STOP_LEAST + 1.0;
        let edges = stop_edges(&stops, bar, if gaps { STOP_LEAST } else { 0.0 }, ui.pixels_per_point());
        let x_of = |i: usize| x_at(&stops, &edges, i);

        // Pressed or dragged: the needle goes there, onto a stop's end when
        // that's within a few points.
        if enabled
            && (resp.is_pointer_button_down_on() || resp.dragged())
            && let Some(at) = resp.interact_pointer_pos()
        {
            let snapped = stops
                .iter()
                .copied()
                .filter(|&s| (x_of(s) - at.x).abs() <= SNAP)
                .min_by(|&a, &b| (x_of(a) - at.x).abs().total_cmp(&(x_of(b) - at.x).abs()));
            let to = snapped.unwrap_or_else(|| {
                stitch_at(&stops, &edges, at.x)
            });
            self.playing = false;
            self.player = (to < total).then_some(to);
        }
        // With the keyboard's focus, the arrows move it a stitch (ten with
        // Shift), Home and End to either end: as a slider's do.
        if enabled && resp.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    resp.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        ..Default::default()
                    },
                )
            });
            let at = self.player.unwrap_or(total).min(total);
            let to = ui.input(|i| {
                let step = if i.modifiers.shift { 10 } else { 1 };
                if i.key_pressed(egui::Key::ArrowLeft) {
                    Some(at.saturating_sub(step))
                } else if i.key_pressed(egui::Key::ArrowRight) {
                    Some((at + step).min(total))
                } else if i.key_pressed(egui::Key::Home) {
                    Some(0)
                } else if i.key_pressed(egui::Key::End) {
                    Some(total)
                } else {
                    None
                }
            });
            if let Some(to) = to {
                self.playing = false;
                self.player = (to < total).then_some(to);
            }
        }
        let pos = self.player.unwrap_or(total).min(total);

        let painter = ui.painter_at(rect);
        if !enabled {
            painter.rect_filled(bar, 2.0, p.hover);
            return;
        }
        let gap = if gaps { STOP_GAP * open } else { 0.0 };
        let round = lerp(1.5, 2.0);
        // Where the pointer is along the bar: over it, or dragging the
        // needle (even off it, then at the nearer end).
        let hover_x = if resp.dragged() || resp.is_pointer_button_down_on() {
            resp.interact_pointer_pos()
                .map(|h| h.x.clamp(bar.left(), bar.right()))
        } else {
            resp.hover_pos().map(|h| h.x)
        };
        // Over a break between two stops (where the machine stops), or
        // else over a stop.
        // (A break's reach is no more than half the shorter stop beside
        // it: a short stop is still pointed at across most of itself, and
        // the bar's end, past a short last stop, isn't taken for the
        // break before it.)
        let reach = |j: usize| {
            let side = |a: usize, b: usize| (x_of(stops[b]) - x_of(stops[a])) / 2.0;
            BREAK_HOVER.min(side(j - 1, j)).min(side(j, j + 1))
        };
        let near_break = hover_x.and_then(|hx| {
            (1..stops.len() - 1)
                .filter(|&j| (x_of(stops[j]) - hx).abs() <= reach(j))
                // (At the end of the bar it's the last stop, all sewn.)
                .filter(|_| hx < bar.right())
                .min_by(|&a, &b| {
                    (x_of(stops[a]) - hx).abs().total_cmp(&(x_of(stops[b]) - hx).abs())
                })
        });
        let mut hovered = None;
        for (k, (&bi, w)) in blocks.iter().zip(stops.windows(2)).enumerate() {
            let b = &self.design.blocks[bi];
            let (a, z) = (w[0], w[1]);
            // (The same between any two: the shortest has room for it.)
            let trim = gap / 2.0;
            let seg = Rect::from_x_y_ranges(
                x_of(a) + if k == 0 { 0.0 } else { trim }
                    ..=x_of(z) - if z == total { 0.0 } else { trim },
                bar.y_range(),
            );
            let c = Color32::from_rgb(b.color[0], b.color[1], b.color[2]);
            // Faded where it's still to sew, bright where it's sewn (and
            // quieter at rest).
            painter.rect_filled(seg, round, c.gamma_multiply(lerp(0.22, 0.3)));
            // (Not while the needle is still in the gap before it.)
            if x_of(pos) > seg.min.x {
                let mut sewn = seg;
                sewn.max.x = sewn.max.x.min(x_of(pos));
                painter.rect_filled(sewn, round, c.gamma_multiply(lerp(0.75, 1.0)));
            }
            // (An edge, for a thread near the bar's own color.)
            painter.rect_stroke(
                seg,
                round,
                Stroke::new(1.0, Color32::from_black_alpha((30.0 * open) as u8)),
                egui::StrokeKind::Inside,
            );
            if hover_x.is_some_and(|x| {
                x >= x_of(a) && if z == total { x <= bar.right() } else { x < x_of(z) + gap }
            }) {
                hovered = Some(k);
            }
        }
        // The break pointed at: a mark across it.
        if let Some(j) = near_break.filter(|_| open > 0.5) {
            let bx = x_of(stops[j]);
            painter.line_segment(
                [Pos2::new(bx, bar.top() - 3.0), Pos2::new(bx, bar.bottom() + 3.0)],
                Stroke::new(2.0, p.secondary),
            );
        }
        // The needle: a short mark at rest (none at the end, the whole
        // design), the line and knob when open.
        let x = x_of(pos);
        let reach = lerp(if pos < total { 5.0 } else { 0.0 }, 8.0);
        if reach > 0.0 {
            painter.line_segment(
                [Pos2::new(x, rect.center().y - reach), Pos2::new(x, rect.center().y + reach)],
                Stroke::new(lerp(1.5, 2.0), p.text.gamma_multiply(lerp(0.7, 1.0))),
            );
        }
        if open > 0.0 {
            painter.circle(
                Pos2::new(x, rect.center().y),
                4.0 * open,
                // Solid at the end: the whole design sewn.
                if pos >= total { p.text } else { p.toolbar },
                Stroke::new(1.5, p.text.gamma_multiply(open)),
            );
        }

        let tip = match (near_break, hovered) {
            (Some(j), _) => Some(self.break_tip(&blocks, j)),
            (None, Some(k)) => Some(self.stop_tip(&blocks, k)),
            _ => None,
        };
        // At once, by the pointer (a tooltip that waits for the pointer to
        // rest would hardly ever show on something moved along), and while
        // the needle is dragged.
        if let (Some(tip), Some(x)) = (tip, hover_x) {
            self.tip_area(ui, resp.id.with("tip"), &tip, x, rect.top() - 4.0);
        }
    }

    /// The design's blocks that have stitches, one per stop on the bar.
    #[cfg(test)]
    fn stop_blocks(&self) -> std::rc::Rc<[usize]> {
        self.stops_and_blocks().1
    }

    /// A thread's name, as the Threads panel gives it.
    fn thread_name(&self, c: [u8; 3]) -> String {
        let (_, name, number) = crate::threads::named(self.view_tools.brand, c);
        crate::threads::label(name, number)
    }

    /// A stop's hover text: just its thread.
    fn stop_tip(&self, blocks: &[usize], k: usize) -> Tip {
        Tip::Thread(self.design.blocks[blocks[k]].color)
    }

    /// A break's hover text: the thread before and after it (the stretch
    /// either side can be too short to make out), or what's done at the
    /// machine there in the same thread.
    fn break_tip(&self, blocks: &[usize], j: usize) -> Tip {
        let (before, after) = (blocks[j - 1], blocks[j]);
        let (from, to) = (self.design.blocks[before].color, self.design.blocks[after].color);
        if from != to {
            Tip::Change(from, to)
        } else {
            Tip::Do(match self.applique_step(before, after) {
                Some(1) => tr("Place the fabric").to_string(),
                Some(_) => tr("Trim the fabric").to_string(),
                None => tr("Pause").to_string(),
            })
        }
    }

    /// The tooltip, centred on `x` with its bottom at `bottom`. Laid out
    /// here first, so it's placed by its size this frame: an area placed by
    /// its bottom would use last frame's size, and for a frame a tooltip
    /// that just grew a line would hang over the bar.
    fn tip_area(&self, ui: &egui::Ui, id: egui::Id, tip: &Tip, x: f32, bottom: f32) {
        const SWATCH: f32 = 10.0;
        const GAP: f32 = 6.0;
        const DIVIDER: f32 = 16.0;
        let galley = |text: String| {
            egui::WidgetText::from(text).into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                egui::TextStyle::Body,
            )
        };
        // Each line: (swatch, text).
        let lines: Vec<(Option<[u8; 3]>, std::sync::Arc<egui::Galley>)> = match tip {
            Tip::Thread(c) => vec![(Some(*c), galley(self.thread_name(*c)))],
            Tip::Change(a, b) => vec![
                (Some(*a), galley(self.thread_name(*a))),
                (Some(*b), galley(self.thread_name(*b))),
            ],
            Tip::Do(what) => vec![(None, galley(what.clone()))],
        };
        let line_w = |l: &(Option<[u8; 3]>, std::sync::Arc<egui::Galley>)| {
            l.1.size().x + if l.0.is_some() { SWATCH + GAP } else { 0.0 }
        };
        let line_h = |l: &(Option<[u8; 3]>, std::sync::Arc<egui::Galley>)| l.1.size().y.max(SWATCH);
        let inner = Vec2::new(
            lines.iter().map(line_w).fold(0.0, f32::max),
            lines.iter().map(line_h).sum::<f32>() + DIVIDER * (lines.len() - 1) as f32,
        );
        let style = ui.style();
        let margin = style.spacing.menu_margin;
        let stroke = style.visuals.window_stroke.width;
        let outer = inner + margin.sum() + Vec2::splat(2.0 * stroke);
        let screen = ui.ctx().content_rect();
        let left = (x - outer.x / 2.0).clamp(screen.left(), (screen.right() - outer.x).max(screen.left()));
        egui::Area::new(id)
            .order(egui::Order::Tooltip)
            .fixed_pos(Pos2::new(left, bottom - outer.y))
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let (r, _) = ui.allocate_exact_size(inner, Sense::hover());
                    let mut y = r.top();
                    for (k, l) in lines.iter().enumerate() {
                        if k > 0 {
                            // The divider, a down arrow on it.
                            let mid = y + DIVIDER / 2.0;
                            let line = ui.visuals().widgets.noninteractive.bg_stroke;
                            let fill = ui.visuals().window_fill;
                            let arrow = Rect::from_center_size(Pos2::new(r.center().x, mid), Vec2::splat(12.0));
                            ui.painter().hline(r.x_range(), mid, line);
                            ui.painter().rect_filled(arrow.expand(3.0), 0.0, fill);
                            crate::icons::paint(
                                ui.painter(),
                                arrow,
                                crate::icons::Icon::ArrowDown,
                                ui.visuals().weak_text_color(),
                            );
                            y += DIVIDER;
                        }
                        let h = line_h(l);
                        let mut tx = r.left();
                        if let Some(c) = l.0 {
                            let sw = Rect::from_min_size(Pos2::new(tx, y + (h - SWATCH) / 2.0), Vec2::splat(SWATCH));
                            ui.painter().rect_filled(sw, 2.0, Color32::from_rgb(c[0], c[1], c[2]));
                            ui.painter().rect_stroke(
                                sw,
                                2.0,
                                Stroke::new(1.0, Color32::from_black_alpha(40)),
                                egui::StrokeKind::Inside,
                            );
                            tx += SWATCH + GAP;
                        }
                        let text = Rect::from_min_size(Pos2::new(tx, y + (h - l.1.size().y) / 2.0), l.1.size());
                        ui.put(text, egui::Label::new(egui::WidgetText::Galley(l.1.clone())));
                        y += h;
                    }
                });
            });
    }

    /// Which of an appliqué's stops the break between blocks `before` and
    /// `after` (the same thread) is: 1 after its placement line, 2 after
    /// its tack-down. None for another stop (an object's own Stop).
    fn applique_step(&self, before: usize, after: usize) -> Option<usize> {
        use zigzag::params::Kind;
        let shapes = &self.design.block_shapes;
        let next = shapes.get(after)?;
        let i = shapes.get(before)?.iter().copied().find(|&i| {
            next.contains(&i)
                && self
                    .doc
                    .shapes
                    .get(i)
                    .is_some_and(|s| s.params.kind == Some(Kind::Applique))
        })?;
        Some(shapes[..=before].iter().filter(|v| v.contains(&i)).count())
    }
}

/// What the bar's tooltip shows.
#[derive(Clone, Debug, PartialEq)]
enum Tip {
    /// A stop's thread.
    Thread([u8; 3]),
    /// A break where the thread changes: from, to.
    Change([u8; 3], [u8; 3]),
    /// A break in the same thread: what's done at the machine.
    Do(String),
}

#[cfg(test)]
mod tests {
    use crate::app::Studio;
    use eframe::egui::Vec2;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use std::path::PathBuf;

    fn studio() -> Harness<'static, Studio> {
        let path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(Some(path), None),
            );
        for _ in 0..400 {
            h.run_steps(1);
            if !h.state().planner.pending && h.state().design.stitch_count() > 0 {
                break;
            }
        }
        h
    }

    /// However few a stop's stitches, it shows, with the same gap beside
    /// it as any other; and a press finds the stitch that's drawn there.
    #[test]
    fn the_gaps_are_alike_however_short_the_stops() {
        use super::{STOP_GAP, STOP_LEAST, stitch_at, stop_edges, x_at};
        use eframe::egui::{Rect, pos2};
        let stops = [0, 9000, 9700, 9710, 9711, 9760, 9765, 20000];
        for (left, ppp) in [(0.0, 1.0), (103.4, 1.0), (103.4, 2.0), (17.3, 1.5)] {
            let bar = Rect::from_min_size(pos2(left, 0.0), eframe::egui::vec2(142.0, 8.0));
            let edges = stop_edges(&stops, bar, STOP_LEAST, ppp);
            assert_eq!((edges[0], edges[stops.len() - 1]), (bar.left(), bar.right()));
            for (k, w) in edges.windows(2).enumerate() {
                // (To within a pixel: they're on whole ones.)
                assert!(w[1] - w[0] >= STOP_LEAST - 1.01 / ppp, "stop {k}: {edges:?}");
                assert!(w[1] - w[0] - STOP_GAP > 1.0, "stop {k} shows: {edges:?}");
            }
            for e in &edges[1..stops.len() - 1] {
                assert!((e * ppp - (e * ppp).round()).abs() < 0.01, "{e} at {ppp}");
            }
            let mut before = f32::MIN;
            for i in 0..=20000 {
                let x = x_at(&stops, &edges, i);
                assert!(x >= before && x <= bar.right() + 0.01, "{i} at {x}, after {before}");
                before = x;
            }
            for (k, &s) in stops.iter().enumerate() {
                assert!((x_at(&stops, &edges, s) - edges[k]).abs() < 0.01);
            }
            for i in [0, 5, 4500, 9704, 9710, 9740, 15000, 20000] {
                let back = stitch_at(&stops, &edges, x_at(&stops, &edges, i));
                assert!(back.abs_diff(i) <= 1, "{i} came back {back}");
            }
            assert_eq!(stitch_at(&stops, &edges, bar.left() - 50.0), 0);
            assert_eq!(stitch_at(&stops, &edges, bar.right() + 50.0), 20000);
        }
        // No room for gaps, and nothing to sew: as far as the stitches go.
        let bar = Rect::from_min_size(pos2(0.0, 0.0), eframe::egui::vec2(100.0, 8.0));
        assert_eq!(stop_edges(&[0, 25, 100], bar, 0.0, 1.0), [0.0, 25.0, 100.0]);
        assert_eq!(x_at(&[0], &stop_edges(&[0], bar, STOP_LEAST, 1.0), 0), 0.0);
        assert_eq!(stitch_at(&[0], &[0.0], 40.0), 0);
    }

    #[test]
    fn with_the_keyboard_the_arrows_move_the_needle_a_stitch() {
        use eframe::egui::{Key, Modifiers};
        let mut h = studio();
        let total = h.state().design.stitch_count();
        h.state_mut().set_selection(&[0]);
        h.run_steps(2);
        let at = format!("{:?}", h.state().doc.shapes[0].geometry);
        h.get_by_label("Stitch position").focus();
        h.run_steps(2);
        assert!(super::has_keys(&h.ctx));
        h.key_press(Key::ArrowLeft);
        h.run_steps(2);
        assert_eq!(h.state().player, Some(total - 1));
        h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowLeft);
        h.run_steps(2);
        assert_eq!(h.state().player, Some(total - 11));
        h.key_press(Key::ArrowRight);
        h.run_steps(2);
        assert_eq!(h.state().player, Some(total - 10));
        h.key_press(Key::Home);
        h.run_steps(2);
        assert_eq!(h.state().player, Some(0));
        h.key_press(Key::End);
        h.run_steps(2);
        assert_eq!(h.state().player, None);
        // (The bar's keys, not the selection's: nothing was moved.)
        assert_eq!(format!("{:?}", h.state().doc.shapes[0].geometry), at);
    }

    #[test]
    fn the_needle_steps_from_stop_to_stop() {
        let mut h = studio();
        let stops = h.state().stops();
        let total = h.state().design.stitch_count();
        assert!(stops.len() > 2, "the badge has several threads: {stops:?}");
        assert_eq!(*stops.last().unwrap(), total);
        // From the whole design, back to where the last stop began…
        h.state_mut().jump_stop(false);
        assert_eq!(h.state().player, Some(stops[stops.len() - 2]));
        // …and back again to the start.
        for _ in 0..stops.len() {
            h.state_mut().jump_stop(false);
        }
        assert_eq!(h.state().player, Some(0));
        // Forward: each stop's end in turn, then the whole design.
        for &s in &stops[1..stops.len() - 1] {
            h.state_mut().jump_stop(true);
            assert_eq!(h.state().player, Some(s));
        }
        h.state_mut().jump_stop(true);
        assert_eq!(h.state().player, None);
        // Part way through a stop, back goes to where it began.
        h.state_mut().player = Some(stops[1] + 1);
        h.state_mut().jump_stop(false);
        assert_eq!(h.state().player, Some(stops[1]));
        // Playing, a step pauses it.
        h.state_mut().toggle_play();
        h.state_mut().jump_stop(true);
        assert!(!h.state().playing);
    }

    #[test]
    fn the_buttons_and_keys_step_too() {
        let mut h = studio();
        let stops = h.state().stops();
        h.state_mut().player = Some(0);
        h.run_steps(1);
        h.get_by_label("Next Stop").click();
        h.run_steps(1);
        assert_eq!(h.state().player, Some(stops[1]));
        h.get_by_label("Previous Stop").click();
        h.run_steps(1);
        assert_eq!(h.state().player, Some(0));
        h.key_press(eframe::egui::Key::Period);
        h.run_steps(1);
        assert_eq!(h.state().player, Some(stops[1]));
        h.key_press(eframe::egui::Key::Comma);
        h.run_steps(1);
        assert_eq!(h.state().player, Some(0));
    }

    #[test]
    fn pressing_the_bar_moves_the_needle_there() {
        let mut h = studio();
        let stops = h.state().stops();
        let total = *stops.last().unwrap();
        let bar = h.get_by_label("Stitch position").rect();
        // Halfway along: about half the stitches.
        let mid = bar.center();
        h.drag_at(mid);
        h.run_steps(1);
        h.drop_at(mid);
        h.run_steps(1);
        let at = h.state().player.expect("part way");
        assert!(at.abs_diff(total / 2) < total / 20, "{at} of {total}");
        // Near where the first stop ends: exactly there.
        let inner = bar.width() - 2.0 * super::INSET;
        let x = bar.left() + super::INSET + inner * stops[1] as f32 / total as f32 + 2.0;
        let p = eframe::egui::pos2(x, bar.center().y);
        h.drag_at(p);
        h.run_steps(1);
        h.drop_at(p);
        h.run_steps(1);
        assert_eq!(h.state().player, Some(stops[1]));
    }

    #[test]
    fn the_breaks_say_what_is_done_at_the_machine() {
        let dir = std::env::temp_dir().join(format!("zigzag-stops-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("patch.svg");
        std::fs::write(
            &path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">
  <rect id="patch applique" x="2" y="2" width="30" height="30" fill="#cc2222"/>
  <circle id="dot" cx="48" cy="20" r="8" fill="#2244cc"/>
</svg>"##,
        )
        .unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(Some(path), None),
            );
        for _ in 0..400 {
            h.run_steps(1);
            if !h.state().planner.pending && h.state().design.stitch_count() > 0 {
                break;
            }
        }
        let s = h.state();
        let blocks = s.stop_blocks();
        assert_eq!(blocks.len(), 4, "placement | tack-down | cover | dot");
        use super::Tip;
        let tips: Vec<Tip> = (1..4).map(|j| s.break_tip(&blocks, j)).collect();
        assert_eq!(tips[0], Tip::Do("Place the fabric".into()));
        assert_eq!(tips[1], Tip::Do("Trim the fabric".into()));
        assert_eq!(tips[2], Tip::Change([0xcc, 0x22, 0x22], [0x22, 0x44, 0xcc]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pointing_at_the_bar_shows_the_stop() {
        let mut h = studio();
        let bar = h.get_by_label("Stitch position").rect();
        let at = eframe::egui::pos2(bar.left() + 10.0, bar.center().y);
        // (At once: no waiting for the pointer to rest. The Threads
        // panel names the thread too: the tooltip is one more.)
        let thread = {
            let s = h.state();
            s.thread_name(s.design.blocks[s.stop_blocks()[0]].color)
        };
        let before = h.query_all_by_label(&thread).count();
        h.hover_at(at);
        h.run_steps(2);
        assert_eq!(
            h.query_all_by_label(&thread).count(),
            before + 1,
            "a tooltip naming the thread"
        );
        // Above the bar, not over it.
        let tip = h
            .query_all_by_label(&thread)
            .map(|n| n.rect())
            .max_by(|a, b| a.bottom().total_cmp(&b.bottom()))
            .unwrap();
        assert!(tip.bottom() <= bar.top(), "{tip:?} over {bar:?}");
    }

    #[test]
    fn the_tooltip_shows_while_scrubbing_too() {
        let mut h = studio();
        let bar = h.get_by_label("Stitch position").rect();
        let at = eframe::egui::pos2(bar.left() + 10.0, bar.center().y);
        let thread = {
            let s = h.state();
            s.thread_name(s.design.blocks[s.stop_blocks()[0]].color)
        };
        let before = h.query_all_by_label(&thread).count();
        h.drag_at(at);
        h.run_steps(2);
        assert_eq!(h.query_all_by_label(&thread).count(), before + 1, "shown while pressed");
        h.drop_at(at);
        h.run_steps(1);
    }

    #[test]
    fn a_tooltip_that_grows_a_line_never_hangs_over_the_bar() {
        let mut h = studio();
        let s = h.state();
        let (blocks, stops) = (s.stop_blocks(), s.stops());
        let total = *stops.last().unwrap();
        let j = (1..blocks.len())
            .find(|&j| s.design.blocks[blocks[j - 1]].color != s.design.blocks[blocks[j]].color)
            .unwrap();
        let names = [
            s.thread_name(s.design.blocks[blocks[j - 1]].color),
            s.thread_name(s.design.blocks[blocks[j]].color),
        ];
        let bar = h.get_by_label("Stitch position").rect();
        let inner = bar.width() - 2.0 * super::INSET;
        let x_of = |i: usize| bar.left() + super::INSET + inner * i as f32 / total as f32;
        // On the stretch before the break (one line), then on the break
        // (two): every frame, the tooltip is above the bar.
        h.hover_at(eframe::egui::pos2((x_of(stops[j - 1]) + x_of(stops[j])) / 2.0, bar.center().y));
        h.run_steps(2);
        h.hover_at(eframe::egui::pos2(x_of(stops[j]), bar.center().y));
        for _ in 0..3 {
            h.run_steps(1);
            for n in &names {
                for r in h.query_all_by_label(n).map(|n| n.rect()) {
                    // (The Threads panel's name too: nowhere near the bar.)
                    assert!(!r.intersects(bar), "{n} over the bar: {r:?}");
                }
            }
        }
    }

    #[test]
    fn a_change_shows_both_threads_one_over_the_other() {
        let mut h = studio();
        let s = h.state();
        let (blocks, stops) = (s.stop_blocks(), s.stops());
        let total = *stops.last().unwrap();
        // The first break between two different threads.
        let j = (1..blocks.len())
            .find(|&j| s.design.blocks[blocks[j - 1]].color != s.design.blocks[blocks[j]].color)
            .expect("the badge changes thread");
        let (from, to) = (
            s.thread_name(s.design.blocks[blocks[j - 1]].color),
            s.thread_name(s.design.blocks[blocks[j]].color),
        );
        let bar = h.get_by_label("Stitch position").rect();
        let inner = bar.width() - 2.0 * super::INSET;
        let x = bar.left() + super::INSET + inner * stops[j] as f32 / total as f32;
        let lowest = |h: &Harness<'_, Studio>, name: &str| {
            h.query_all_by_label(name)
                .map(|n| n.rect())
                .max_by(|a, b| a.bottom().total_cmp(&b.bottom()))
                .unwrap()
        };
        h.hover_at(eframe::egui::pos2(x, bar.center().y));
        h.run_steps(2);
        let (a, b) = (lowest(&h, &from), lowest(&h, &to));
        assert!(b.bottom() <= bar.top(), "above the bar: {b:?}");
        assert!(a.bottom() < b.top(), "{from} over {to}: {a:?} {b:?}");
    }

    #[test]
    fn what_follows_the_count_stays_put() {
        let mut h = studio();
        let at = |h: &Harness<'_, Studio>| h.get_by_label("Stitch Lines").rect().left();
        h.state_mut().player = None;
        h.run_steps(2);
        let full = at(&h);
        h.state_mut().player = Some(0);
        h.run_steps(2);
        assert_eq!(at(&h), full, "0 / … takes the room 13,250 / … does");
    }

    #[test]
    fn stop_edges_stays_monotonic_without_gaps_on_fractional_bar() {
        use eframe::egui::{Pos2, Rect};
        let stops: Vec<usize> = (0..=40).map(|k| if k == 0 { 0 } else { 1 + k * 100 }).collect();
        let bar = Rect::from_min_max(Pos2::new(100.3, 0.0), Pos2::new(308.7, 10.0));
        let edges = super::stop_edges(&stops, bar, 0.0, 1.0);
        assert_eq!(edges.first(), Some(&bar.left()));
        assert_eq!(edges.last(), Some(&bar.right()));
        assert!(edges.windows(2).all(|w| w[0] <= w[1]), "{edges:?}");
    }
}
