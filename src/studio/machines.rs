//! Machines: the ones ZigZag comes with and the ones you add (remembered
//! between launches), and the Document panel's Machine rows. Choosing one
//! copies its settings into the document and makes it the machine new
//! documents start with.

use crate::app::{HOOPS, Studio, standard_hoop};
use crate::theme::Form;
use eframe::egui;
use std::path::PathBuf;
use zigzag::document::{DEFAULT_MIN_STITCH_MM, Document, Settings};
use zigzag::formats::{Lock, LockStyle};
use zigzag::machine::profile::{self, Profile};
use zigzag::{i18n::tr, tr};

#[derive(Clone, Debug, Default)]
pub struct Machines {
    /// Machines you've made, or changed from one of ZigZag's: yours.
    pub mine: Vec<Profile>,
    /// ZigZag's machines that you have (their ids, as added): yours too,
    /// as they come (see [`Machines::yours`]).
    pub added: Vec<String>,
    /// The app's machine (an id), if any: every tab's, and new documents'
    /// (see `Studio::follow_app_machine`).
    pub current: Option<String>,
    /// The machine ZigZag starts on (an id), chosen in Settings ›
    /// Machines; none for Automatic (see [`Machines::default_machine`]).
    pub default: Option<String>,
    path: Option<PathBuf>,
}

/// The brand your own machines are listed under.
pub const YOURS: &str = "Your machines";

/// The Machine menu's width, and how far a brand's models sit in from it.
const MENU_W: f32 = 280.0;
const BRAND_INDENT: f32 = 18.0;

/// A brand in the Machine menu: an arrow (right, or down when its models
/// are showing under it) and its name. True when clicked.
fn brand_row(ui: &mut egui::Ui, brand: &str, open: bool, strong: bool) -> bool {
    use crate::icons::Icon;
    let p = crate::theme::pal_ui(ui);
    let h = ui.spacing().interact_size.y;
    let (r, resp) =
        ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), h), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, brand_shown(brand)));
    if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, p.hover);
    }
    let arrow = egui::Rect::from_center_size(
        egui::Pos2::new(r.left() + BRAND_INDENT / 2.0, r.center().y),
        egui::Vec2::splat(10.0),
    );
    crate::icons::paint(
        ui.painter(),
        arrow,
        if open { Icon::ChevronDown } else { Icon::ChevronRight },
        p.secondary,
    );
    let color = if strong {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    let font = egui::TextStyle::Button.resolve(ui.style());
    ui.painter().text(
        egui::Pos2::new(r.left() + BRAND_INDENT, r.center().y),
        egui::Align2::LEFT_CENTER,
        brand_shown(brand),
        font,
        color,
    );
    resp.clicked()
}


/// A brand as it's shown: the two ZigZag names ([`YOURS`] and "Other")
/// in the language in use, a maker's name as it is. (`brand_of` is a key
/// too, and agents see it: it stays English.)
pub fn brand_shown(brand: &str) -> &str {
    match brand {
        YOURS => tr("Your machines"),
        "Other" => tr("Other"),
        b => b,
    }
}

impl Machines {
    /// Your machines from last time; saved from now on.
    pub fn load() -> Machines {
        Self::load_from(crate::dock::config_file("machines.json"))
    }

    pub(crate) fn load_from(path: Option<PathBuf>) -> Machines {
        let mut m = Machines {
            path: path.clone(),
            ..Default::default()
        };
        let Some(v) = path
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        else {
            // Nothing kept yet (a new install): new documents start on the
            // first of ZigZag's machines, the Skitch, until another is
            // chosen.
            m.current = profile::builtin().first().map(|p| p.id.clone());
            m.added = m.current.iter().cloned().collect();
            return m;
        };
        // (One of yours can't take a built-in machine's id.)
        m.mine = profile::parse_list(&v)
            .into_iter()
            .filter(|p| profile::builtin().iter().all(|b| b.id != p.id))
            .collect();
        m.current = v["current"]
            .as_str()
            .filter(|id| m.find(id).is_some())
            .map(str::to_string);
        m.default = v["default"]
            .as_str()
            .filter(|id| m.find(id).is_some())
            .map(str::to_string);
        m.added = match v["added"].as_array() {
            Some(list) => list
                .iter()
                .filter_map(|id| id.as_str())
                .filter(|id| profile::builtin().iter().any(|b| b.id == *id))
                .map(str::to_string)
                .collect(),
            // (Kept before there was a list of yours: the machines of
            // ZigZag's it was set to start on, and was using.)
            None => [&m.default, &m.current]
                .into_iter()
                .flatten()
                .filter(|id| !m.is_mine(id))
                .cloned()
                .fold(Vec::new(), |mut v, id| {
                    if !v.contains(&id) {
                        v.push(id);
                    }
                    v
                }),
        };
        // Starting on the default, where there is one. (On Automatic, not
        // over Any machine: chosen, it was kept as no machine, and stays.)
        let any_machine = v.get("current").is_some_and(|c| c.is_null());
        if (m.default.is_some() || !any_machine)
            && let Some(d) = m.default_machine()
        {
            m.current = Some(d.to_string());
        }
        m
    }

    /// The machine ZigZag starts on: the one chosen in Settings, else (on
    /// Automatic) your machine if you've made just one, else none (it
    /// starts on the one last used).
    pub fn default_machine(&self) -> Option<&str> {
        match &self.default {
            Some(id) if self.find(id).is_some() => Some(id),
            _ => match self.yours().as_slice() {
                [only] => Some(&only.id),
                _ => None,
            },
        }
    }

    /// Your machines: ZigZag's that you have, then those you've made.
    pub fn yours(&self) -> Vec<&Profile> {
        self.added
            .iter()
            .filter_map(|id| profile::builtin().iter().find(|b| b.id == *id))
            .chain(&self.mine)
            .collect()
    }

    pub fn is_yours(&self, id: &str) -> bool {
        self.is_mine(id) || self.added.iter().any(|a| a == id)
    }

