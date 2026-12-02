//! Thread palettes: the Brother and Janome charts, and palettes of your own
//! (remembered between launches). The thread color picker and the Threads
//! panel pick from whichever palette is chosen.

use crate::app::Studio;
use crate::icons::{self, Icon};
use crate::theme::pal_ui;
use crate::threads::{Brand, chart, nearest, swatch};
use eframe::egui::{self, Rect, Sense, Stroke, Vec2};
use std::path::PathBuf;
use zigzag::{i18n::tr, tr, trn};

/// Where swatches come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Chart(Brand),
    /// One of your palettes (index into `Palettes::mine`).
    Mine(usize),
}

impl Default for Source {
    fn default() -> Self {
        Source::Chart(Brand::Brother)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UserPalette {
    pub name: String,
    pub colors: Vec<[u8; 3]>,
}

#[derive(Clone, Debug, Default)]
pub struct Palettes {
    pub mine: Vec<UserPalette>,
    pub source: Source,
    /// The palette name being edited (Rename).
    pub renaming: Option<String>,
    /// The picker's Custom Color section is open.
    pub custom_open: bool,
    /// The makers' charts in their catalog numbers' order (the palette
    /// menu's Sort by Number), not by color. Your own palettes keep yours.
    pub charts_by_number: bool,
    path: Option<PathBuf>,
    /// A maker's chart as last shown (its brand and order): sorted and
    /// named once, not each frame the picker's open.
    #[allow(clippy::type_complexity)]
    chart_shown: std::cell::RefCell<Option<((Brand, bool), Vec<([u8; 3], String)>)>>,
}

/// A color's place in a rainbow: by hue, red round to violet; greys and
/// near-greys after them, light to dark.
fn rainbow_key(c: [u8; 3]) -> (u8, i32) {
    let [r, g, b] = c.map(|v| v as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let chroma = max - min;
    if chroma < 0.12 {
        return (1, -((max + min) * 500.0) as i32);
    }
    let h = if max == r {
        ((g - b) / chroma).rem_euclid(6.0)
    } else if max == g {
        (b - r) / chroma + 2.0
    } else {
        (r - g) / chroma + 4.0
    };
    (0, (h * 1000.0) as i32 * 10 + ((1.0 - max) * 9.0) as i32)
}

/// The most height the swatches take before they scroll.
const SWATCHES_H: f32 = 320.0;

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = |k: usize| u8::from_str_radix(&h[k..k + 2], 16).ok();
    Some([v(0)?, v(2)?, v(4)?])
}

impl Palettes {
    /// Your palettes from last time; saved from now on.
    pub fn load() -> Palettes {
        Self::load_from(crate::dock::config_file("palettes.json"))
    }

    fn load_from(path: Option<PathBuf>) -> Palettes {
        let mut p = Palettes {
            path: path.clone(),
            ..Default::default()
        };
        let Some(v) = path
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        else {
            return p;
        };
        p.set_from_json(&v);
        p
    }

    /// Your palettes as kept (`{"palettes": [...]}`); synced as they are.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "palettes": self.mine.iter().map(|p| serde_json::json!({
                "name": p.name,
                "colors": p.colors.iter().map(|&c| hex(c)).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "charts_by_number": self.charts_by_number,
        })
    }

    /// Your palettes, from what `to_json` wrote (another computer's).
    pub fn set_from_json(&mut self, v: &serde_json::Value) {
        // The palette shown stays the one shown, by its name, wherever
        // it is in the new list (and a rename under way is of that one).
        let shown = match self.source {
            Source::Mine(k) => Some(self.mine.get(k).map(|p| p.name.clone())),
            _ => None,
        };
        self.charts_by_number = v["charts_by_number"].as_bool().unwrap_or(false);
        self.mine.clear();
        for e in v["palettes"].as_array().into_iter().flatten() {
            self.mine.push(UserPalette {
                name: e["name"].as_str().unwrap_or("Palette").to_string(),
                colors: e["colors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c.as_str().and_then(parse_hex))
                    .collect(),
            });
        }
        if let Some(name) = shown {
            match name.and_then(|n| self.mine.iter().position(|p| p.name == n)) {
                Some(k) => self.source = Source::Mine(k),
                None => {
                    self.source = Source::default();
                    self.renaming = None;
                }
            }
        }
    }

    pub fn save(&self) {
        crate::sync::touched();
        let Some(path) = &self.path else { return };
        let v = self.to_json();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = zigzag::safe_write::write(path, serde_json::to_string_pretty(&v).unwrap_or_default().as_bytes());
    }

    pub fn name(&self, s: Source) -> String {
        match s {
            // (Every thread in the maker's chart, not a kit's.)
            Source::Chart(b) => tr!("All {brand} Colors", brand = b.chart_name()),
            Source::Mine(k) => self.mine.get(k).map(|p| p.name.clone()).unwrap_or_default(),
        }
    }

    /// The colors of a palette, each with a name to show.
    pub fn colors(&self, s: Source, naming: Brand) -> Vec<([u8; 3], String)> {
        match s {
            Source::Chart(b) => {
                let key = (b, self.charts_by_number);
                if let Some((k, v)) = &*self.chart_shown.borrow()
                    && *k == key
                {
                    return v.clone();
                }
                // (By color, as a rainbow; or as the maker numbers them.)
                let mut threads = chart(b);
                if !self.charts_by_number {
                    threads.sort_by_cached_key(|t| rainbow_key(t.0));
                } else {
                    // (Those with a catalog number by it; any without, after.)
                    threads.sort_by_key(|t| (t.2.is_none(), t.2));
                }
                let v: Vec<([u8; 3], String)> = threads
                .into_iter()
                .map(|(c, n, k)| {
                    (
                        c,
                        match k {
                            Some(k) => format!("{n} ({k})"),
                            None => n.to_string(),
                        },
                    )
                })
                .collect();
                *self.chart_shown.borrow_mut() = Some((key, v.clone()));
                v
            }
            Source::Mine(k) => self
                .mine
                .get(k)
                .map(|p| {
                    p.colors
                        .iter()
                        .map(|&c| {
                            // A real thread (from a kit, or added from a
                            // chart) by its own name and number.
                            let brother = crate::threads::brother_exact(c)
                                .map(|(n, k)| crate::threads::label(n, Some(k)));
                            let chart = || {
                                [naming, Brand::Brother, Brand::Janome, Brand::Madeira]
                                    .into_iter()
                                    .map(|b| nearest(b, c))
                                    .find(|t| t.0 == c)
                                    .map(|(_, n, k)| crate::threads::label(n, k))
                            };
                            let name = match brother {
                                Some(b) if naming == Brand::Brother => b,
                                b => chart().or(b).unwrap_or_else(|| {
                                    tr!("{hex} · near {name}", hex = hex(c), name = nearest(naming, c).1)
                                }),
                            };
                            (c, name)
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// A new palette (named "Palette N", in the language in use, unless
    /// `name` is given). Returns it.
    pub fn create(&mut self, name: Option<String>, colors: Vec<[u8; 3]>) -> Source {
        let name = name.unwrap_or_else(|| {
            let mut n = self.mine.len() + 1;
            while self.mine.iter().any(|p| p.name == tr!("Palette {n}", n = n)) {
                n += 1;
            }
            tr!("Palette {n}", n = n)
        });
        let mut colors = colors;
        colors.dedup();
        let mut seen = Vec::new();
        colors.retain(|c| {
            let new = !seen.contains(c);
            seen.push(*c);
            new
        });
        self.mine.push(UserPalette { name, colors });
        self.source = Source::Mine(self.mine.len() - 1);
        self.save();
        self.source
    }

    pub fn add(&mut self, k: usize, c: [u8; 3]) {
        if let Some(p) = self.mine.get_mut(k)
            && !p.colors.contains(&c)
        {
            p.colors.push(c);
            self.save();
        }
    }

    pub fn remove(&mut self, k: usize, c: [u8; 3]) {
        if let Some(p) = self.mine.get_mut(k) {
            p.colors.retain(|x| *x != c);
            self.save();
        }
    }

    pub fn delete(&mut self, k: usize) {
        if k < self.mine.len() {
            self.mine.remove(k);
            self.source = match self.source {
                Source::Mine(j) if j == k => Source::default(),
                Source::Mine(j) if j > k => Source::Mine(j - 1),
                s => s,
            };
            self.save();
        }
    }
}

impl Studio {
    /// The palette chooser and its swatches. `current` is the selection's
    /// thread (highlighted, and what "+" adds). Returns a clicked color.
    pub fn palette_section(
        &mut self,
        ui: &mut egui::Ui,
        current: Option<[u8; 3]>,
        id: &str,
    ) -> Option<[u8; 3]> {
        use crate::theme::space;
        let p = pal_ui(ui);
        let src = self.palettes.source;
        let mut picked = None;
        ui.horizontal(|ui| {
            // The chooser fills the row, less the menu button.
            let field_w = ui.available_width() - 22.0 - ui.spacing().item_spacing.x;
            if let Some(name) = &mut self.palettes.renaming {
                let r = ui.add(egui::TextEdit::singleline(name).desired_width(field_w));
                // (Asked for only while it hasn't got it and didn't just give
                // it up: asked for every frame, it never loses it, and the
                // name is never taken.)
                if !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.palettes.renaming = None;
                } else if r.lost_focus() {
                    let name = self.palettes.renaming.take().unwrap_or_default();
                    if let Source::Mine(k) = src
                        && !name.trim().is_empty()
                        && let Some(p) = self.palettes.mine.get_mut(k)
                    {
                        p.name = name.trim().to_string();
                        self.palettes.save();
                    }
                }
            } else {
                let mut choice = src;
                egui::ComboBox::from_id_salt(format!("{id}-palette"))
                    .selected_text(self.palettes.name(src))
                    .width(field_w)
                    .show_ui(ui, |ui| {
                        for b in Brand::ALL {
                            let s = Source::Chart(b);
                            ui.selectable_value(&mut choice, s, self.palettes.name(s));
                        }
                        if !self.palettes.mine.is_empty() {
                            ui.separator();
                        }
                        for k in 0..self.palettes.mine.len() {
                            let s = Source::Mine(k);
                            ui.selectable_value(&mut choice, s, self.palettes.name(s));
                        }
                    })
                    .response
                    .widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Palette"))
                    });
                if choice != src {
                    self.palettes.source = choice;
                    if let Source::Chart(b) = choice {
                        self.set_thread_chart(b);
                    }
                }
            }
            // The palette menu.
            let (r, resp) = ui.allocate_exact_size(Vec2::new(22.0, 20.0), Sense::click());
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Palette menu"))
            });
            if resp.hovered() {
                ui.painter().rect_filled(r, 4.0, p.hover);
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(r.center(), Vec2::splat(11.0)),
                Icon::Menu,
                p.secondary,
            );
            egui::Popup::menu(&resp).show(|ui| {
                ui.set_min_width(200.0);
                if ui.button(tr("New Palette")).clicked() {
                    self.palettes.create(None, Vec::new());
                    self.palettes.renaming = Some(self.palettes.name(self.palettes.source));
                }
                ui.menu_button(tr("New Palette from Thread Kit"), |ui| {
                    ui.set_min_width(220.0);
                    for (bi, brand) in crate::kits::brands().into_iter().enumerate() {
                        if bi > 0 {
                            ui.separator();
                        }
                        // (A kit's name and line are translated here, where
                        // they're shown: the kits are found by name.)
                        for kit in crate::kits::KITS.iter().filter(|k| k.brand == brand) {
                            if ui
                                .button(tr(kit.name))
                                .on_hover_text(trn!(
                                    "{about} ({n} thread)",
                                    "{about} ({n} threads)",
                                    n = kit.numbers.len(),
                                    about = tr(kit.about)
                                ))
                                .clicked()
                            {
                                self.palettes
                                    .create(Some(tr(kit.name).to_string()), kit.colors());
                                // Name threads after the kit's brand.
                                self.set_thread_chart(kit.brand);
                                ui.close();
                            }
                        }
                    }
                    // A maker whose kits we don't know: its whole chart.
                    ui.separator();
                    let janome = tr!("All {brand} Colors", brand = "Janome");
                    if ui
                        .button(&janome)
                        .on_hover_text(trn!(
                            "Every color in the {brand} chart ({n} thread)",
                            "Every color in the {brand} chart ({n} threads)",
                            n = chart(Brand::Janome).len(),
                            brand = "Janome"
                        ))
                        .clicked()
                    {
                        let colors = chart(Brand::Janome).into_iter().map(|t| t.0).collect();
                        self.palettes.create(Some(janome), colors);
                        self.set_thread_chart(Brand::Janome);
                        ui.close();
                    }
                });
                if ui.button(tr("New Palette from This Design")).clicked() {
                    let colors = self.design_threads().into_iter().map(|t| t.0).collect();
                    let name = if self.doc.name.is_empty() {
                        None
                    } else {
                        Some(self.doc.name.clone())
                    };
                    self.palettes.create(name, colors);
                }
                // A maker's chart: by color (a rainbow), or by its numbers.
                if matches!(src, Source::Chart(_)) {
                    ui.separator();
                    if crate::dock::menu_toggle(ui, &mut self.palettes.charts_by_number, tr("Sort by Number"))
                        .on_hover_text(tr(
                            "In the maker's catalog numbers' order, as on its printed chart. Off: by color, as a rainbow.",
                        ))
                        .clicked()
                    {
                        self.palettes.save();
                        ui.close();
                    }
                }
                if let Source::Mine(k) = src {
                    ui.separator();
                    if ui.button(tr("Rename Palette")).clicked() {
                        self.palettes.renaming = Some(self.palettes.name(src));
                    }
                    if ui.button(tr("Delete Palette")).clicked() {
                        self.palettes.delete(k);
                    }
                }
            });
        });

        let colors = self.palettes.colors(src, self.view_tools.brand);
        let mine: Vec<(usize, String)> = self
            .palettes
            .mine
            .iter()
            .enumerate()
            .map(|(k, p)| (k, p.name.clone()))
            .collect();
        let mut add: Option<(usize, [u8; 3])> = None;
        let mut remove: Option<(usize, [u8; 3])> = None;
        // Swatches in even columns that fill the width exactly.
        let gap = space::XS;
        let w = ui.available_width();
        let cols = ((w + gap) / (20.0 + gap)).floor().max(1.0);
        let size = ((w - (cols - 1.0) * gap) / cols).floor();
        let cols = cols as usize;
        let mut tiles: Vec<Option<&([u8; 3], String)>> = colors.iter().map(Some).collect();
        if matches!(src, Source::Mine(_)) {
            tiles.push(None); // the + tile
        }
        // As many rows as fit a set height, the rest scrolled to: a whole
        // chart (Madeira's 425) mustn't take the window down the screen.
        // (Only the rows in view are drawn: a chart's are many.)
        let rows: Vec<_> = tiles.chunks(cols).collect();
        // (Rows a gap apart, as `show_rows` measures them.)
        let spacing = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = gap;
        egui::ScrollArea::vertical()
            .id_salt("palette-swatches")
            .max_height(SWATCHES_H)
            .auto_shrink([false, true])
            .show_rows(ui, size, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            for &row in &rows[range] {
                ui.horizontal(|ui| {
                    for tile in row {
                        match tile {
                            Some((c, name)) => {
                                let r = swatch(ui, *c, size, current == Some(*c));
                                r.widget_info(|| {
                                    egui::WidgetInfo::labeled(egui::Role::Button, true, name)
                                });
                                let r = r.on_hover_text(name);
                                if r.clicked() {
                                    picked = Some(*c);
                                }
                                r.context_menu(|ui| {
                                    if let Source::Mine(k) = src
                                        && ui.button(tr("Remove from Palette")).clicked()
                                    {
                                        remove = Some((k, *c));
                                        ui.close();
                                    }
                                    for (k, pname) in &mine {
                                        if src != Source::Mine(*k)
                                            && ui.button(tr!("Add to {name}", name = pname)).clicked()
                                        {
                                            add = Some((*k, *c));
                                            ui.close();
                                        }
                                    }
                                });
                            }
                            None => {
                                // Your palettes: "+" adds the current thread.
                                let Source::Mine(k) = src else { continue };
                                let (r, resp) =
                                    ui.allocate_exact_size(Vec2::splat(size), Sense::click());
                                resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        current.is_some(),
                                        tr("Add Color"),
                                    )
                                });
                                let c = if current.is_some() {
                                    p.secondary
                                } else {
                                    p.tertiary
                                };
                                ui.painter().rect_stroke(
                                    r,
                                    3.0,
                                    Stroke::new(1.0, c),
                                    egui::StrokeKind::Inside,
                                );
                                icons::paint(ui.painter(), r.shrink(size * 0.28), Icon::Plus, c);
                                let resp = resp
                                    .on_hover_text(tr("Add the selection's thread to this palette"));
                                if resp.clicked()
                                    && let Some(cur) = current
                                {
                                    add = Some((k, cur));
                                }
                            }
                        }
                    }
                });
            }
        });
        ui.spacing_mut().item_spacing.y = spacing;
        if colors.is_empty() && matches!(src, Source::Mine(_)) {
            crate::theme::caption(
                ui,
                tr("Empty. Select an object and click + to add its thread."),
            );
        }
        if let Some((k, c)) = add {
            self.palettes.add(k, c);
        }
        if let Some((k, c)) = remove {
            self.palettes.remove(k, c);
        }
        picked
    }
}

