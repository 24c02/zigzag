//! Object › Simplify Design…: fewer threads, fewer small details and fewer
//! trims (the design's Connect and Blend are set here), with what the
//! design costs to sew before and after beside the controls. It previews on the canvas as the controls move (like Object ›
//! Path › Simplify…); OK keeps it as one undo step, Cancel puts the design
//! back.

use crate::app::{SPM, Studio};
use crate::theme::{caption, pal_ui, space};
use crate::widgets::fmt_int;
use eframe::egui::{self, Key};
use zigzag::design::Design;
use zigzag::document::{Document, SimplifyDesign, SimplifyReport, Unite};
use zigzag::{i18n::tr, tr, trn};

/// What a design costs to sew.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figures {
    pub threads: usize,
    /// Times the thread is changed (one fewer than its color blocks).
    pub changes: usize,
    pub stitches: usize,
    pub trims: usize,
    pub minutes: usize,
}

impl Figures {
    pub fn of(d: &Design) -> Figures {
        let mut threads: Vec<[u8; 3]> = d.blocks.iter().map(|b| b.color).collect();
        threads.sort_unstable();
        threads.dedup();
        let stitches = d.stitch_count();
        Figures {
            threads: threads.len(),
            changes: d.blocks.len().saturating_sub(1),
            stitches,
            trims: d.trim_count(),
            minutes: (stitches as f64 / SPM).ceil() as usize,
        }
    }
}

/// How far the Connect bar goes (mm), and the field beside it.
const CONNECT_BAR_MM: f64 = 20.0;
const CONNECT_MOST_MM: f64 = 50.0;

/// The Simplify Design window.
#[derive(Clone)]
pub struct DesignDialog {
    /// (Its `connect_mm` is the design's Connect as the window has it:
    /// set here, up or down.)
    pub opt: SimplifyDesign,
    /// The design's Blend, as the window has it.
    pub blend_mm: f64,
    /// The design as it was (Cancel puts it back).
    pub(crate) base: Document,
    /// What the canvas shows now (`None`: nothing applied yet), with its
    /// Blend.
    shown: Option<(SimplifyDesign, f64)>,
    before: Figures,
    /// How many threads the design came with.
    threads: usize,
    report: SimplifyReport,
    /// What was selected, to select again afterwards.
    selected: Vec<usize>,
}

impl DesignDialog {
    /// What it has done so far.
    #[cfg(test)]
    pub fn report(&self) -> &SimplifyReport {
        &self.report
    }
}

impl Studio {
    /// Open Object › Simplify Design….
    pub fn open_design_dialog(&mut self) {
        if self.doc.shapes.is_empty() || self.previewing() {
            return;
        }
        if self.dirty_needs_plan() {
            self.replan();
        } else {
            // (Its Before is of the design as it is, not as it was before
            // an edit whose stitches were waiting for a pause.)
            self.hurry_plan();
        }
        let selected = self
            .sel_indices()
            .iter()
            .filter_map(|&i| self.doc.shapes.get(i).map(|s| s.uid))
            .collect();
        self.layout.design_dialog = Some(DesignDialog {
            // Opens having done the one thing that costs the design
            // nothing: each thread together, where the layering allows.
            opt: SimplifyDesign {
                group: true,
                connect_mm: self.doc.settings.connect_mm,
                ..SimplifyDesign::default()
            },
            blend_mm: self.doc.settings.blend_mm,
            base: self.doc.clone(),
            shown: None,
            before: Figures::of(&self.design),
            threads: self.doc.threads().len(),
            report: SimplifyReport::default(),
            selected,
        });
    }