    /// Make machine `id` one of yours (one of ZigZag's, chosen or added
    /// from the catalogue). True if it wasn't.
    pub fn adopt(&mut self, id: &str) -> bool {
        if self.is_yours(id) || self.find(id).is_none() {
            return false;
        }
        self.added.push(id.to_string());
        self.save();
        true
    }

    /// Take machine `id` off your machines: one of ZigZag's goes back to
    /// the catalogue, one you made is forgotten. The app's machine, if it
    /// was this one, becomes your first.
    pub fn let_go(&mut self, id: &str) {
        self.added.retain(|a| a != id);
        if self.is_mine(id) {
            self.mine.retain(|p| p.id != id);
        }
        if self.default.as_deref() == Some(id) {
            self.default = None;
        }
        if self.current.as_deref() == Some(id) {
            self.current = self.yours().first().map(|p| p.id.clone());
        }
        self.save();
    }

    /// The model of ZigZag's that machine `p` is (or was made from), if
    /// it's one.
    pub fn model_of<'a>(&'a self, p: &'a Profile) -> Option<&'a Profile> {
        let id = p.based_on.as_deref().unwrap_or(&p.id);
        profile::builtin().iter().find(|b| b.id == id)
    }

    /// Model `id` of ZigZag's added to your machines: as it comes the
    /// first time, then (another of the same machine) yours, named with a
    /// number to tell it apart. Its id.
    pub fn add_model(&mut self, id: &str) -> Option<String> {
        // (One you've changed is still that model.)
        let have = self
            .yours()
            .iter()
            .any(|p| self.model_of(p).is_some_and(|m| m.id == id));
        if !have {
            return self.adopt(id).then(|| id.to_string());
        }
        let base = self.find(id)?.name.clone();
        let mut n = 2;
        let names: Vec<String> = self.yours().iter().map(|p| p.name.clone()).collect();
        while names.contains(&format!("{base} {n}")) {
            n += 1;
        }
        let new = self.duplicate(id)?;
        if let Some(m) = self.mine_mut(&new) {
            m.name = format!("{base} {n}");
        }
        self.save();
        Some(new)
    }

    /// One of ZigZag's machines you have, made yours to change: a copy
    /// under the same name, in its place (the app's machine and the
    /// default follow). Its id; one already yours keeps its own.
    pub fn make_own(&mut self, id: &str) -> Option<String> {
        if self.is_mine(id) {
            return Some(id.to_string());
        }
        let from = self.find(id)?.clone();
        let new = self.duplicate(id)?;
        if let Some(m) = self.mine_mut(&new) {
            m.name = from.name.clone();
        }
        self.added.retain(|a| a != id);
        for slot in [&mut self.current, &mut self.default] {
            if slot.as_deref() == Some(id) {
                *slot = Some(new.clone());
            }
        }
        self.save();
        Some(new)
    }

    /// Your machines and their hoops, as kept (synced as they are; the
    /// machine new documents start with is synced on its own).
    pub fn mine_json(&self) -> serde_json::Value {
        serde_json::json!({
            "machines": self.mine.iter().map(Profile::to_json).collect::<Vec<_>>(),
            "added": self.added,
        })
    }

    /// Your machines, from what `mine_json` wrote (another computer's).
    pub fn set_mine_json(&mut self, v: &serde_json::Value) {
        self.mine = profile::parse_list(v)
            .into_iter()
            .filter(|p| profile::builtin().iter().all(|b| b.id != p.id))
            .collect();
        if let Some(list) = v["added"].as_array() {
            self.added = list
                .iter()
                .filter_map(|id| id.as_str())
                .filter(|id| profile::builtin().iter().any(|b| b.id == *id))
                .map(str::to_string)
                .collect();
        }
        if self
            .current
            .as_deref()
            .is_some_and(|id| self.find(id).is_none())
        {
            self.current = profile::builtin().first().map(|p| p.id.clone());
        }
    }

    pub fn save(&self) {
        crate::sync::touched();
        let Some(path) = &self.path else { return };
        let v = serde_json::json!({
            "current": self.current,
            "default": self.default,
            "added": self.added,
            "machines": self.mine.iter().map(Profile::to_json).collect::<Vec<_>>(),
        });
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = zigzag::safe_write::write(path, serde_json::to_string_pretty(&v).unwrap_or_default().as_bytes());
    }

    /// Every machine: ZigZag's, then yours.
    pub fn all(&self) -> impl Iterator<Item = &Profile> {
        profile::builtin().iter().chain(&self.mine)
    }

    /// The brand a machine is listed under: yours under [`YOURS`], ZigZag's
    /// under its maker.
    pub fn brand_of(&self, p: &Profile) -> String {
        if self.is_mine(&p.id) {
            YOURS.into()
        } else if p.brand.is_empty() {
            "Other".into()
        } else {
            p.brand.clone()
        }
    }

    pub fn find(&self, id: &str) -> Option<&Profile> {
        self.all().find(|p| p.id == id)
    }

    /// The machine with this id, or (any case) this name.
    pub fn named(&self, name: &str) -> Option<&Profile> {
        let n = name.trim();
        self.find(n)
            .or_else(|| self.all().find(|p| p.name.eq_ignore_ascii_case(n)))
    }

    pub fn is_mine(&self, id: &str) -> bool {
        self.mine.iter().any(|p| p.id == id)
    }

    fn mine_mut(&mut self, id: &str) -> Option<&mut Profile> {
        self.mine.iter_mut().find(|p| p.id == id)
    }

    /// Add a machine of your own called `name`, with one hoop. Returns its
    /// id (the name's, numbered if another machine has it).
    pub fn add(&mut self, name: &str, hoop: (f64, f64)) -> String {
        let base = profile::slug(name);
        let mut id = base.clone();
        let mut n = 2;
        while self.find(&id).is_some() {
            id = format!("{base}-{n}");
            n += 1;
        }
        self.mine.push(Profile::new(id.clone(), name, hoop));
        self.save();
        id
    }