#[cfg(test)]
mod tests {
    /// A maker's chart runs as a rainbow (greys last, light to dark), or by
    /// its catalog numbers; your own palette keeps your order.
    #[test]
    fn charts_run_by_color_or_by_number() {
        let mut p = Palettes::default();
        let hue = |c: [u8; 3]| rainbow_key(c);
        let by_color = p.colors(Source::Chart(Brand::Brother), Brand::Brother);
        let keys: Vec<_> = by_color.iter().map(|t| hue(t.0)).collect();
        assert!(keys.windows(2).all(|w| w[0] <= w[1]), "a rainbow");
        assert_eq!(by_color.last().map(|t| t.0), Some([0, 0, 0]), "black last");
        p.charts_by_number = true;
        let by_number = p.colors(Source::Chart(Brand::Brother), Brand::Brother);
        assert!(by_number[0].1.ends_with("(001)"), "{}", by_number[0].1);
        assert_eq!(by_number.len(), by_color.len());
        p.create(Some("Mine".into()), vec![[0, 0, 0], [255, 0, 0], [0, 0, 255]]);
        let mine: Vec<_> = p.colors(p.source, Brand::Brother).iter().map(|t| t.0).collect();
        assert_eq!(mine, [[0, 0, 0], [255, 0, 0], [0, 0, 255]], "as arranged");
    }

