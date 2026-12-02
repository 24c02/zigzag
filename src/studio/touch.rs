//! Two fingers on the canvas: a pinch zooms about the place between them
//! and a drag pans, whatever the tool, as on any touch screen. (A
//! trackpad's pinch and scroll come as a zoom and a scroll, and are the
//! canvas's own to handle.)
//!
//! The first finger down is a press like any other, and the tool in hand
//! has begun on it by the time the second lands. That's called off, nothing
//! changed, and the tool sits out until every finger is up: the last one
//! leaving doesn't draw, select or let go of anything.

use crate::app::Studio;
use eframe::egui::{self, Pos2, TouchPhase, response::Flags};
use zigzag::geom::P;

/// The fingers on the screen, as of the last touch seen. (Kept here, one
/// touch at a time, rather than read from egui's own account of a pinch:
/// that one starts over in any frame a finger lands in, and so loses what
/// the fingers did in a frame that was slow to come.)
#[derive(Default)]
pub struct Fingers {
    /// Which, and where each is.
    down: Vec<(u64, Pos2)>,
    /// Two of them are moving the view: until every one is up, the tools
    /// sit out.
    pub nav: bool,
}

impl Fingers {
    /// The middle of two fingers or more, and how far from it they are.
    fn hold(&self) -> Option<(Pos2, f32)> {
        if self.down.len() < 2 {
            return None;
        }
        let n = self.down.len() as f32;
        let mid = self
            .down
            .iter()
            .fold(egui::Vec2::ZERO, |sum, f| sum + f.1.to_vec2())
            / n;
        let mid = mid.to_pos2();
        let apart = self.down.iter().map(|f| f.1.distance(mid)).sum::<f32>() / n;
        Some((mid, apart))
    }
}