    /// [`Machines::add`] from a document: its hoop, and its shortest
    /// stitch and locks where they aren't the usual.
    pub fn add_from(&mut self, name: &str, s: &Settings) -> String {
        let id = self.add(name, s.hoop);
        if let Some(m) = self.mine_mut(&id) {
            take_stitch_rules(m, s);
        }
        self.save();
        id
    }

}

impl Machines {
    /// Put one of your machines, changed, in place of what it was (by its
    /// id). False if it isn't one of yours: ZigZag's own aren't changed.
    pub fn replace(&mut self, p: Profile) -> bool {
        match self.mine_mut(&p.id.clone()) {
            Some(m) => {
                *m = p;
                true
            }
            None => false,
        }
    }

    /// A machine of your own that starts as a copy of machine `id` (one of
    /// ZigZag's or one of yours). Its id, or `None` if there's no such
    /// machine.
    pub fn duplicate(&mut self, id: &str) -> Option<String> {
        let from = self.find(id)?.clone();
        let name = format!("{} copy", from.name);
        let new = self.add(&name, from.default_hoop);
        let based_on = from.based_on.clone().or_else(|| {
            profile::builtin().iter().any(|b| b.id == from.id).then(|| from.id.clone())
        });
        if let Some(m) = self.mine_mut(&new) {
            *m = Profile {
                id: new.clone(),
                name,
                // (Yours now: where its values came from, and whether
                // they've been sewn with, is no longer ZigZag's to say.)
                source: String::new(),
                tested: false,
                based_on,
                ..from
            };
        }
        self.save();
        Some(new)
    }
}

/// Make a document's shortest stitch and locks a machine's (none where
/// they're the usual ones).
fn take_stitch_rules(m: &mut Profile, s: &Settings) {
    m.min_stitch_mm = (s.min_stitch_mm != DEFAULT_MIN_STITCH_MM).then_some(s.min_stitch_mm);
    m.lock = (s.lock != Lock::default()).then_some(s.lock);
}

/// A hoop's name in menus: a standard hoop's, or its size.
pub(crate) fn hoop_name((w, h): (f64, f64)) -> String {
    match standard_hoop((w, h)) {
        Some(x) => x.1.to_string(),
        None => crate::units::fmt_size(w * 10.0, h * 10.0),
    }
}

/// A link the Send to Machine window sends by (Wi-Fi, a USB cable).
pub(crate) fn window_link(link: Option<&str>) -> bool {
    matches!(link, Some("brother-wlan" | "brother-usb"))
}

impl Studio {
    /// The document's machine, if this computer knows it.
    pub fn machine(&self) -> Option<&Profile> {
        self.machines.find(self.doc.settings.machine.as_deref()?)
    }

    /// Whether to offer sending the design straight to the machine (Send,
    /// in the toolbar and the File menu): when the document's machine is
    /// one ZigZag sends to (see [`Studio::direct_link`]).
    pub(crate) fn sends_direct(&self) -> bool {
        self.direct_link().is_some()
    }