    /// The Simplify Design window, previewing on the canvas as it goes.
    pub fn design_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.layout.design_dialog.take() else {
            return;
        };
        let (mut ok, mut cancel, mut reset) = (false, false, false);
        let now = Figures::of(&self.design);
        // The cuts there are and the gaps sewn across, for under the
        // Connect and Blend bars; and one of those in hand (what it sews
        // is lit up on the canvas).
        let (cuts, bridged) = (self.design.trim_count(), self.design.bridges.len());
        let blended = self.design.blends.len();
        // (In hand: pointed at, dragged or changed. Not just holding the
        // keyboard's focus, which a field keeps after it's typed in: the
        // window would be drawn over and over for as long.)
        let mut peek = false;
        use crate::dialog;
        dialog::show(
            ctx,
            egui::Id::unique("simplify-design"),
            dialog::Place::TopLeft,
            |ui| {
                dialog::heading(ui, tr("Simplify Design"));
                ui.spacing_mut().slider_width = 150.0;
                crate::theme::form(ui, "simplify-design-form", |fm| {
                    fm.row(tr("Threads"), |ui, lid| {
                        let mut n = d.opt.threads.unwrap_or(d.threads).min(d.threads);
                        let r = ui
                            .add_enabled(
                                d.threads > 1,
                                egui::Slider::new(&mut n, 1..=d.threads.max(1)).show_value(false),
                            )
                            .labelled_by(lid)
                            .on_hover_text(tr(
                                "Merge the threads most alike until this many are left. Each pair becomes the one that sews more, so they stay real threads.",
                            ));
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Slider, true, tr("Threads to keep"))
                        });
                        if r.changed() {
                            d.opt.threads = (n < d.threads).then_some(n);
                        }
                        ui.label(if n < d.threads {
                            tr!("{n} of {total}", n = n, total = d.threads)
                        } else {
                            tr!("all {total}", total = d.threads)
                        });
                    });
                    fm.row(tr("Details"), |ui, lid| {
                        let mm = &mut d.opt.min_size_mm;
                        let r = ui
                            .add(
                                egui::Slider::new(mm, 0.0..=5.0)
                                    .show_value(false)
                                    .step_by(0.1)
                                    .clamping(egui::SliderClamping::Never),
                            )
                            .labelled_by(lid)
                            .on_hover_text(tr(
                                "Take out layers smaller than this across: details too small to sew well, each of which costs a stop. Lettering is left alone.",
                            ));
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Slider,
                                true,
                                tr("Smallest detail to keep"),
                            )
                        });
                        ui.add(crate::units::drag_mm(
                            mm,
                            0.0..=SimplifyDesign::MAX_SIZE_MM,
                            0.1,
                        ));
                    });
                    // Connect: gaps this short are sewn across in the open
                    // rather than cut. A bar to drag, the cuts it saves
                    // under it, and what it sews lit up on the canvas
                    // meanwhile. (Either way from what the design has:
                    // this is where it's set.)
                    fm.row(tr("Connect"), |ui, lid| {
                        let mm = &mut d.opt.connect_mm;
                        let bar = ui
                            .add(
                                egui::Slider::new(mm, 0.0..=CONNECT_BAR_MM)
                                    .show_value(false)
                                    .step_by(0.1)
                                    .clamping(egui::SliderClamping::Never),
                            )
                            .labelled_by(lid)
                            .on_hover_text(tr(
                                "Sew across gaps up to this long with running stitches instead of cutting the thread, between objects or the parts of one. These stitches show: they light up on the canvas as you drag. (Travel that's out of sight, under a fill or what's sewn on top, is made anyway.)",
                            ));
                        bar.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Slider, true, tr("Connect gaps"))
                        });
                        let field = ui.add(crate::units::drag_mm(mm, 0.0..=CONNECT_MOST_MM, 0.1));
                        peek |= [&bar, &field]
                            .iter()
                            .any(|r| r.hovered() || r.dragged() || r.changed());
                    });
                    fm.wide(|ui| {
                        caption(ui, crate::dock::connect_note(d.opt.connect_mm, cuts, bridged));
                    });
                    // Blend: further across, where the thread is near in
                    // color to what it crosses (lit up likewise).
                    fm.row(tr("Blend"), |ui, lid| {
                        let mm = &mut d.blend_mm;
                        let bar = ui
                            .add(
                                egui::Slider::new(mm, 0.0..=zigzag::document::BLEND_MM_MOST)
                                    .show_value(false)
                                    .step_by(0.5),
                            )
                            .labelled_by(lid)
                            .on_hover_text(tr(
                                "Sew across gaps up to this long where the thread is close in color to what it crosses: the same thread, a lighter or darker one, or cloth of its own color. The plainer it would show, the less far it goes (light red on red a bit over half this; white on black not at all). Judged against Preview on for bare cloth, so set that to the cloth's color.",
                            ));
                        bar.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Slider, true, tr("Blend gaps"))
                        });
                        let field = ui.add(crate::units::drag_mm(
                            mm,
                            0.0..=zigzag::document::BLEND_MM_MOST,
                            0.1,
                        ));
                        peek |= [&bar, &field]
                            .iter()
                            .any(|r| r.hovered() || r.dragged() || r.changed());
                    });
                    if d.blend_mm > 0.0 {
                        fm.wide(|ui| {
                            caption(
                                ui,
                                match blended {
                                    0 => tr("No gaps where the thread blends in").to_string(),
                                    n => trn!(
                                        "{n} more cut saved where the thread blends in",
                                        "{n} more cuts saved where the thread blends in",
                                        n = n
                                    ),
                                },
                            );
                        });
                    }
                    fm.row(tr("Order"), |ui, _| {
                        ui.checkbox(&mut d.opt.group, tr("Sew each thread together"))
                            .on_hover_text(tr(
                                "Reorder the layers so each thread sews in as few goes as the layering allows (Group Colors)",
                            ));
                    });
                    fm.row(tr("Unite"), |ui, _| {
                        let choice = d.opt.unite;
                        ui.scope(|ui| {
                            crate::theme::segmented(
                                ui,
                                "simplify-design-unite",
                                &mut d.opt.unite,
                                &[
                                    (Unite::Off, tr("Off")),
                                    (Unite::Similar, tr("Similar Layers")),
                                    (Unite::All, tr("All That Touch")),
                                ],
                            );
                        })
                        .response
                        .on_hover_text(match choice {
                            Unite::Off => tr("Every layer stays a layer."),
                            Unite::Similar => {
                                tr("Layers in one thread that touch and are sewn the same way (fill with fill, satin with satin) become one shape. A satin on a fill stays.")
                            }
                            Unite::All => {
                                tr("Layers in one thread that touch become one shape, whatever they're sewn as: the fewest stitches, and detail in the same thread goes.")
                            }
                        });
                    });
                });
                ui.add_space(space::S);
                ui.separator();
                ui.add_space(space::XS);
                figures_table(ui, &d.before, &now);
                ui.add_space(space::S);
                ui.separator();
                dialog::buttons(ui, |ui| {
                    ok = dialog::primary(ui, tr("OK"), true).clicked()
                        || ui.input(|i| i.key_pressed(Key::Enter));
                    cancel = dialog::secondary(ui, tr("Cancel")).clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape));
                    reset = dialog::apart(ui, |ui| {
                        dialog::secondary(ui, tr("Reset"))
                            .on_hover_text(tr("Back to the design as it was"))
                            .clicked()
                    });
                });
            },
        );
        if peek {
            self.bridges_peek =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(6));
            ctx.request_repaint();
        }
        if reset {
            d.opt = SimplifyDesign {
                connect_mm: d.base.settings.connect_mm,
                ..SimplifyDesign::default()
            };
            d.blend_mm = d.base.settings.blend_mm;
        }
        if d.shown != Some((d.opt, d.blend_mm)) {
            let mut doc = d.base.clone();
            match doc.simplify_design(&d.opt) {
                Ok(report) => {
                    // (Connect as the bar has it, lower than it was too:
                    // simplifying alone only raises it. And Blend.)
                    doc.settings.connect_mm = d.opt.connect_mm.clamp(0.0, CONNECT_MOST_MM);
                    doc.settings.blend_mm =
                        d.blend_mm.clamp(0.0, zigzag::document::BLEND_MM_MOST);
                    d.report = report;
                    self.doc = doc;
                }
                Err(e) => {
                    self.doc = d.base.clone();
                    d.report = SimplifyReport::default();
                    self.status = tr!("Couldn't simplify: {error}", error = format!("{e:#}"));
                }
            }
            self.dirty = true;
            d.shown = Some((d.opt, d.blend_mm));
        }
        if ok {
            let (now, was) = (&self.doc.settings, &d.base.settings);
            let changed = d.report.changed()
                || now.connect_mm != was.connect_mm
                || now.blend_mm != was.blend_mm;
            let after = std::mem::replace(&mut self.doc, d.base.clone());
            if changed {
                let _ = self.structural(|doc| {
                    *doc = after;
                    Ok(())
                });
                self.replan();
                self.status = simplified(&d.before, &Figures::of(&self.design), &d.report);
            }
            self.restore_selection(&d.selected);
            self.dirty = true;
        } else if cancel {
            self.doc = d.base;
            self.restore_selection(&d.selected);
            self.dirty = true;
        } else {
            self.layout.design_dialog = Some(d);
        }
    }
}