    use super::*;

    #[test]
    fn palettes_from_another_computer_keep_the_one_shown_by_name() {
        let mut p = Palettes::default();
        for name in ["A", "B", "C"] {
            p.mine.push(UserPalette {
                name: name.into(),
                colors: vec![],
            });
        }
        p.source = Source::Mine(2);
        p.renaming = Some("C".into());
        // Fewer, in another order: still showing C, wherever it is now.
        p.set_from_json(&serde_json::json!({ "palettes": [
            { "name": "C", "colors": [] }, { "name": "A", "colors": [] },
        ] }));
        assert_eq!(p.source, Source::Mine(0));
        assert!(p.renaming.is_some());
        // Gone: back to the chart, and nothing being renamed.
        p.set_from_json(&serde_json::json!({ "palettes": [{ "name": "A", "colors": [] }] }));
        assert_eq!(p.source, Source::default());
        assert!(p.renaming.is_none());
    }

    #[test]
    fn palettes_are_remembered() {
        let file =
            std::env::temp_dir().join(format!("zigzag-palettes-{}.json", std::process::id()));
        let mut p = Palettes::load_from(Some(file.clone()));
        assert!(p.mine.is_empty());
        let s = p.create(Some("Camp".into()), vec![[1, 2, 3], [1, 2, 3], [9, 9, 9]]);
        assert_eq!(s, Source::Mine(0));
        assert_eq!(p.mine[0].colors.len(), 2, "no duplicates");
        p.add(0, [255, 0, 0]);
        p.remove(0, [1, 2, 3]);
        let q = Palettes::load_from(Some(file.clone()));
        assert_eq!(q.mine[0].name, "Camp");
        assert_eq!(q.mine[0].colors, vec![[9, 9, 9], [255, 0, 0]]);
        p.delete(0);
        assert_eq!(p.source, Source::default());
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn hex_parses() {
        assert_eq!(parse_hex("#2F4858"), Some([0x2f, 0x48, 0x58]));
        assert_eq!(parse_hex("2f4858"), Some([0x2f, 0x48, 0x58]));
        assert_eq!(parse_hex("#2f48"), None);
    }
}