    /// The file Send writes to the document's machine on its USB cable,
    /// for a machine that shows up as a drive there (a Brother or Baby
    /// Lock: link `brother-usb`, or `brother-wlan`, which has both). A
    /// USB stick is Export's.
    pub(crate) fn usb_format(&self) -> Option<&'static str> {
        if !matches!(self.direct_link(), Some("brother-usb" | "brother-wlan")) {
            return None;
        }
        let id = self
            .doc
            .settings
            .machine
            .as_deref()
            .or(self.machines.current.as_deref())?;
        self.machines
            .find(id)?
            .format
            .filter(|f| *f != "pen")
    }

    /// Send opens the Send to Machine window (Wi-Fi, a USB cable) rather
    /// than the Skitch's.
    pub(crate) fn sends_by_window(&self) -> bool {
        window_link(self.direct_link())
    }

    /// How the design goes straight to the document's machine (one of
    /// [`profile::LINKS`]), if it does. A document set up for no machine
    /// goes by the one new documents start on; with none chosen there
    /// either, there's none to send to (no Send, no machine in the status
    /// bar) until one is chosen.
    /// And the Skitch's while its window is open or a job is on it: there's
    /// a job to see through. (Sending over Wi-Fi has no job to follow, so
    /// it goes only by the machine: see [`Studio::wlan_window`].)
    pub(crate) fn direct_link(&self) -> Option<&'static str> {
        if self.machine.open || self.machine.sent.is_some() {
            return Some("skitch");
        }
        match self
            .doc
            .settings
            .machine
            .as_deref()
            .or(self.machines.current.as_deref())
        {
            None => None,
            Some(id) => self.machines.find(id).and_then(|p| p.link),
        }
    }

    /// The document's machine by name: one this computer doesn't know is
    /// named by the id the file has.
    pub fn machine_label(&self) -> Option<String> {
        let id = self.doc.settings.machine.as_deref()?;
        Some(
            self.machines
                .find(id)
                .map_or_else(|| id.to_string(), |p| p.name.clone()),
        )
    }

    /// Read your machines (remembered from now on). A new document starts
    /// set up for the one you chose last.
    pub fn load_machines(&mut self) {
        self.machines = Machines::load();
        if self.tab_is_blank() {
            self.start_on_machine();
        }
    }

    /// An empty document, set up for the machine new documents start with.
    pub(crate) fn blank_document(&self) -> Document {
        let mut d = Document::empty();
        if let Some(p) = self
            .machines
            .current
            .as_deref()
            .and_then(|id| self.machines.find(id))
        {
            p.apply(&mut d.settings, false);
        }
        d
    }

    /// Set the empty document in front up for the machine new documents
    /// start with (not a change to it: nothing to undo or save).
    pub(crate) fn start_on_machine(&mut self) {
        self.doc.settings = self.blank_document().settings;
        self.stable.settings = self.doc.settings.clone();
    }

    /// Make `id` the app's machine (or none): the document's in front now,
    /// and every other tab's as it comes to the front. A document with nothing in it moves to the
    /// machine's default hoop; a design stays in its hoop if the machine
    /// has it.
    pub fn choose_machine(&mut self, id: Option<&str>) {
        match id.and_then(|id| self.machines.find(id)).cloned() {
            Some(p) => p.apply(&mut self.doc.settings, !self.doc.shapes.is_empty()),
            None => self.doc.settings.machine = None,
        }
        self.hoop_custom = false;
        self.machines.current = self.doc.settings.machine.clone();
        // (Chosen: a machine you have.)
        if let Some(id) = id {
            self.machines.adopt(id);
        }
        self.machines.save();
    }

    /// Set the document in front up for the app's machine, if it was set
    /// up for another: the machine is the app's, not each file's, so every
    /// tab is for the one chosen (and a file opened is set up for it as it
    /// opens). Not an edit of the document, nothing to undo: what it was
    /// saved with is the app's to change. A design keeps its hoop if the
    /// machine has it. (A machine this computer no longer has changes
    /// nothing.)
    pub(crate) fn follow_app_machine(&mut self) {
        if self.doc.settings.machine == self.machines.current {
            return;
        }
        let keep_hoop = !self.doc.shapes.is_empty();
        match self.machines.current.as_deref() {
            Some(id) => {
                let Some(p) = self.machines.find(id).cloned() else {
                    return;
                };
                p.apply(&mut self.doc.settings, keep_hoop);
                p.apply(&mut self.stable.settings, keep_hoop);
            }
            None => {
                self.doc.settings.machine = None;
                self.stable.settings.machine = None;
            }
        }
        self.hoop_custom = false;
        self.dirty = true;
    }

    /// What the document's machine asks of the stitches, in a few words:
    /// nothing, when it's the usual.
    pub(crate) fn stitch_rules_note(&self) -> Option<String> {
        let s = &self.doc.settings;
        let mut parts: Vec<String> = Vec::new();
        if s.min_stitch_mm != DEFAULT_MIN_STITCH_MM {
            parts.push(tr!(
                "no stitch under {length} mm",
                length = zigzag::params::fmt_num(s.min_stitch_mm)
            ));
        }
        if s.lock != Lock::default() {
            parts.push(match s.lock.style {
                LockStyle::None => tr("no locks").into(),
                LockStyle::Back => tr!(
                    "{count} × {length} mm locks",
                    count = s.lock.count,
                    length = zigzag::params::fmt_num(s.lock.len_mm)
                ),
                LockStyle::Triangle => tr("triangle locks").into(),
            });
        }
        (!parts.is_empty()).then(|| parts.join(", "))
    }

    /// The Document panel's Machine row: which machine this design is set
    /// up for, and the way to Settings, where machines are made and
    /// changed. Under it, what the machine asks of the stitches when that
    /// isn't the usual.
    pub(crate) fn machine_rows(&mut self, fm: &mut Form) {
        let here = self.doc.settings.machine.clone();
        let mut choose: Option<Option<String>> = None;
        let mut settings = false;
        use crate::theme::ShowValue as _;
        fm.row(tr("Machine"), |ui, lid| {
            let about = match self.machine() {
                Some(p) if p.tested => tr!("{source} Sewn from ZigZag.", source = p.source),
                Some(p) if !p.source.is_empty() => {
                    tr!("{source} Not yet sewn from ZigZag.", source = p.source)
                }
                Some(_) => tr("One of your machines.").to_string(),
                None if here.is_some() => {
                    tr("This design was set up for a machine this computer doesn't have.").to_string()
                }
                None => tr("The machine you're making designs for: its hoops, the file it reads and what it asks of the stitches. Every design open is set up for it.").to_string(),
            };
            // (In a narrow panel the menu takes the row, shortening the
            // machine's name to fit.)
            let narrow = crate::theme::narrow(ui);
            egui::ComboBox::from_id_salt("machine")
                .selected_text(crate::theme::value_text(
                    ui,
                    self.machine_label().unwrap_or(tr("Any machine").into()),
                ))
                .wrap_mode(egui::TextWrapMode::Truncate)
                .width(if narrow { ui.available_width().min(170.0) } else { 142.0 })
                .height(560.0)
                // (Opening a brand doesn't close the list: choosing does.)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show_value(ui, |ui| {
                    // (One width: a brand opened doesn't widen it.)
                    ui.set_width(MENU_W);
                    if let Some(id) = self.machine_list(ui, "menu", here.as_deref(), false) {
                        choose = Some(Some(id));
                    }
                    ui.separator();
                    if ui.selectable_label(here.is_none(), tr("Any machine")).clicked() {
                        choose = Some(None);
                        ui.close();
                    }
                    if ui
                        .selectable_label(false, tr("Machine Settings…"))
                        .on_hover_text(tr("Your machines: add one, change one, or take one off"))
                        .clicked()
                    {
                        settings = true;
                        ui.close();
                    }
                })
                .response
                .labelled_by(lid)
                .on_hover_text(about);
        });
        if let Some(note) = self.stitch_rules_note() {
            fm.wide(|ui| {
                crate::theme::caption(ui, note).on_hover_text(
                    tr("From the machine. To change it, change the machine in Settings."),
                );
            });
        }
        if let Some(id) = choose {
            self.choose_machine(id.as_deref());
        }
        if settings {
            self.open_settings(crate::settings::Section::Machines);
        }
    }

    /// The machines to choose from, as the Machine menu lists them: yours,
    /// under My Machines (none: no heading), then ZigZag's by brand, each
    /// opening its models under it, in the one list. (Choosing one makes
    /// it yours.) The one picked, if one; `on` is marked. With `sends`,
    /// only those ZigZag connects to and sends a design straight to
    /// (Bluetooth, Wi-Fi, a USB cable): the Send to Machine window's list,
    /// where one that only takes a file would be nothing to send to.
    pub(crate) fn machine_list(
        &self,
        ui: &mut egui::Ui,
        key: &str,
        on: Option<&str>,
        sends: bool,
    ) -> Option<String> {
        let mut picked = None;
        let yours: Vec<(String, String)> = self
            .machines
            .yours()
            .iter()
            .filter(|p| !sends || p.link.is_some())
            .map(|p| (p.id.clone(), p.name.clone()))
            .collect();
        if !yours.is_empty() {
            crate::theme::caption(ui, tr("My Machines"));
            for (id, name) in &yours {
                if ui.selectable_label(on == Some(id.as_str()), name).clicked() {
                    picked = Some(id.clone());
                    ui.close();
                }
            }
            ui.separator();
        }
        self.brand_menus(ui, key, on, sends).or(picked)
    }

    /// ZigZag's machines by brand, in one list: each brand a row with an
    /// arrow that opens its models under it (the brand of `on` starts
    /// open), in the Machine menu and Settings' + (`key` keeps which are
    /// open). The model picked, if one; `on` is marked. With `sends`, only
    /// the models ZigZag sends straight to, and their brands.
    pub(crate) fn brand_menus(
        &self,
        ui: &mut egui::Ui,
        key: &str,
        on: Option<&str>,
        sends: bool,
    ) -> Option<String> {
        let listed = |p: &&Profile| !sends || p.link.is_some();
        let mut picked = None;
        let on_brand = on
            .and_then(|id| self.machines.find(id))
            .and_then(|p| self.machines.model_of(p))
            .map(|m| self.machines.brand_of(m));
        let open_id = egui::Id::unique(("machine-brands-open", key));
        let mut open: Vec<String> = ui.data_mut(|d| {
            d.get_temp_mut_or_insert_with(open_id, || on_brand.iter().cloned().collect::<Vec<String>>())
                .clone()
        });
        let mut brands: Vec<String> = Vec::new();
        for p in profile::builtin().iter().filter(listed) {
            let b = self.machines.brand_of(p);
            if !brands.contains(&b) {
                brands.push(b);
            }
        }
        for b in brands {
            let is_open = open.contains(&b);
            if brand_row(ui, &b, is_open, false) {
                if is_open {
                    open.retain(|k| *k != b);
                } else {
                    open.push(b.clone());
                }
            }
            if !is_open {
                continue;
            }
            for p in profile::builtin().iter().filter(listed) {
                if self.machines.brand_of(p) != b {
                    continue;
                }
                let here = on == Some(p.id.as_str());
                let clicked = ui
                    .horizontal(|ui| {
                        ui.add_space(BRAND_INDENT);
                        ui.selectable_label(here, p.model()).clicked()
                    })
                    .inner;
                if clicked {
                    picked = Some(p.id.clone());
                    ui.close();
                }
            }
        }
        ui.data_mut(|d| d.insert_temp(open_id, open));
        picked
    }

    /// The Document panel's Narrow satin row.
    pub(crate) fn narrow_satin_row(&mut self, fm: &mut Form) {
        fm.row(tr("Narrow satin"), |ui, lid| {
            let field = crate::units::field_mm(
                ui,
                &mut self.doc.settings.narrow_satin_mm,
                zigzag::document::NARROW_SATIN_MM,
                0.01,
            );
            crate::theme::number(ui, field)
            .labelled_by(lid)
            .on_hover_text(tr("Satins narrower than this on average get a warning suggesting Run. How narrow a column still sews cleanly depends on your fabric and thread: set it to what does for you (0 never warns). It doesn't change the stitches."));
        });
    }

    /// The Document panel's Hoop menu entries: the machine's hoops (if the
    /// document has one this computer knows), then the standard ones it
    /// hasn't. Each is (size, name), with `true` on the first of the
    /// second group when both have entries (a separator goes before it).
    pub(crate) fn hoop_menu(&self) -> Vec<((f64, f64), String, bool)> {
        let mut out: Vec<((f64, f64), String, bool)> = Vec::new();
        let machine = self.machine();
        for &h in machine.iter().flat_map(|p| &p.hoops) {
            out.push((h, hoop_name(h), false));
        }
        let own = out.len();
        for h in &HOOPS {
            if machine.is_none_or(|p| !p.has_hoop((h.2, h.3))) {
                out.push(((h.2, h.3), h.1.to_string(), own > 0 && out.len() == own));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Vec2;

    #[test]
    fn your_machines_are_remembered_and_told_apart() {
        let file =
            std::env::temp_dir().join(format!("zigzag-machines-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        // A new install: none of your own, and new documents start on
        // the Skitch until you choose another (or none).
        let mut m = Machines::load_from(Some(file.clone()));
        assert!(m.mine.is_empty());
        assert_eq!(m.current.as_deref(), Some("brother-skitch"));
        let a = m.add("Shop Tajima", (300.0, 200.0));
        let b = m.add("Shop Tajima", (150.0, 150.0));
        // (Nor can one of yours take the id of one of ZigZag's.)
        let c = m.add("Melco Summit", (100.0, 100.0));
        assert_eq!(
            [a.as_str(), b.as_str(), c.as_str()],
            ["shop-tajima", "shop-tajima-2", "melco-summit-2"]
        );
        m.mine[0].format = profile::machine_format("dst");
        m.current = Some(a.clone());
        m.save();
        let mut back = Machines::load_from(Some(file.clone()));
        assert_eq!(back.mine, m.mine);
        assert_eq!(back.current, Some(a.clone()));
        assert_eq!(
            back.named("shop tajima").map(|p| p.id.as_str()),
            Some("shop-tajima")
        );
        assert_eq!(back.all().count(), profile::builtin().len() + 3);
        // Taking the machine in use off your machines: the first of yours
        // (the Skitch a new install has).
        back.let_go(&a);
        let again = Machines::load_from(Some(file.clone()));
        assert_eq!(
            (again.mine.len(), again.current.as_deref()),
            (2, Some("brother-skitch"))
        );
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn send_is_offered_for_a_machine_zigzag_sends_to() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 900.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.run_steps(3);
        let offered = |h: &Harness<'_, Studio>| h.query_by_label("Send to Skitch").is_some();
        // No machine chosen anywhere: nothing to send to, so no Send and
        // no machine in the status bar.
        assert!(!h.state().sends_direct() && !offered(&h));
        assert!(h.query_by_label("Skitch status").is_none());
        assert!(h.query_by_label("Wi-Fi machine status").is_none());
        // A machine whose file isn't known: no Send in the toolbar, and
        // the File menu's is greyed.
        h.state_mut().choose_machine(Some("viking-jade-35"));
        h.run_steps(3);
        assert!(!h.state().sends_direct() && !offered(&h));
        assert!(
            !h.state()
                .action_enabled(crate::commands::Action::SendToMachine)
        );
        // An agent is told why, and what to do instead.
        let r = h
            .state_mut()
            .run_tool("send_to_skitch", &serde_json::json!({}));
        let said = match &r.content[0] {
            crate::mcp::Content::Text(t) => t.clone(),
            _ => String::new(),
        };
        assert!(
            r.is_error && said.contains("Designer Jade 35") && said.contains("export"),
            "{said}"
        );
        assert!(!h.state().machine.open, "its window stays shut");
        // One that takes a file (on a stick: Export's), the same.
        h.state_mut().choose_machine(Some("melco-summit"));
        h.run_steps(3);
        assert!(!h.state().sends_direct() && !offered(&h));
        // A Brother on its USB cable: Send to Machine.
        h.state_mut().choose_machine(Some("brother-4x4"));
        h.run_steps(3);
        assert!(h.state().sends_direct() && !offered(&h));
        assert!(h.query_by_label("Send to Machine").is_some());
        // The Skitch: there again.
        h.state_mut().choose_machine(Some("brother-skitch"));
        h.run_steps(3);
        assert!(h.state().sends_direct() && offered(&h));
        // A document set up for none goes by the machine new documents
        // start on.
        h.state_mut().doc.settings.machine = None;
        h.state_mut().machines.current = Some("janome-550e".into());
        h.run_steps(3);
        assert!(!offered(&h));
        // One of your own that's a Skitch too (a copy of ZigZag's keeps
        // how it's sent to), and one of your own that isn't.
        let copy = h.state_mut().machines.duplicate("brother-skitch").unwrap();
        assert_eq!(h.state().machines.find(&copy).unwrap().link, Some("skitch"));
        h.state_mut().choose_machine(Some(&copy));
        h.run_steps(3);
        assert!(offered(&h));
        let mut p = h.state().machines.find(&copy).unwrap().clone();
        p.link = None;
        h.state_mut().update_machine(p.clone());
        h.run_steps(3);
        assert!(!offered(&h));
        // (And it's kept that way in the file of your machines.)
        let back = Profile::from_json(&p.to_json()).unwrap();
        assert_eq!(back.link, None);
        p.link = Some("skitch");
        assert_eq!(
            Profile::from_json(&p.to_json()).unwrap().link,
            Some("skitch")
        );
        // While its window is open it stays, whatever the machine: there's
        // a job to see through.
        h.state_mut().choose_machine(Some("melco-summit"));
        h.state_mut().machine.open = true;
        h.run_steps(3);
        assert!(h.state().sends_direct());
    }

    #[test]
    fn zigzag_starts_on_the_default_machine() {
        let dir = std::env::temp_dir().join(format!("zigzag-default-machine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("machines.json");
        let mut m = Machines::load_from(Some(file.clone()));
        // A new install has the Skitch: your only machine, so the default.
        assert_eq!(m.yours().len(), 1);
        assert_eq!(m.default_machine(), Some("brother-skitch"));
        // Automatic, with none: the one used last.
        m.let_go("brother-skitch");
        m.current = Some("janome-550e".into());
        m.save();
        assert_eq!(m.default_machine(), None);
        assert_eq!(Machines::load_from(Some(file.clone())).current.as_deref(), Some("janome-550e"));
        // With just one, that one.
        let mine = m.add_from("Shop machine".into(), &Settings::default());
        assert_eq!(m.default_machine(), Some(mine.as_str()));
        m.save();
        assert_eq!(Machines::load_from(Some(file.clone())).current.as_deref(), Some(mine.as_str()));
        // With two, the one used last again.
        m.duplicate(&mine).unwrap();
        m.save();
        assert_eq!(Machines::load_from(Some(file.clone())).current.as_deref(), Some("janome-550e"));
        // Any machine, chosen with just one of yours, is still Any machine
        // the next time (Automatic doesn't put the one back).
        let mut only = Machines::load_from(Some(file.clone()));
        let spare = only.mine.last().map(|p| p.id.clone()).unwrap();
        only.let_go(&spare);
        assert_eq!(only.yours().len(), 1);
        only.current = None;
        only.save();
        assert_eq!(Machines::load_from(Some(file.clone())).current, None);
        // One chosen: that one, whatever was used last.
        m.default = Some("brother-5x7".into());
        m.save();
        let back = Machines::load_from(Some(file.clone()));
        assert_eq!(back.current.as_deref(), Some("brother-5x7"));
        assert_eq!(back.default.as_deref(), Some("brother-5x7"));
        // Forgetting a default that's yours goes back to Automatic.
        m.default = Some(mine.clone());
        m.let_go(&mine);
        assert_eq!(m.default, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A machine's name in Settings, clicked, is a field: Return keeps
    /// the name typed (one of ZigZag's made yours, in its place), Escape
    /// leaves it.
    #[test]
    fn a_machine_is_renamed_by_clicking_its_name() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        let mut s = Studio::with_file(None, None);
        s.choose_machine(Some("brother-5x7"));
        s.open_settings(crate::settings::Section::Machines);
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(3);
        let named = "Brother 5×7 (SE2000, PE900)";
        h.get_by_label(&format!("Rename {named}")).click();
        h.run_steps(3);
        h.get_by_label("Machine name").type_text(" upstairs");
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        let id = h.state().machines.current.clone().unwrap();
        assert!(h.state().machines.is_mine(&id), "yours now");
        assert_eq!(h.state().machines.find(&id).unwrap().name, format!("{named} upstairs"));
        assert!(h.state().settings_ui.renaming.is_none());
        // Escape: as it was.
        h.get_by_label(&format!("Rename {named} upstairs")).click();
        h.run_steps(3);
        h.get_by_label("Machine name").type_text("!");
        h.run_steps(2);
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert_eq!(h.state().machines.find(&id).unwrap().name, format!("{named} upstairs"));
        assert!(h.state().settings_ui.open, "Escape ends the renaming, not Settings");
    }

    #[test]
    fn the_machine_is_the_apps_in_every_tab() {
        let mut s = Studio::with_file(None, None);
        s.choose_machine(Some("brother-5x7"));
        // A design set up for another machine (as a file from someone
        // else's would be), in a tab of its own.
        s.new_tab();
        s.doc.shapes = Studio::with_file(None, None).blank_document().shapes;
        let janome = s.machines.find("janome-550e").unwrap().clone();
        janome.apply(&mut s.doc.settings, false);
        s.stable = s.doc.clone();
        s.follow_app_machine();
        assert_eq!(s.doc.settings.machine.as_deref(), Some("brother-5x7"));
        assert_eq!(s.doc.settings.hoop, (130.0, 180.0));
        assert!(!s.modified, "set up for it, not changed");
        // Choosing another in one tab sets every tab up for it.
        s.choose_machine(Some("janome-550e"));
        s.switch_tab(0);
        s.follow_app_machine();
        assert_eq!(s.doc.settings.machine.as_deref(), Some("janome-550e"));
        // Any machine, the same.
        s.choose_machine(None);
        s.switch_tab(1);
        s.follow_app_machine();
        assert_eq!(s.doc.settings.machine, None);
        // An agent choosing one chooses the app's.
        s.run_mcp_call("set_document", &serde_json::json!({"machine": "brother-5x7"}));
        assert_eq!(s.machines.current.as_deref(), Some("brother-5x7"));
    }

    #[test]
    fn a_new_document_starts_on_the_machine_chosen() {
        let mut s = Studio::with_file(None, None);
        s.choose_machine(Some("brother-5x7"));
        assert_eq!(s.doc.settings.hoop, (130.0, 180.0));
        assert_eq!(s.machines.current.as_deref(), Some("brother-5x7"));
        s.new_tab();
        assert!(s.tab_is_blank(), "set up for the machine, not changed");
        assert_eq!(s.doc.settings.machine.as_deref(), Some("brother-5x7"));
        assert_eq!(s.doc.settings.hoop, (130.0, 180.0));
        // Closing the only tab leaves a new document, set up the same.
        s.switch_tab(0);
        s.close_tab(0);
        assert_eq!(s.tab_count(), 1);
        s.close_tab(0);
        assert_eq!(s.doc.settings.machine.as_deref(), Some("brother-5x7"));
        // Any machine: new documents are as they always were.
        s.choose_machine(None);
        s.new_tab();
        assert_eq!(s.doc.settings, Settings::default());
    }

    #[test]
    fn the_document_panel_chooses_a_machine_and_settings_makes_them() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1500.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        crate::theme::install_look(&h.ctx);
        h.run_steps(4);
        // No machines of yours yet, here: no My Machines, just ZigZag's by
        // brand, each a submenu of its models.
        h.get_by_label("Machine").click();
        h.run_steps(3);
        assert!(h.query_by_label("My Machines").is_none());
        assert!(h.query_by_label("Memory Craft 500E").is_none(), "in its brand");
        h.get_by_label("Janome").click();
        h.run_steps(3);
        assert!(h.query_by_label("Memory Craft 500E").is_some(), "Janome's");
        assert!(h.query_by_label("Luminaire XP3").is_none(), "not Brother's");
        h.get_by_label("Memory Craft 550E").click();
        h.run_steps(4);
        assert_eq!(
            h.state().doc.settings.machine.as_deref(),
            Some("janome-550e")
        );
        assert!(h.state().machines.is_yours("janome-550e"), "chosen: yours now");
        assert_eq!(h.state().hoop_dims(), (200.0, 360.0));
        assert_eq!(
            h.state().hoop_label(),
            "200 × 360 mm · Janome Memory Craft 550E"
        );
        // Its hoops lead the Hoop menu, then the standard ones it hasn't.
        let menu = h.state().hoop_menu();
        let names: Vec<&str> = menu.iter().map(|x| x.1.as_str()).collect();
        assert_eq!(
            names[..5],
            [
                "200 × 360 mm",
                "8×8 in (200 × 200 mm)",
                "140 × 200 mm · Janome B",
                "140 × 140 mm",
                "1×2.5 in (20 × 60 mm)"
            ]
        );
        assert_eq!(menu.len(), 4 + HOOPS.len() - 2);
        let rules: Vec<usize> = (0..menu.len()).filter(|&k| menu[k].2).collect();
        assert_eq!(rules, [4]);
        // One of the machine's hoops isn't a custom hoop, standard or not.
        assert!(h.query_by_label("Hoop height").is_none());
        h.get_by_label("Hoop").click();
        h.run_steps(3);
        h.get_by_label("140 × 140 mm").click();
        h.run_steps(4);
        assert_eq!(h.state().hoop_dims(), (140.0, 140.0));
        // The panel chooses machines; making and changing them is in
        // Settings, from the end of the machine menu. Nothing of that is in
        // the panel itself.
        for gone in ["Min stitch", "Locks", "Reads", "Stitch Rules"] {
            assert!(
                h.query_by_label(gone).is_none(),
                "{gone} is in Settings now"
            );
        }
        assert!(!h.state().settings_ui.open);
        assert!(h.query_by_label("Machine Settings").is_none(), "no gear");
        h.get_by_label("Machine").click();
        h.run_steps(3);
        // (Yours now, at the top, under My Machines.)
        assert!(h.query_by_label("My Machines").is_some());
        assert!(h.query_by_label("Janome Memory Craft 550E").is_some());
        // (Janome open, as it was left; folded, the list's end is in
        // reach without scrolling.)
        assert!(h.query_by_label("Memory Craft 500E").is_some());
        h.get_by_label("Janome").click();
        h.run_steps(3);
        h.get_by_label("Machine Settings…").click();
        h.run_steps(4);
        assert!(h.state().settings_ui.open);
        assert_eq!(
            h.state().settings_ui.machine.as_deref(),
            Some("janome-550e")
        );
        // Your machines are listed, each with how it's reached.
        assert!(h.query_all_by_label("Janome Memory Craft 550E").next().is_some());
        // Read only, until a part's pencil (shown with the pointer over
        // it): then one of ZigZag's is made yours to change, under the
        // same name, in its place.
        assert!(h.query_by_label("Machine name").is_none());
        h.get_by_label("File format").hover();
        h.run_steps(3);
        h.get_by_label("Edit Machine").click();
        h.run_steps(4);
        let copy = h.state().settings_ui.machine.clone().unwrap();
        assert!(h.state().machines.is_mine(&copy));
        assert!(!h.state().machines.is_yours("janome-550e"), "in its place");
        assert_eq!(h.state().machines.current.as_deref(), Some(copy.as_str()));
        assert_eq!(h.state().machines.find(&copy).unwrap().name, "Janome Memory Craft 550E");
        assert_eq!(h.state().machines.find(&copy).unwrap().hoops.len(), 4);
        assert!(h.query_by_label("Machine name").is_some());
        h.get_by_label("Done Editing Machine").click();
        h.run_steps(3);
        assert!(h.query_by_label("Machine name").is_none());
        // + adds one: from ZigZag's, by brand (another of one you have is
        // yours, numbered, and says what model it is), or one of your own,
        // which starts from the document's hoop, its name to be typed.
        h.get_by_label("Add Machine…").click();
        h.run_steps(3);
        // (A brand opened scrolls the list: the menu keeps its size.)
        let size = |h: &Harness<'_, Studio>| {
            use egui_kittest::kittest::NodeT;
            h.get_by_label("Custom Machine…").accesskit_node().bounding_box().unwrap()
        };
        let before = size(&h);
        h.get_by_label("Brother").click();
        h.run_steps(3);
        let after = size(&h);
        assert!((after.x1 - after.x0) <= (before.x1 - before.x0) + 1.0, "{before:?} → {after:?}");
        assert!(after.y0 - before.y0 < 40.0, "{before:?} → {after:?}");
        h.get_by_label("Brother").click();
        h.run_steps(3);
        h.get_by_label("Janome").click();
        h.run_steps(3);
        h.get_by_label("Memory Craft 550E").click();
        h.run_steps(4);
        let second = h.state().settings_ui.machine.clone().unwrap();
        assert_ne!(second, copy);
        let m = h.state().machines.find(&second).unwrap().clone();
        assert_eq!(m.name, "Janome Memory Craft 550E 2");
        assert_eq!(h.state().machines.model_of(&m).unwrap().id, "janome-550e");
        assert_eq!(h.state().machines.yours().len(), 2);
        h.get_by_label("Add Machine…").click();
        h.run_steps(3);
        h.get_by_label("Custom Machine…").click();
        h.run_steps(4);
        let new = h.state().settings_ui.machine.clone().unwrap();
        assert!(h.query_by_label("Machine name").is_some());
        let hoop = h.state().doc.settings.hoop;
        assert_ne!(new, copy);
        assert_eq!(h.state().machines.find(&new).unwrap().hoops, [hoop]);
        // The check on a machine's row makes it the default: ZigZag starts
        // on it, and it's the one in use now (new documents too). Again,
        // and it isn't (Automatic); and once more. Done closes the window.
        h.get_by_label("Default: New Machine").click();
        h.run_steps(3);
        assert_eq!(h.state().machines.default.as_deref(), Some(new.as_str()));
        assert_eq!(h.state().machines.current.as_deref(), Some(new.as_str()));
        h.get_by_label("Default: New Machine").click();
        h.run_steps(3);
        assert_eq!(h.state().machines.default, None);
        h.get_by_label("Default: New Machine").click();
        h.run_steps(3);
        assert_eq!(h.state().machines.default.as_deref(), Some(new.as_str()));
        h.get_by_label("Done Editing Machine").click();
        h.run_steps(2);
        h.get_by_label("Done").click();
        h.run_steps(4);
        assert!(!h.state().settings_ui.open);
        h.state_mut().new_tab();
        h.run_steps(3);
        assert_eq!(
            h.state().doc.settings.machine.as_deref(),
            Some(new.as_str())
        );
        assert_eq!(h.state().doc.settings.hoop, hoop);
        // A machine that asks something of the stitches says so under the
        // Machine row; one that doesn't, doesn't.
        assert!(h.state().stitch_rules_note().is_none());
        h.state_mut().choose_machine(Some("melco-summit"));
        h.run_steps(3);
        assert_eq!(
            h.state().stitch_rules_note().as_deref(),
            Some("no stitch under 0.4 mm")
        );
        assert!(h.query_by_label("no stitch under 0.4 mm").is_some());
        // The other sections: units, appearance and the GPU; the agent.
        h.state_mut()
            .open_settings(crate::settings::Section::General);
        h.run_steps(4);
        assert!(h.query_by_label("Draw stitches on the GPU").is_some());
        // (And whether the panels show every setting: they do, until
        // it's turned off here.)
        assert!(h.state().prefs.advanced);
        h.get_by_label("Show advanced settings").click();
        h.run_steps(3);
        assert!(!h.state().prefs.advanced);
        h.get_by_label("Show advanced settings").click();
        h.run_steps(3);
        assert!(h.state().prefs.advanced);
        h.get_by_label("Dark").click();
        h.run_steps(3);
        assert_eq!(
            h.state().prefs.appearance,
            crate::settings::Appearance::Dark
        );
        // (The Agent panel has the same name as the section: opened here
        // as the menu would.)
        h.state_mut().open_settings(crate::settings::Section::Agent);
        h.run_steps(4);
        assert!(h.query_by_label("Let agents connect").is_some());
        assert!(
            h.query_by_label("Keep a log of what agents do").is_some()
                && h.query_by_label("Show Log").is_some()
        );
        h.get_by_label("Let agents connect").click();
        h.run_steps(3);
        assert_eq!(h.state().prefs.agent_port(), None);
    }
}