/// What simplifying came to, in a line.
fn simplified(before: &Figures, after: &Figures, report: &SimplifyReport) -> String {
    let mut parts = Vec::new();
    let (a, b) = (before, after);
    if a.threads != b.threads {
        parts.push(tr!(
            "threads {before} to {after}",
            before = fmt_int(a.threads),
            after = fmt_int(b.threads)
        ));
    }
    if a.changes != b.changes {
        parts.push(tr!(
            "thread changes {before} to {after}",
            before = fmt_int(a.changes),
            after = fmt_int(b.changes)
        ));
    }
    if a.trims != b.trims {
        parts.push(tr!(
            "trims {before} to {after}",
            before = fmt_int(a.trims),
            after = fmt_int(b.trims)
        ));
    }
    if a.stitches != b.stitches {
        parts.push(tr!(
            "stitches {before} to {after}",
            before = fmt_int(a.stitches),
            after = fmt_int(b.stitches)
        ));
    }
    if report.removed > 0 {
        parts.push(trn!(
            "{n} small layer taken out",
            "{n} small layers taken out",
            n = report.removed
        ));
    }
    if report.united > 0 {
        parts.push(trn!(
            "{n} layer united with the one beside",
            "{n} layers united with the one beside",
            n = report.united
        ));
    }
    if parts.is_empty() {
        tr("Simplified: the same to sew as before.").into()
    } else {
        tr!("Simplified: {list}.", list = parts.join(", "))
    }
}