impl Studio {
    /// Once a frame, with the canvas's response before any tool has seen
    /// it: move the view with two fingers, and keep the tools out of it.
    pub(crate) fn touch_navigate(&mut self, ctx: &egui::Context, resp: &mut egui::Response) {
        let (touches, any, left) = ctx.input(|i| {
            let touches: Vec<(u64, TouchPhase, Pos2)> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Touch { id, phase, pos, .. } => Some((id.0, *phase, *pos)),
                    _ => None,
                })
                .collect();
            // (The app sent to the background, or the window left, mid-
            // gesture: the touches' ends may never come.)
            let left = i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(false)));
            (touches, i.any_touches(), left)
        });
        if left {
            self.fingers.down.clear();
        }
        let was = self.fingers.nav;
        // (It starts with a finger that pressed the canvas: one holding a
        // slider in a panel isn't half of a pinch.)
        let on_canvas = was || resp.is_pointer_button_down_on();
        for (id, phase, pos) in touches {
            match phase {
                TouchPhase::Start => {
                    self.fingers.down.retain(|f| f.0 != id);
                    self.fingers.down.push((id, pos));
                    if on_canvas && self.fingers.down.len() >= 2 && !self.fingers.nav {
                        self.fingers.nav = true;
                        self.call_off_gesture();
                    }
                }
                TouchPhase::Move => {
                    let before = self.fingers.hold();
                    if let Some(f) = self.fingers.down.iter_mut().find(|f| f.0 == id) {
                        f.1 = pos;
                    }
                    if let (true, Some((from, was_apart)), Some((to, apart))) =
                        (self.fingers.nav, before, self.fingers.hold())
                    {
                        // What was between the fingers stays between them:
                        // along with them first, then scaled about where
                        // they are now.
                        let d = to - from;
                        self.view.center = self.view.center
                            - P::new(d.x as f64, d.y as f64) * (10.0 / self.view.scale as f64);
                        if was_apart > 1.0 && apart > 1.0 {
                            self.view.zoom_at(resp.rect, to, apart / was_apart);
                        }
                    }
                }
                TouchPhase::End | TouchPhase::Cancel => {
                    self.fingers.down.retain(|f| f.0 != id);
                }
            }
        }
        // (By egui's count too: a touch whose end never came isn't held
        // against the next.)
        if !any {
            self.fingers.down.clear();
        }
        if self.fingers.down.is_empty() {
            self.fingers.nav = false;
        }
        // (The frame the fingers leave in included: a release there is the
        // end of the gesture, not a click.)
        if was || self.fingers.nav {
            resp.flags.remove(
                Flags::HOVERED
                    | Flags::CONTAINS_POINTER
                    | Flags::CLICKED
                    | Flags::FAKE_PRIMARY_CLICKED
                    | Flags::LONG_TOUCHED
                    | Flags::DRAG_STARTED
                    | Flags::DRAGGED
                    | Flags::DRAG_STOPPED
                    | Flags::IS_POINTER_BUTTON_DOWN_ON,
            );
            resp.interact_pointer_pos_or_nan = Pos2::NAN;
        }
    }

    /// Drop what the tool in hand began on the press that's still down,
    /// the document and the path being drawn as they were before it.
    pub(crate) fn call_off_gesture(&mut self) {
        // Something being moved, sized or turned.
        if let Some(d) = self.drag.take() {
            self.doc = d.base;
            self.dirty |= d.split;
        }
        // A point, a handle or a corner.
        self.cancel_point_drag();
        self.marquee = None;
        self.panning = false;
        // A text's place on its path.
        self.call_off_bracket();
        // A stitch angle or a start or end marker, changed as it's dragged.
        let live = self.angle_drag.take().is_some() | self.view_tools.marker_drag.take().is_some();
        if live && self.editing {
            self.doc = self.stable.clone();
            self.undo.pop();
            self.editing = false;
            self.dirty = true;
        }
        if std::mem::take(&mut self.view_tools.measuring) {
            self.view_tools.measure = None;
        }
        // A shape, a stroke or a loop being drawn.
        self.shapes.call_off();
        self.brush.call_off();
        self.gesture = Default::default();
        self.view_tools.lasso.clear();
        self.view_tools.build.cancel();
        // The point the Pen or the Curvature tool placed on the press.
        if self.view_tools.pen_press.take().is_some() {
            self.view_tools.pen = self.view_tools.pen_base.clone();
            if self.view_tools.pen.is_empty() {
                self.view_tools.pen_continue = None;
            }
        }
        self.view_tools.curve.call_off();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Tool;
    use eframe::egui::{Event, TouchDeviceId, TouchId, Vec2};
    use egui_kittest::Harness;

    fn harness() -> Harness<'static, Studio> {
        let path =
            std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(Some(path), None),
            );
        h.run_steps(4);
        h
    }

    /// A finger, as a touch screen reports it: the touch itself, and (for
    /// the first one down) the pointer it stands in for.
    fn finger(h: &mut Harness<'_, Studio>, id: u64, phase: TouchPhase, pos: Pos2) {
        h.event(Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(id),
            phase,
            pos,
            force: None,
        });
        if id == 0 {
            match phase {
                TouchPhase::Start => {
                    h.event(Event::PointerMoved(pos));
                    h.event(Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Default::default(),
                    });
                }
                TouchPhase::Move => h.event(Event::PointerMoved(pos)),
                TouchPhase::End | TouchPhase::Cancel => {
                    h.event(Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: Default::default(),
                    });
                    h.event(Event::PointerGone);
                }
            }
        }
        h.run_steps(1);
    }

    /// Two fingers down at `a` and `b`, moved to `a2` and `b2` in steps,
    /// and lifted (the first one down last).
    fn two_fingers(h: &mut Harness<'_, Studio>, a: Pos2, b: Pos2, a2: Pos2, b2: Pos2) {
        finger(h, 0, TouchPhase::Start, a);
        // (The first is already going somewhere when the second lands.)
        finger(h, 0, TouchPhase::Move, a + Vec2::new(12.0, 9.0));
        finger(h, 0, TouchPhase::Move, a);
        finger(h, 1, TouchPhase::Start, b);
        for k in 1..=8 {
            let t = k as f32 / 8.0;
            finger(h, 0, TouchPhase::Move, a + (a2 - a) * t);
            finger(h, 1, TouchPhase::Move, b + (b2 - b) * t);
        }
        finger(h, 1, TouchPhase::End, b2);
        finger(h, 0, TouchPhase::Move, a2 + Vec2::new(20.0, 0.0));
        finger(h, 0, TouchPhase::End, a2 + Vec2::new(20.0, 0.0));
        h.run_steps(2);
    }

    #[test]
    fn two_fingers_zoom_and_pan_the_view() {
        let mut h = harness();
        let rect = h.state().canvas_rect;
        let c = rect.center();
        let before = h.state().view;
        // Apart: twice as far from each other, about the same middle.
        let (a, b) = (c + Vec2::new(-50.0, 0.0), c + Vec2::new(50.0, 0.0));
        let (a2, b2) = (c + Vec2::new(-100.0, 0.0), c + Vec2::new(100.0, 0.0));
        let under = before.to_design(rect, c);
        two_fingers(&mut h, a, b, a2, b2);
        let zoomed = h.state().view;
        assert!(
            (zoomed.scale / before.scale - 2.0).abs() < 0.05,
            "{} from {}",
            zoomed.scale,
            before.scale
        );
        // What was between the fingers still is.
        let now = zoomed.to_screen(rect, under);
        assert!((now - c).length() < 1.5, "{now:?} for {c:?}");
        // Together, the same way: the view goes along, no nearer or further.
        let by = Vec2::new(120.0, -60.0);
        two_fingers(&mut h, a, b, a + by, b + by);
        let panned = h.state().view;
        assert!((panned.scale - zoomed.scale).abs() < 1e-3);
        let now = panned.to_screen(rect, under);
        assert!((now - (c + by)).length() < 1.5, "{now:?}");
        assert!(
            !h.state().fingers.nav,
            "and it's over when the fingers are up"
        );
    }

    #[test]
    fn a_pinch_that_comes_all_in_one_frame_is_all_there() {
        // A frame slow to come has the fingers landing and moving in it:
        // none of the way they went is lost.
        let mut h = harness();
        let rect = h.state().canvas_rect;
        let c = rect.center();
        let before = h.state().view;
        let touch = |id: u64, phase: TouchPhase, pos: Pos2| Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(id),
            phase,
            pos,
            force: None,
        };
        let (a, b) = (c + Vec2::new(-40.0, 0.0), c + Vec2::new(40.0, 0.0));
        h.event(touch(0, TouchPhase::Start, a));
        h.event(Event::PointerMoved(a));
        h.event(Event::PointerButton {
            pos: a,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        });
        h.event(touch(1, TouchPhase::Start, b));
        for k in 1..=4 {
            let out = Vec2::new(10.0 * k as f32, 0.0);
            h.event(touch(0, TouchPhase::Move, a - out));
            h.event(Event::PointerMoved(a - out));
            h.event(touch(1, TouchPhase::Move, b + out));
        }
        h.run_steps(1);
        let now = h.state().view;
        assert!(
            (now.scale / before.scale - 2.0).abs() < 0.01,
            "{} from {}",
            now.scale,
            before.scale
        );
        finger(&mut h, 1, TouchPhase::End, b);
        finger(&mut h, 0, TouchPhase::End, a);
        h.run_steps(2);
        assert!(!h.state().fingers.nav);
    }

    #[test]
    fn a_second_finger_calls_off_what_the_first_began() {
        let mut h = harness();
        let rect = h.state().canvas_rect;
        let c = rect.center();
        let (a, b) = (c + Vec2::new(-60.0, 10.0), c + Vec2::new(60.0, -10.0));
        let (a2, b2) = (c + Vec2::new(-90.0, 40.0), c + Vec2::new(90.0, 20.0));
        let svg = h.state().doc.to_svg().unwrap();
        let (shapes, undo) = (h.state().doc.shapes.len(), h.state().undo.len());
        let unchanged = |h: &Harness<'_, Studio>, what: &str| {
            let s = h.state();
            assert_eq!(s.doc.shapes.len(), shapes, "{what}: a shape more or less");
            assert_eq!(s.doc.to_svg().unwrap(), svg, "{what}: the document changed");
            assert_eq!(s.undo.len(), undo, "{what}: an undo step");
            assert!(
                s.drag.is_none() && s.marquee.is_none(),
                "{what}: still dragging"
            );
        };
        // Selecting: nothing is moved, and no selection box is left open.
        let all: Vec<usize> = (0..shapes).collect();
        h.state_mut().set_selection(&all);
        h.run_steps(1);
        two_fingers(&mut h, a, b, a2, b2);
        unchanged(&h, "Selection");
        // Drawing: no rectangle, stroke or blob from a pinch.
        for tool in [
            Tool::Shape,
            Tool::Brush,
            Tool::Blob,
            Tool::Lasso,
            Tool::Knife,
            Tool::PathEraser,
        ] {
            h.state_mut().tool = tool;
            h.run_steps(2);
            two_fingers(&mut h, a, b, a2, b2);
            unchanged(&h, &format!("{tool:?}"));
        }
        // The Pen and the Curvature tool place a point on the press: it's
        // taken back, and the path so far is kept.
        h.state_mut().set_selection(&[]);
        for tool in [Tool::Pen, Tool::Curvature] {
            h.state_mut().tool = tool;
            h.run_steps(2);
            // (On the cloth beside the design.)
            let at = Pos2::new(rect.left() + 60.0, rect.bottom() - 60.0);
            finger(&mut h, 0, TouchPhase::Start, at);
            finger(&mut h, 0, TouchPhase::End, at);
            let drawn = |h: &Harness<'_, Studio>| {
                let v = &h.state().view_tools;
                v.pen.len() + v.curve.pts.len()
            };
            assert_eq!(drawn(&h), 1, "{tool:?}: a tap places a point");
            two_fingers(&mut h, a, b, a2, b2);
            assert_eq!(drawn(&h), 1, "{tool:?}: a pinch doesn't");
            unchanged(&h, &format!("{tool:?}"));
            h.key_press(egui::Key::Escape);
            h.run_steps(2);
        }
    }

    #[test]
    fn one_finger_still_works_the_tool_after_a_pinch() {
        let mut h = harness();
        let rect = h.state().canvas_rect;
        let c = rect.center();
        two_fingers(
            &mut h,
            c + Vec2::new(-60.0, 0.0),
            c + Vec2::new(60.0, 0.0),
            c + Vec2::new(-80.0, 0.0),
            c + Vec2::new(80.0, 0.0),
        );
        let shapes = h.state().doc.shapes.len();
        h.state_mut().tool = Tool::Shape;
        h.run_steps(2);
        let at = Pos2::new(rect.left() + 60.0, rect.bottom() - 160.0);
        finger(&mut h, 0, TouchPhase::Start, at);
        for k in 1..=6 {
            finger(
                &mut h,
                0,
                TouchPhase::Move,
                at + Vec2::splat(15.0 * k as f32),
            );
        }
        finger(&mut h, 0, TouchPhase::End, at + Vec2::splat(90.0));
        h.run_steps(2);
        assert_eq!(h.state().doc.shapes.len(), shapes + 1);
    }
}