/// Before and after, a row for each thing a design costs to sew.
fn figures_table(ui: &mut egui::Ui, before: &Figures, now: &Figures) {
    let p = pal_ui(ui);
    egui::Grid::new("simplify-design-figures")
        .num_columns(4)
        .spacing([space::M, space::XS])
        .min_col_width(crate::theme::LABEL_W)
        .show(ui, |ui| {
            let head = |ui: &mut egui::Ui, t: &str| {
                ui.label(egui::RichText::new(t).size(11.0).color(p.tertiary));
            };
            head(ui, "");
            head(ui, tr("Now"));
            head(ui, tr("Simplified"));
            ui.end_row();
            let rows: [(&str, usize, usize, bool); 5] = [
                (tr("Threads"), before.threads, now.threads, false),
                (tr("Thread changes"), before.changes, now.changes, false),
                (tr("Trims"), before.trims, now.trims, false),
                (tr("Stitches"), before.stitches, now.stitches, false),
                (tr("Sewing time"), before.minutes, now.minutes, true),
            ];
            for (what, a, b, minutes) in rows {
                let shown = |v: usize| {
                    if minutes {
                        tr!("{n} min", n = fmt_int(v))
                    } else {
                        fmt_int(v).to_string()
                    }
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(what).color(p.secondary));
                });
                ui.label(shown(a));
                let text = egui::RichText::new(shown(b));
                // Fewer is the point: lit when it is, plain when it isn't.
                ui.label(if b < a {
                    text.color(p.accent).strong()
                } else {
                    text
                })
                .widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Label,
                        true,
                        tr!("{what}: {before} to {after}", what = what, before = shown(a), after = shown(b)),
                    )
                });
                ui.end_row();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Action;
    use eframe::egui::Vec2;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use std::path::PathBuf;

    /// The badge, with its ring in a blue of its own and a speck added:
    /// four threads, one of them barely different from another.
    fn studio() -> Harness<'static, Studio> {
        let badge = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/badge.svg");
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1500.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(Some(badge), None),
            );
        h.run_steps(4);
        let ring = h.state().names.iter().position(|n| n == "ring").unwrap();
        h.state_mut()
            .structural(|d| {
                d.shapes[ring].color = [50, 76, 96];
                let speck = [
                    zigzag::geom::P::new(-200.0, -200.0),
                    zigzag::geom::P::new(-195.0, -200.0),
                    zigzag::geom::P::new(-195.0, -195.0),
                ];
                d.add_drawing(&speck, true, [0, 150, 0], zigzag::params::Kind::Fill)?;
                Ok(())
            })
            .unwrap();
        h.run_steps(4);
        h
    }

    #[test]
    fn simplify_design_previews_then_keeps_or_puts_back() {
        let mut h = studio();
        let before = Figures::of(&h.state().design);
        assert_eq!(before.threads, 5);
        let shapes = h.state().doc.shapes.len();
        h.state_mut().run_action(Action::SimplifyDesign);
        h.run_steps(3);
        assert!(h.state().previewing());
        assert!(h.query_by_label("Simplify Design").is_some());
        // Down to three threads, without the speck: on the canvas at once.
        {
            let d = h.state_mut().layout.design_dialog.as_mut().unwrap();
            d.opt.threads = Some(3);
            d.opt.min_size_mm = 1.0;
        }
        h.run_steps(4);
        let d = h.state().layout.design_dialog.clone().unwrap();
        assert_eq!(d.report().threads, (5, 3));
        assert_eq!(d.report().removed, 1);
        assert_eq!(h.state().doc.shapes.len(), shapes - 1);
        assert!(h.query_by_label("Threads: 5 to 3").is_some());
        let undo = h.state().undo.len();
        // Cancel: the design as it was.
        h.get_by_label("Cancel").click();
        h.run_steps(4);
        assert!(h.state().layout.design_dialog.is_none());
        assert_eq!(h.state().doc.shapes.len(), shapes);
        assert_eq!(Figures::of(&h.state().design), before);
        assert_eq!(h.state().undo.len(), undo);
        // Again, and OK: kept, as one step to undo.
        h.state_mut().run_action(Action::SimplifyDesign);
        h.run_steps(3);
        {
            let d = h.state_mut().layout.design_dialog.as_mut().unwrap();
            d.opt.threads = Some(3);
            d.opt.min_size_mm = 1.0;
        }
        h.run_steps(4);
        h.get_by_label("OK").click();
        h.run_steps(4);
        assert!(h.state().layout.design_dialog.is_none());
        let after = Figures::of(&h.state().design);
        assert_eq!(after.threads, 3);
        assert!(after.changes < before.changes, "{after:?} {before:?}");
        assert_eq!(h.state().undo.len(), undo + 1);
        let said = h.state().status.clone();
        assert!(said.starts_with("Simplified: threads 5 to 3"), "{said}");
        assert!(said.ends_with("1 small layer taken out."), "{said}");
        h.state_mut().run_action(Action::Undo);
        h.run_steps(4);
        assert_eq!(h.state().doc.shapes.len(), shapes);
        assert_eq!(Figures::of(&h.state().design).threads, 5);
    }

    #[test]
    fn connect_and_blend_are_set_here_with_the_cuts_they_save() {
        use eframe::egui::Pos2;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1500.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        // One object in two squares 3 mm apart, on bare cloth: a cut.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20"><path id="pair" d="M2,2H12V12H2Z M15,2H25V12H15Z" fill="#203040"/></svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "pair", None).unwrap();
        h.state_mut().set_document(doc);
        h.run_steps(3);
        assert_eq!(h.state().design.trim_count(), 1);
        // Not in the Document panel: in this window, with what they save.
        assert!(h.query_by_label("Connect gaps").is_none());
        assert!(h.query_by_label("Blend gaps").is_none());
        h.state_mut().run_action(Action::SimplifyDesign);
        h.run_steps(3);
        assert!(
            h.query_by_label("1 cut: drag to sew across the short ones")
                .is_some()
        );
        assert!(h.query_by_label("Blend gaps").is_some());
        // The bar in hand: what it sews is lit up on the canvas.
        assert!(h.state().bridges_peek.is_none());
        h.get_by_label("Connect gaps").hover();
        h.run_steps(2);
        assert!(h.state().bridges_peek.is_some());
        // Dragged to its far end (20 mm): sewn across, and counted.
        let bar = h.get_by_label("Connect gaps").rect();
        let (from, to) = (
            Pos2::new(bar.left() + 2.0, bar.center().y),
            Pos2::new(bar.right() - 1.0, bar.center().y),
        );
        h.hover_at(from);
        h.run_steps(1);
        h.drag_at(from);
        h.run_steps(1);
        for k in 1..=5 {
            h.hover_at(from + (to - from) * (k as f32 / 5.0));
            h.run_steps(1);
        }
        h.drop_at(to);
        h.run_steps(3);
        h.state_mut().plan_now();
        h.run_steps(1);
        assert!(h.state().doc.settings.connect_mm > 15.0);
        assert_eq!(h.state().design.trim_count(), 0);
        assert_eq!(h.state().design.bridges.len(), 1);
        assert!(h.query_by_label("1 cut down to 0").is_some());
        // Blend too, and OK keeps both: in the file, as one step to undo.
        h.state_mut().layout.design_dialog.as_mut().unwrap().blend_mm = 5.0;
        h.run_steps(3);
        let undo = h.state().undo.len();
        h.get_by_label("OK").click();
        h.run_steps(4);
        assert!(h.state().layout.design_dialog.is_none());
        assert!(h.state().doc.settings.connect_mm > 15.0);
        assert_eq!(h.state().doc.settings.blend_mm, 5.0);
        assert_eq!(h.state().undo.len(), undo + 1);
        let svg = h.state().doc.to_svg().unwrap();
        assert!(svg.contains("connect=") && svg.contains("blend=5"), "{svg}");
        // It opens on what the design has, and takes it down again (the
        // only place it's set): the cut is back.
        h.state_mut().run_action(Action::SimplifyDesign);
        h.run_steps(3);
        {
            let d = h.state_mut().layout.design_dialog.as_mut().unwrap();
            assert!(d.opt.connect_mm > 15.0 && d.blend_mm == 5.0);
            d.opt.connect_mm = 0.0;
            d.blend_mm = 0.0;
        }
        h.run_steps(3);
        h.get_by_label("OK").click();
        h.run_steps(4);
        h.state_mut().plan_now();
        h.run_steps(1);
        assert_eq!(h.state().doc.settings.connect_mm, 0.0);
        assert_eq!(h.state().doc.settings.blend_mm, 0.0);
        assert_eq!(h.state().design.trim_count(), 1);
        // Undo: sewn across again.
        h.state_mut().run_action(Action::Undo);
        h.run_steps(4);
        assert!(h.state().doc.settings.connect_mm > 15.0);
    }
}
