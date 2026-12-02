//! Settings (ZigZag › Settings…, ⌘,): what's set once for this computer and
//! then left alone. Your machines and which one new documents start on;
//! units, appearance and how stitches are drawn; which agent the Agent
//! panel runs and the server other agents connect to. What changes from
//! design to design (fabric, hoop, the layers' stitches) is in the panels;
//! what's flipped while working (the grid, the density map) in View.

use crate::app::Studio;
use crate::dialog;
use crate::icons::Icon;
use crate::machines::hoop_name;
use crate::theme::{ROW_H, caption, hline, icon_button, pal_ui, section_break, semibold, space};
use eframe::egui::{self, Vec2};
use std::path::PathBuf;
use zigzag::document::{DEFAULT_MIN_STITCH_MM, HOOP_SIDE_MM, MIN_STITCH_MM};
use zigzag::formats::{Lock, LockStyle, MACHINE_FORMATS};
use zigzag::machine::profile::{self, Profile};
use zigzag::{i18n::tr, tr};

/// Light, dark, or whichever the system is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => tr("Match System"),
            Appearance::Light => tr("Light"),
            Appearance::Dark => tr("Dark"),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }

    pub fn theme(self) -> egui::ThemePreference {
        match self {
            Appearance::System => egui::ThemePreference::System,
            Appearance::Light => egui::ThemePreference::Light,
            Appearance::Dark => egui::ThemePreference::Dark,
        }
    }
}

/// What draws the window (Settings › General › Performance), read when
/// ZigZag opens: eframe picks its renderer once, at launch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RendererChoice {
    /// The one that's best on this computer ([`crate::automatic_renderer`]).
    #[default]
    Automatic,
    /// wgpu: Metal on the Mac, Direct3D 12 or Vulkan elsewhere.
    Wgpu,
    OpenGl,
}

impl RendererChoice {
    pub const ALL: [RendererChoice; 3] = [
        RendererChoice::Automatic,
        RendererChoice::Wgpu,
        RendererChoice::OpenGl,
    ];

    pub fn id(self) -> &'static str {
        match self {
            RendererChoice::Automatic => "auto",
            RendererChoice::Wgpu => "wgpu",
            RendererChoice::OpenGl => "opengl",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.id() == id)
    }
}

/// The settings that aren't kept anywhere else (`settings.json` in
/// ZigZag's settings folder). Machines, units and the agent keep their own
/// files, as before there was a Settings window.
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// The language the interface is in, by its code (`en`, `de`…):
    /// `None` for the system's (see `language`).
    pub language: Option<String>,
    /// The language last chosen in the Windows installer, once it's been
    /// taken up (see `take_installer_language`).
    pub installer_language: Option<String>,
    pub appearance: Appearance,
    /// How large the interface is drawn, in percent (see `ui_scale`).
    pub ui_size: u32,
    /// The Compact layout (Appearance › Layout): slimmer bars, docks that
    /// start at their narrowest, and panels that stack and wrap to fit them
    /// (see `theme::compact`). This computer's, so not synced.
    pub compact: bool,
    /// Draw stitches on the GPU when there is one.
    pub gpu: bool,
    /// What draws the window, from the next launch.
    pub renderer: RendererChoice,
    /// The AI features: the Agent panel and the server agents connect to
    /// (see `ai`). Off, whatever the rest of the agent settings say.
    pub ai: bool,
    /// Run the server agents connect to (MCP), on this port. Read when the
    /// app starts; `--mcp-port`, `--no-mcp` and `ZIGZAG_MCP_PORT` win.
    pub agent_server: bool,
    pub agent_port: u16,
    /// The sections that fold away (the machine window's Before You Sew
    /// and Machine Details, the MCP chip's Tools), by name: whether each
    /// was left open. One that isn't here is as it comes.
    pub folds: std::collections::BTreeMap<String, bool>,
    /// Keep a log of the tool calls agents make (see `agent_log`).
    pub agent_log: bool,
    /// Keep the prompt the Agent panel's agent was given with each object
    /// it makes, in the design (see `Document::set_prompt`).
    pub agent_prompts: bool,
    /// Keep each document's chats with the agent on this computer (see
    /// `history`).
    pub agent_history: bool,
    /// Look for a newer ZigZag when it opens (and once a day).
    pub auto_update: bool,
    /// Download an update that's found, and check it, so it's ready to
    /// go in (with `auto_update`).
    pub auto_download: bool,
    /// The version of ZigZag that last opened here: another one opening
    /// says it's been updated (empty: none has said).
    pub seen_version: String,
    /// The font text was last set in: what new text starts in.
    pub last_font: Option<String>,
    /// The thread chart colors are named from (Brother or Janome).
    pub thread_chart: crate::threads::Brand,
    /// How the last design was shared (license, editable, who can see it,
    /// how long a link lasts): what the next share starts with.
    pub share_defaults: Option<serde_json::Value>,
    /// The Stitch and Document panels show every setting (Advanced), or
    /// the few that change how a design looks, leaving the rest to the
    /// fabric (Basic). Advanced unless it's turned off in Settings ›
    /// General: most people keep what they're given, and Basic is for
    /// someone who asks for less.
    pub advanced: bool,
    /// Draw the jump stitches between parts of a design (View › Jump
    /// Stitches): for every document, and kept from one launch to the next.
    pub show_jumps: bool,
    /// Snap to other objects and the hoop while dragging (View › Smart
    /// Guides, ⌘U): kept the same way.
    pub smart_guides: bool,
    /// The preview fabrics are listed by name, not shown as pictures.
    pub fabric_list: bool,
    path: Option<PathBuf>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            language: None,
            installer_language: None,
            appearance: Appearance::System,
            ui_size: crate::platform::FIRST_UI_SIZE,
            compact: crate::platform::COMPACT_FIRST,
            gpu: true,
            renderer: RendererChoice::Automatic,
            ai: true,
            agent_server: true,
            agent_port: crate::mcp::DEFAULT_PORT,
            folds: Default::default(),
            agent_log: true,
            agent_prompts: true,
            agent_history: true,
            auto_update: true,
            auto_download: true,
            seen_version: String::new(),
            last_font: None,
            thread_chart: Default::default(),
            share_defaults: None,
            advanced: true,
            show_jumps: true,
            smart_guides: true,
            fabric_list: false,
            path: None,
        }
    }
}

impl Prefs {
    /// The settings from last time; saved from now on.
    pub fn load() -> Prefs {
        let mut p = Self::load_from(crate::dock::config_file("settings.json"));
        if p.take_installer_language(crate::language::installer()) {
            p.save();
        }
        p
    }

    /// The language chosen in the installer (`installed`), as the
    /// language from now on when it's a new choice: the first install, or
    /// an install where another was picked. The same choice again (each
    /// update runs the installer) leaves what's been picked in Settings
    /// since. True if anything changed.
    pub(crate) fn take_installer_language(&mut self, installed: Option<String>) -> bool {
        let Some(code) = installed.filter(|c| !c.is_empty()) else {
            return false;
        };
        if self.installer_language.as_deref() == Some(code.as_str()) {
            return false;
        }
        self.language = Some(code.clone());
        self.installer_language = Some(code);
        true
    }

    pub(crate) fn load_from(path: Option<PathBuf>) -> Prefs {
        let mut p = Prefs {
            path: path.clone(),
            ..Default::default()
        };
        let Some(v) = path
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        else {
            return p;
        };
        if let Some(code) = v["language"].as_str() {
            p.language = Some(code.to_string());
        }
        if let Some(code) = v["installer_language"].as_str() {
            p.installer_language = Some(code.to_string());
        }
        if let Some(on) = v["advanced"].as_bool() {
            p.advanced = on;
        }
        if let Some(on) = v["show_jumps"].as_bool() {
            p.show_jumps = on;
        }
        if let Some(on) = v["fabric_list"].as_bool() {
            p.fabric_list = on;
        }
        if let Some(on) = v["smart_guides"].as_bool() {
            p.smart_guides = on;
        }
        if let Some(a) = v["appearance"]
            .as_str()
            .and_then(|s| Appearance::ALL.into_iter().find(|a| a.id() == s))
        {
            p.appearance = a;
        }
        if let Some(size) = v["interface_size"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| crate::ui_scale::SIZES.contains(n))
        {
            p.ui_size = size;
        }
        match v["layout"].as_str() {
            Some("compact") => p.compact = true,
            Some("standard") => p.compact = false,
            _ => {}
        }
        if let Some(g) = v["gpu"].as_bool() {
            p.gpu = g;
        }
        if let Some(r) = v["renderer"].as_str().and_then(RendererChoice::from_id) {
            p.renderer = r;
        }
        if let Some(on) = v["ai_features"].as_bool() {
            p.ai = on;
        }
        if let Some(on) = v["agent_server"].as_bool() {
            p.agent_server = on;
        }
        for (name, open) in v["sections"].as_object().into_iter().flatten() {
            if let Some(open) = open.as_bool() {
                p.folds.insert(name.clone(), open);
            }
        }
        // (How Before You Sew alone was kept, for a few builds.)
        if let Some(open) = v["sew_checklist"].as_bool() {
            p.folds.entry("before-you-sew".into()).or_insert(open);
        }
        if let Some(on) = v["agent_log"].as_bool() {
            p.agent_log = on;
        }
        if let Some(on) = v["agent_prompts"].as_bool() {
            p.agent_prompts = on;
        }
        if let Some(on) = v["agent_history"].as_bool() {
            p.agent_history = on;
        }
        if let Some(s) = v["seen_version"].as_str() {
            p.seen_version = s.to_string();
        }
        if let Some(on) = v["auto_download"].as_bool() {
            p.auto_download = on;
        }
        if let Some(on) = v["auto_update"].as_bool() {
            p.auto_update = on;
        }
        if let Some(font) = v["last_font"].as_str() {
            p.last_font = Some(font.to_string());
        }
        if let Some(b) = v["thread_chart"].as_str().and_then(crate::threads::Brand::from_id) {
            p.thread_chart = b;
        }
        if v["share_defaults"].is_object() {
            p.share_defaults = Some(v["share_defaults"].clone());
        }
        if let Some(port) = v["agent_port"]
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .filter(|n| *n >= 1024)
        {
            p.agent_port = port;
        }
        p
    }

    pub fn save(&self) {
        crate::sync::touched();
        let Some(path) = &self.path else { return };
        let v = serde_json::json!({
            "language": self.language,
            "installer_language": self.installer_language,
            "appearance": self.appearance.id(),
            "interface_size": self.ui_size,
            "layout": if self.compact { "compact" } else { "standard" },
            "gpu": self.gpu,
            "renderer": self.renderer.id(),
            "ai_features": self.ai,
            "agent_server": self.agent_server,
            "agent_port": self.agent_port,
            "sections": self.folds,
            "agent_log": self.agent_log,
            "agent_prompts": self.agent_prompts,
            "agent_history": self.agent_history,
            "thread_chart": self.thread_chart.id(),
            "share_defaults": self.share_defaults,
            "auto_update": self.auto_update,
            "auto_download": self.auto_download,
            "seen_version": self.seen_version,
            "last_font": self.last_font,
            "advanced": self.advanced,
            "show_jumps": self.show_jumps,
            "smart_guides": self.smart_guides,
            "fabric_list": self.fabric_list,
        });
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = zigzag::safe_write::write(path, serde_json::to_string_pretty(&v).unwrap_or_default().as_bytes());
    }

    /// Whether the section called `name` is open: as it was left, or
    /// `usual` if it hasn't been touched.
    pub fn fold_open(&self, name: &str, usual: bool) -> bool {
        self.folds.get(name).copied().unwrap_or(usual)
    }

    /// Open or fold the section called `name`, and keep it that way.
    pub fn set_fold(&mut self, name: &str, open: bool) {
        self.folds.insert(name.to_string(), open);
        self.save();
    }

    /// Whether these are kept in a file (not in tests): what else is kept
    /// beside them goes by it.
    pub fn kept(&self) -> bool {
        self.path.is_some()
    }

    /// The port the agent server starts on, or `None` for no server.
    pub fn agent_port(&self) -> Option<u16> {
        self.agent_server.then_some(self.agent_port)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Section {
    #[default]
    Machines,
    General,
    Agent,
    Account,
}

impl Section {
    pub(crate) const ALL: [Section; 4] = [
        Section::Machines,
        Section::General,
        Section::Agent,
        Section::Account,
    ];

    /// Whether there's anything in it: Agent, only with the AI features
    /// on (`ai`: see `Studio::ai`).
    fn offered(self, ai: bool) -> bool {
        self != Section::Agent || ai
    }

    fn label(self) -> &'static str {
        match self {
            Section::Machines => tr("Machines"),
            Section::General => tr("General"),
            Section::Agent => tr("Agent"),
            Section::Account => tr("Account"),
        }
    }
}

/// The Settings window: whether it's open, and where in it you are.
#[derive(Clone, Debug, Default)]
pub struct SettingsUi {
    pub open: bool,
    pub section: Section,
    /// The machine shown in Machines (an id).
    pub machine: Option<String>,
    /// The hoop being typed in to add to it, mm.
    pub new_hoop: (f64, f64),
    /// Scroll to the machine's Connections when next drawn (opened from
    /// Send to Machine).
    pub to_connections: bool,
    /// The part of a machine being changed (its id), if any.
    pub edit: Option<(String, MachinePart)>,
    /// The machine being renamed in its row (its id), and the name typed.
    pub renaming: Option<(String, String)>,
}

/// The window, laid out as Illustrator's Preferences are: the sections
/// listed down the left, the chosen one's settings to the right in named
/// groups with a rule between them, and every row's label in one column.
///
/// How wide its contents are, and how tall under the heading.
const WIDTH: f32 = 720.0;
const BODY_H: f32 = 480.0;
/// The settings beside the list: as tall as it, less the bar at the foot
/// (a rule and Done, whose bottom edge is level with the list's). They
/// scroll when there's more.
const PANE_H: f32 = BODY_H - dialog::BUTTON_H - 2.0 * space::M - 1.0;
/// The list of sections (and the padding inside its well), and the gap
/// between it and the settings.
const SIDE_W: f32 = 168.0;
const WELL: f32 = 6.0;
const GUTTER: f32 = 20.0;
const PANE_W: f32 = WIDTH - SIDE_W - GUTTER;
/// A row in your machines, and the + menu's list's height.
const MACHINE_ROW_H: f32 = 42.0;
const CATALOGUE_H: f32 = 360.0;
/// The column of row labels; a text field or menu; a hoop in a list.
const LABEL_W: f32 = 112.0;
const FIELD_W: f32 = 280.0;
const HOOP_W: f32 = 260.0;

/// One section in the list down the left.
fn section_row(ui: &mut egui::Ui, label: &str, on: bool) -> egui::Response {
    let p = pal_ui(ui);
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, label));
    if on {
        ui.painter().rect_filled(rect, 6.0, p.accent);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, p.hover);
    }
    ui.painter().text(
        rect.left_center() + Vec2::new(space::S + 2.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        if on { egui::Color32::WHITE } else { p.text },
    );
    resp
}

/// A named group of settings, with a rule above it unless it's the first.
pub(crate) fn group(ui: &mut egui::Ui, title: &str, first: bool) {
    if !first {
        section_break(ui);
    }
    let p = pal_ui(ui);
    ui.label(
        egui::RichText::new(title)
            .font(semibold(13.0))
            .color(p.text),
    );
}

/// What was done to a row in your machines.
#[derive(Default)]
struct RowDone {
    picked: bool,
    default_check: bool,
    rename: bool,
    /// While renaming: kept (Return, or a click elsewhere), or not (Escape).
    renamed: Option<bool>,
}

/// A row in your machines: its name (a pencil beside it, with the pointer
/// over the row: click the name to rename it), and under it its model; at
/// its right, the default's check. `renaming`: the name being typed.
fn machine_row(
    ui: &mut egui::Ui,
    name: &str,
    line: &str,
    on: bool,
    default: bool,
    renaming: Option<&mut String>,
) -> RowDone {
    let p = pal_ui(ui);
    let (r, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), MACHINE_ROW_H),
        egui::Sense::click(),
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, name));
    // The default's check: a blue circle on the default; a grey one, to
    // make it the default, with the pointer over the row. Clear of the
    // list's scroll bar at the edge, and easy to hit: the row's height.
    let circle = egui::Rect::from_center_size(
        egui::pos2(r.right() - 30.0, r.center().y),
        Vec2::splat(20.0),
    );
    let hit = egui::Rect::from_center_size(circle.center(), Vec2::new(36.0, MACHINE_ROW_H));
    let check = ui.interact(hit, egui::Id::unique(("default-check", name)), egui::Sense::click());
    check.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, true, default, tr!("Default: {name}", name = name))
    });
    let check = check.on_hover_text(if default {
        tr("ZigZag opens on this machine")
    } else {
        tr("Make it the default: ZigZag opens on it")
    });
    let row_over = resp.hovered() || check.hovered();
    if on {
        ui.painter().rect_filled(r, 6.0, p.pressed);
    } else if row_over {
        ui.painter().rect_filled(r, 6.0, p.hover);
    }
    // Just made the default: the check opens into "Set as Default" for a
    // moment, then closes back to the check.
    let said = egui::Id::unique(("default-said", name));
    if check.clicked() && !default {
        let now = ui.input(|i| i.time);
        ui.data_mut(|d| d.insert_temp(said, now));
    }
    let since = ui
        .data(|d| d.get_temp::<f64>(said))
        .map(|t| ui.input(|i| i.time) - t);
    let showing = since.is_some_and(|s| s < 1.4);
    let open = ui.ctx().animate_bool_with_time(said, showing, 0.18);
    if open > 0.0 {
        let font = egui::FontId::proportional(11.5);
        let word = ui
            .painter()
            .layout_no_wrap(tr("Set as Default").to_string(), font, egui::Color32::WHITE);
        let full = word.size().x + 14.0;
        let pill = egui::Rect::from_min_max(
            egui::pos2(circle.right() - 18.0 - full * open, circle.top()),
            circle.max,
        );
        ui.painter().rect_filled(pill, 10.0, p.accent);
        if open > 0.6 {
            let at = egui::pos2(pill.left() + 8.0, circle.center().y - word.size().y / 2.0);
            let tint = egui::Color32::WHITE.gamma_multiply((open - 0.6) / 0.4);
            ui.painter().with_clip_rect(pill).galley(at, word, tint);
        }
        if open < 1.0 || !showing {
            ui.ctx().request_repaint();
        } else if let Some(s) = since {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64((1.4 - s).max(0.01)));
        }
    }
    if default || row_over {
        let c = circle.center();
        let radius = 9.0;
        let (fill, mark) = if default {
            (p.accent, egui::Color32::WHITE)
        } else if check.hovered() {
            (egui::Color32::TRANSPARENT, p.secondary)
        } else {
            (egui::Color32::TRANSPARENT, p.tertiary)
        };
        if default {
            ui.painter().circle_filled(c, radius, fill);
        } else {
            ui.painter().circle_stroke(c, radius, egui::Stroke::new(1.2, mark));
        }
        crate::icons::paint(
            ui.painter(),
            egui::Rect::from_center_size(c, Vec2::splat(11.0)),
            Icon::Check,
            mark,
        );
    }
    let x = r.left() + space::S;
    let mut done = RowDone::default();
    match renaming {
        // The name as a field, where it was.
        Some(text) => {
            let field = egui::Rect::from_min_size(
                egui::pos2(x - 4.0, r.top() + 3.0),
                Vec2::new((r.width() * 0.62).max(160.0), 20.0),
            );
            let te = ui.put(
                field,
                egui::TextEdit::singleline(text)
                    .font(egui::FontId::proportional(13.0))
                    .margin(egui::Margin::symmetric(4, 1)),
            );
            te.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Machine name"))
            });
            if te.lost_focus() {
                done.renamed = Some(!ui.input(|i| i.key_pressed(egui::Key::Escape)));
            } else {
                te.request_focus();
            }
        }
        None => {
            let at = ui.painter().text(
                egui::pos2(x, r.top() + 7.0),
                egui::Align2::LEFT_TOP,
                name,
                egui::FontId::proportional(13.0),
                p.text,
            );
            let pencil = egui::Rect::from_min_size(
                egui::pos2(at.right() + 4.0, at.center().y - 9.0),
                Vec2::splat(18.0),
            );
            let hit = ui.interact(
                at.union(pencil).expand(2.0),
                egui::Id::unique(("machine-name", name)),
                egui::Sense::click(),
            );
            hit.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr!("Rename {name}", name = name))
            });
            let hit = hit.on_hover_text(tr("Rename"));
            if resp.hovered() || hit.hovered() || check.hovered() {
                if hit.hovered() {
                    ui.painter().rect_filled(pencil, 4.0, p.pressed);
                }
                crate::icons::paint(
                    ui.painter(),
                    pencil.shrink(4.0),
                    Icon::Pencil,
                    if hit.hovered() { p.text } else { p.secondary },
                );
            }
            done.rename = hit.clicked();
        }
    }
    ui.painter().text(
        egui::pos2(x, r.bottom() - 7.0),
        egui::Align2::LEFT_BOTTOM,
        line,
        egui::FontId::proportional(11.5),
        p.secondary,
    );
    done.picked = resp.clicked();
    done.default_check = check.clicked();
    done
}

/// Which part of a machine's settings is being changed, with its pencil.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachinePart {
    About,
    Hoops,
    Stitches,
}

/// A part's heading, drawn by [`part_head`] and closed by [`part_end`].
struct PartHead {
    toggled: bool,
    top: f32,
    key: egui::Id,
}

/// A part of a machine's settings: its name, and at its right a pencil
/// while the pointer's over the part (Done while it's being changed).
fn part_head(ui: &mut egui::Ui, title: &str, first: bool, editing: bool) -> PartHead {
    if !first {
        section_break(ui);
    }
    let key = egui::Id::unique(("machine-part", title));
    let top = ui.cursor().top();
    let over = ui
        .data(|d| d.get_temp::<egui::Rect>(key))
        .is_some_and(|r| ui.rect_contains_pointer(r));
    let p = pal_ui(ui);
    let toggled = ui
        .horizontal(|ui| {
            ui.set_min_height(22.0);
            ui.label(egui::RichText::new(title).font(semibold(13.0)).color(p.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if editing {
                    let b = ui.small_button(tr("Done"));
                    // (Told apart from the window's Done.)
                    b.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            tr!("Done Editing {part}", part = title),
                        )
                    });
                    b.clicked()
                } else {
                    ui.scope(|ui| {
                        if !over {
                            ui.set_invisible();
                        }
                        icon_button(ui, Icon::Pencil, &tr!("Edit {part}", part = title), false, 22.0)
                            .clicked()
                    })
                    .inner
                }
            })
            .inner
        })
        .inner;
    PartHead { toggled, top, key }
}

/// Where a part ends: what its pencil shows over.
fn part_end(ui: &mut egui::Ui, h: &PartHead) {
    let r = egui::Rect::from_min_max(
        egui::pos2(ui.max_rect().left(), h.top),
        egui::pos2(ui.max_rect().right(), ui.cursor().top()),
    );
    ui.data_mut(|d| d.insert_temp(h.key, r));
}

/// One setting: its label, right-aligned in the label column, and what
/// `add` puts beside it. Gives `add` the label's id to be `labelled_by`.
pub(crate) fn row<R>(
    ui: &mut egui::Ui,
    label: &str,
    add: impl FnOnce(&mut egui::Ui, egui::Id) -> R,
) -> R {
    let p = pal_ui(ui);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::M;
        let l = ui
            .allocate_ui_with_layout(
                Vec2::new(LABEL_W, ROW_H),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.set_min_width(LABEL_W);
                    // (A translation wider than the column is shortened, and
                    // shown whole on hover.)
                    ui.add(egui::Label::new(egui::RichText::new(label).color(p.secondary)).truncate())
                },
            )
            .inner;
        ui.horizontal(|ui| {
            ui.set_min_height(ROW_H);
            ui.spacing_mut().item_spacing.x = space::S;
            add(ui, l.id)
        })
        .inner
    })
    .inner
}

/// A line of explanation under a row, in the controls' column.
pub(crate) fn note(ui: &mut egui::Ui, text: &str) {
    ui.add_space(space::XS - ui.spacing().item_spacing.y);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::M;
        ui.allocate_exact_size(Vec2::new(LABEL_W, 0.0), egui::Sense::hover());
        ui.vertical(|ui| caption(ui, text));
    });
}

/// A value that's shown, not changed (one of ZigZag's machines).
fn value(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let p = pal_ui(ui);
    ui.label(egui::RichText::new(text).color(p.text))
}

fn lock_name(s: LockStyle) -> &'static str {
    match s {
        LockStyle::Back => tr("Back and forth"),
        LockStyle::Triangle => tr("Triangle"),
        LockStyle::None => tr("None"),
    }
}

impl Studio {
    /// Open Settings at `section`. In Machines, on the document's machine
    /// (or the one new documents start on).
    pub fn open_settings(&mut self, section: Section) {
        let ai = self.ai();
        let ui = &mut self.settings_ui;
        ui.open = true;
        ui.section = if section.offered(ai) {
            section
        } else {
            Section::General
        };
        let known = |id: &Option<String>| {
            id.as_deref()
                .filter(|id| self.machines.find(id).is_some())
                .map(str::to_string)
        };
        if known(&ui.machine).is_none() {
            ui.machine = known(&self.doc.settings.machine)
                .or_else(|| known(&self.machines.current))
                .or_else(|| profile::builtin().first().map(|p| p.id.clone()));
        }
        if ui.new_hoop == (0.0, 0.0) {
            ui.new_hoop = self.doc.settings.hoop;
        }
    }

    /// The thread chart colors are named from: kept, and it follows you
    /// to other computers when signed in (see `sync`).
    pub(crate) fn set_thread_chart(&mut self, b: crate::threads::Brand) {
        self.view_tools.brand = b;
        if self.prefs.thread_chart != b {
            self.prefs.thread_chart = b;
            self.prefs.save();
        }
    }

    /// Put how the app looks and draws to what the settings say.
    pub(crate) fn apply_prefs(&mut self) {
        self.view_tools.brand = self.prefs.thread_chart;
        self.view_tools.gpu_stitches = self.prefs.gpu;
        // (An appearance forced from outside, for screenshots, stays.)
        let forced = std::env::var_os("ZIGZAG_THEME").is_some()
            || std::env::var_os("THREADLINE_THEME").is_some();
        if let Some(ctx) = self.egui_ctx.as_ref().filter(|_| !forced) {
            ctx.set_theme(self.prefs.appearance.theme());
        }
        // (Not in tests: they run side by side, in English, whatever this
        // computer's language is.)
        if !cfg!(test) {
            let was = zigzag::i18n::language();
            let now = crate::language::apply(self.prefs.language.as_deref());
            // The menu bar, made again in the new language (the window's
            // own text is in it from the next frame).
            if now != was {
                self.remake_native_menu();
            }
        }
    }

    /// Make the Mac's menu bar again: in another language, or with other
    /// commands in it.
    pub(crate) fn remake_native_menu(&mut self) {
        #[cfg(target_os = "macos")]
        if self.native_menu.is_some()
            && let Some(ctx) = self.egui_ctx.clone()
            && let Ok(m) = crate::native_menu::NativeMenu::new(ctx, self)
        {
            self.native_menu = Some(m);
        }
    }

    /// One of your machines as it now is, from Settings: kept, and the
    /// document in front, if it's set up for that machine, takes on what
    /// changed (its hoop only if the machine no longer has it).
    pub(crate) fn update_machine(&mut self, p: Profile) {
        let id = p.id.clone();
        if !self.machines.replace(p) {
            return;
        }
        self.machines.save();
        if self.doc.settings.machine.as_deref() == Some(id.as_str())
            && let Some(p) = self.machines.find(&id).cloned()
        {
            p.apply(&mut self.doc.settings, true);
            self.hoop_custom = false;
        }
    }

    /// The Settings window, while it's open: its sections down the left,
    /// the chosen one's settings beside them, Done at the foot.
    pub(crate) fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_ui.open {
            return;
        }
        let mut done = false;
        // (Escape while a machine's being renamed ends the renaming, not
        // Settings.)
        let renaming = self.settings_ui.renaming.is_some();
        let modal = dialog::show(
            ctx,
            egui::Id::unique("settings"),
            dialog::Place::Center,
            |ui| {
                ui.set_width(WIDTH);
                dialog::heading(ui, tr("Settings"));
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = GUTTER;
                    let p = pal_ui(ui);
                    egui::Frame::new()
                        .fill(if p.dark { p.dock } else { p.header })
                        .corner_radius(8)
                        .inner_margin(egui::Margin::same(WELL as i8))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(SIDE_W - 2.0 * WELL);
                                ui.set_min_height(BODY_H - 2.0 * WELL);
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let ai = self.ai();
                                for s in Section::ALL.into_iter().filter(|s| s.offered(ai)) {
                                    if section_row(ui, s.label(), self.settings_ui.section == s)
                                        .clicked()
                                    {
                                        self.settings_ui.section = s;
                                    }
                                }
                            });
                        });
                    // The chosen section, scrolling when it's taller than
                    // its room; under it, a rule and Done, the bar's foot
                    // level with the list's.
                    ui.vertical(|ui| {
                        ui.set_width(PANE_W);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        egui::ScrollArea::vertical()
                            .id_salt(("settings-pane", self.settings_ui.section))
                            .max_height(PANE_H)
                            .min_scrolled_height(PANE_H)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(PANE_W);
                                    ui.spacing_mut().item_spacing.y = space::S;
                                    match self.settings_ui.section {
                                        Section::Machines => self.settings_machines(ui),
                                        Section::General => self.settings_general(ui),
                                        Section::Agent => self.settings_agent(ui),
                                        Section::Account => self.settings_account(ui),
                                    }
                                    ui.add_space(space::S);
                                });
                            });
                        ui.add_space(space::M);
                        hline(ui);
                        ui.add_space(space::M);
                        ui.allocate_ui_with_layout(
                            Vec2::new(PANE_W, dialog::BUTTON_H),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| done = dialog::primary(ui, tr("Done"), true).clicked(),
                        );
                    });
                });
            },
        );
        if done || (modal.should_close() && !renaming) {
            self.settings_ui.open = false;
        }
    }

    /// Machines: your machines, each with how it's reached; + adds one
    /// (from ZigZag's catalogue, or one of your own), − takes one off. The
    /// one chosen, under a rule, with everything about it.
    fn settings_machines(&mut self, ui: &mut egui::Ui) {
        let top = ui.cursor().top();
        let p = pal_ui(ui);
        let yours: Vec<Profile> = self.machines.yours().into_iter().cloned().collect();
        // (The one shown: as chosen here, else the one in use, else the
        // first.)
        let selected = self
            .settings_ui
            .machine
            .clone()
            .filter(|id| self.machines.is_yours(id))
            .or_else(|| self.machines.current.clone().filter(|id| self.machines.is_yours(id)))
            .or_else(|| yours.first().map(|m| m.id.clone()));
        let mut select: Option<String> = None;
        let mut toggle_default: Option<String> = None;
        let mut rename: Option<(String, String)> = None;
        let mut renamed: Option<(String, bool)> = None;
        let mut adding: Option<Option<String>> = None;
        let mut remove = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::XS;
            ui.label(
                egui::RichText::new(tr("Your Machines"))
                    .font(semibold(13.0))
                    .color(p.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                remove = ui
                    .add_enabled_ui(selected.is_some(), |ui| {
                        icon_button(ui, Icon::Minus, tr("Remove Machine"), false, ROW_H)
                            .on_hover_text(tr(
                                "Take this machine off your machines. Designs set up for it keep their hoop.",
                            ))
                            .clicked()
                    })
                    .inner;
                let plus = icon_button(ui, Icon::Plus, tr("Add Machine…"), false, ROW_H)
                    .on_hover_text(tr("Add a machine: one ZigZag knows, or one of your own"));
                egui::Popup::menu(&plus)
                    // (Opening a brand doesn't close the list: choosing does.)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                    // (One size: a brand opened scrolls the list, rather
                    // than the menu growing.)
                    ui.set_width(260.0);
                    egui::ScrollArea::vertical()
                        .max_height(CATALOGUE_H)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            if let Some(id) = self.brand_menus(ui, "settings", None, false) {
                                adding = Some(Some(id));
                            }
                        });
                    ui.separator();
                    if ui
                        .button(tr("Custom Machine…"))
                        .on_hover_text(tr("One of your own, starting with this document's hoop"))
                        .clicked()
                    {
                        adding = Some(None);
                        ui.close();
                    }
                });
            });
        });
        if yours.is_empty() {
            caption(
                ui,
                tr("Add your machine with +: one ZigZag knows, or one of your own."),
            );
        }
        // Your machines, a row each: its name, and its model.
        let list_h = (yours.len() as f32 * MACHINE_ROW_H).min(3.5 * MACHINE_ROW_H);
        egui::ScrollArea::vertical()
            .id_salt("settings-your-machines")
            .max_height(list_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let default = self.machines.default_machine().map(str::to_string);
                for m in &yours {
                    let on = selected.as_deref() == Some(m.id.as_str());
                    // Its name, then what it is (ZigZag's model: two of the
                    // same are named apart). How it's reached is on its page.
                    let line = self
                        .machines
                        .model_of(m)
                        .map_or_else(|| tr("Custom machine").to_string(), |b| b.name.clone());
                    let is_default = default.as_deref() == Some(m.id.as_str());
                    let typing = match &mut self.settings_ui.renaming {
                        Some((id, text)) if *id == m.id => Some(text),
                        _ => None,
                    };
                    let done = machine_row(ui, &m.name, &line, on, is_default, typing);
                    if done.default_check {
                        toggle_default = Some(m.id.clone());
                    } else if done.rename {
                        rename = Some((m.id.clone(), m.name.clone()));
                    } else if done.picked {
                        select = Some(m.id.clone());
                    }
                    if let Some(keep) = done.renamed {
                        renamed = Some((m.id.clone(), keep));
                    }
                }
            });
        // Its name clicked: typed in place; kept, a name of yours (one of
        // ZigZag's first made yours, as its pencil does).
        if let Some((id, name)) = rename {
            self.settings_ui.machine = Some(id.clone());
            self.settings_ui.renaming = Some((id, name));
        }
        if let Some((id, keep)) = renamed {
            let text = self.settings_ui.renaming.take().map(|r| r.1).unwrap_or_default();
            let text = text.trim();
            let now = self.machines.find(&id).map(|m| m.name.clone());
            if keep && !text.is_empty() && now.as_deref() != Some(text) {
                if let Some(own) = self.machines.make_own(&id) {
                    if let Some(mut m) = self.machines.find(&own).cloned() {
                        m.name = text.to_string();
                        self.update_machine(m);
                    }
                    self.settings_ui.machine = Some(own);
                }
            }
        }
        // The check on a row: that machine is the default (ZigZag opens on
        // it, and it's the one in use from now, for new documents too);
        // on the default, back to Automatic. (Your only machine is the
        // default anyway.)
        if let Some(id) = toggle_default {
            if self.machines.default.as_deref() == Some(id.as_str()) {
                self.machines.default = None;
                self.machines.save();
            } else if self.machines.default_machine() != Some(id.as_str())
                || self.machines.default.is_some()
            {
                self.machines.default = Some(id.clone());
                self.machines.save();
                self.choose_machine(Some(&id));
            }
        }
        hline(ui);
        let shown = selected.as_deref().and_then(|id| self.machines.find(id)).cloned();
        if let Some(m) = shown {
            let room = (PANE_H - (ui.cursor().top() - top)).max(ROW_H);
            egui::ScrollArea::vertical()
                .id_salt("settings-machine")
                .max_height(room)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(space::XS);
                    self.settings_machine(ui, m);
                    ui.add_space(space::XS);
                });
        }
        if let Some(id) = select {
            self.settings_ui.machine = Some(id);
            self.settings_ui.edit = None;
        }
        match adding {
            // One of ZigZag's (another of one you have: yours, numbered).
            Some(Some(id)) => {
                if let Some(id) = self.machines.add_model(&id) {
                    self.settings_ui.machine = Some(id);
                }
                self.settings_ui.edit = None;
            }
            // One of your own: from the document's hoop, named first.
            Some(None) => {
                let id = self
                    .machines
                    .add_from(tr("New Machine"), &self.doc.settings.clone());
                self.settings_ui.machine = Some(id.clone());
                self.settings_ui.edit = Some((id, MachinePart::About));
            }
            None => {}
        }
        if remove && let Some(id) = selected.as_deref() {
            self.machines.let_go(id);
            self.settings_ui.machine = None;
            self.settings_ui.edit = None;
        }
    }

    /// One machine: everything about it, to change if it's yours.
    fn settings_machine(&mut self, ui: &mut egui::Ui, was: Profile) {
        let editing = |part| {
            matches!(&self.settings_ui.edit, Some((id, x)) if *id == was.id && *x == part)
        };
        let (e_about, e_hoops, e_stitches) = (
            editing(MachinePart::About),
            editing(MachinePart::Hoops),
            editing(MachinePart::Stitches),
        );
        let mut toggle: Option<MachinePart> = None;
        let mut p = was.clone();
        let mut new_hoop = self.settings_ui.new_hoop;
        let format_name = |f: Option<&'static str>| match f {
            Some(f) => MACHINE_FORMATS
                .iter()
                .find(|(ext, _)| *ext == f)
                .map_or_else(|| f.to_uppercase(), |(_, label)| tr(label).to_string()),
            None => tr("Not set").to_string(),
        };

        let head = part_head(ui, tr("Machine"), true, e_about);
        row(ui, tr("Name"), |ui, lid| {
            if e_about {
                ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(FIELD_W))
                    .labelled_by(lid)
                    .widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Machine name"))
                    });
            } else {
                value(ui, &p.name).labelled_by(lid);
            }
        });
        row(ui, tr("File format"), |ui, lid| {
            if e_about {
                egui::ComboBox::from_id_salt("settings-format")
                    .selected_text(format_name(p.format))
                    .width(FIELD_W)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut p.format, None, tr("Not set"));
                        for (ext, label) in MACHINE_FORMATS {
                            ui.selectable_value(&mut p.format, Some(ext), tr(label));
                        }
                    })
                    .response
                    .labelled_by(lid)
                    .on_hover_text(tr("The file this machine reads: Export offers it first"));
            } else {
                value(ui, &format_name(p.format)).labelled_by(lid);
            }
        });
        // How a design gets to it: by a file, or straight from ZigZag
        // (which is what puts Send in the toolbar and the File menu).
        let link_name = |l: Option<&'static str>| {
            l.and_then(|l| profile::LINKS.iter().find(|k| k.0 == l))
                .map_or(tr("By file"), |k| tr(k.1))
        };
        row(ui, tr("Connection"), |ui, lid| {
            if e_about {
                egui::ComboBox::from_id_salt("settings-link")
                    .selected_text(link_name(p.link))
                    .width(FIELD_W)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut p.link, None, link_name(None));
                        for (id, label) in profile::LINKS {
                            ui.selectable_value(&mut p.link, Some(id), tr(label));
                        }
                    })
                    .response
                    .labelled_by(lid)
                    .on_hover_text(tr("How a design gets to this machine. One ZigZag connects to has Send in the toolbar and the File menu; the rest take an exported file."));
            } else {
                value(ui, link_name(p.link)).labelled_by(lid);
            }
        });

        part_end(ui, &head);
        if head.toggled {
            toggle = Some(MachinePart::About);
        }

        let head = part_head(ui, tr("Hoops"), false, e_hoops);
        row(ui, tr("Sizes"), |ui, _| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut drop: Option<usize> = None;
                for (k, &h) in p.hoops.clone().iter().enumerate() {
                    let first = profile::same_hoop(h, p.default_hoop);
                    ui.horizontal(|ui| {
                        ui.set_min_height(ROW_H);
                        if !e_hoops {
                            value(ui, &hoop_name(h));
                            if first && p.hoops.len() > 1 {
                                caption(ui, tr("new documents start in this one"));
                            }
                            return;
                        }
                        ui.allocate_ui_with_layout(
                            Vec2::new(HOOP_W, ROW_H),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(HOOP_W);
                                if ui
                                    .radio(first, hoop_name(h))
                                    .on_hover_text(tr("The hoop a new document starts in"))
                                    .clicked()
                                {
                                    p.default_hoop = h;
                                }
                            },
                        );
                        if p.hoops.len() > 1
                            && icon_button(ui, Icon::Close, tr("Remove Hoop"), false, 20.0).clicked()
                        {
                            drop = Some(k);
                        }
                    });
                }
                if let Some(k) = drop {
                    p.hoops.remove(k);
                    if !p.has_hoop(p.default_hoop) {
                        p.default_hoop = p.hoops[0];
                    }
                }
            });
        });
        if e_hoops {
            if p.hoops.len() > 1 {
                note(ui, tr("New documents start in the chosen hoop."));
            }
            row(ui, tr("Add"), |ui, _| {
                ui.add(crate::units::drag_mm(&mut new_hoop.0, HOOP_SIDE_MM, 1.0))
                    .on_hover_text(tr("Width of the hoop's sewing field"))
                    .widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tr("New hoop width"))
                    });
                ui.label("×");
                ui.add(crate::units::drag_mm(&mut new_hoop.1, HOOP_SIDE_MM, 1.0))
                    .on_hover_text(tr("Height of the hoop's sewing field"))
                    .widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tr("New hoop height"))
                    });
                if ui
                    .add_enabled(!p.has_hoop(new_hoop), egui::Button::new(tr("Add Hoop")))
                    .clicked()
                {
                    p.hoops.push(new_hoop);
                }
            });
        }

        part_end(ui, &head);
        if head.toggled {
            toggle = Some(MachinePart::Hoops);
        }

        let head = part_head(ui, tr("Stitches"), false, e_stitches);
        row(ui, tr("Min stitch"), |ui, lid| {
            let mut v = p.min_stitch_mm.unwrap_or(DEFAULT_MIN_STITCH_MM);
            if e_stitches {
                ui.add(crate::units::drag_mm(&mut v, MIN_STITCH_MM, 0.01))
                    .labelled_by(lid)
                    .on_hover_text(tr("No stitch shorter than this, for machines that drop short stitches. Fill rows closer together than this are sewn every second row and then the rows between, and other short stitches are merged into their neighbours."));
                p.min_stitch_mm = (v != DEFAULT_MIN_STITCH_MM).then_some(v);
            } else {
                value(ui, &format!("{} mm", zigzag::params::fmt_num(v))).labelled_by(lid);
            }
        });
        row(ui, tr("Locks"), |ui, lid| {
            let mut lock = p.lock.unwrap_or_default();
            if e_stitches {
                egui::ComboBox::from_id_salt("settings-lock")
                    .selected_text(lock_name(lock.style))
                    .width(132.0)
                    .show_ui(ui, |ui| {
                        for s in [LockStyle::Back, LockStyle::Triangle, LockStyle::None] {
                            ui.selectable_value(&mut lock.style, s, lock_name(s));
                        }
                    })
                    .response
                    .labelled_by(lid)
                    .on_hover_text(tr("The small stitches that hold the thread where sewing starts and before each cut, in the files you export. (The Skitch has locks of its own.)"));
                if lock.style != LockStyle::None {
                    ui.add(crate::units::drag_mm(&mut lock.len_mm, Lock::LEN_MM, 0.01))
                        .on_hover_text(
                            tr("How long each lock stitch is (never shorter than the shortest stitch)"),
                        )
                        .widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::SpinButton,
                                true,
                                tr("Lock stitch length"),
                            )
                        });
                    ui.label("×");
                    ui.add(
                        egui::DragValue::new(&mut lock.count)
                            .range(2..=Lock::MAX_COUNT)
                            .speed(0.05),
                    )
                    .on_hover_text(
                        tr("How many lock stitches: twos back and forth, threes round a triangle"),
                    )
                    .widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tr("Lock stitches"))
                    });
                }
                let lock = Lock::new(lock.style, lock.len_mm, lock.count);
                p.lock = (lock != Lock::default()).then_some(lock);
            } else {
                value(
                    ui,
                    &match lock.style {
                        LockStyle::None => tr("None").to_string(),
                        s => format!(
                            "{}, {} × {} mm",
                            lock_name(s),
                            lock.count,
                            zigzag::params::fmt_num(lock.len_mm)
                        ),
                    },
                )
                .labelled_by(lid);
            }
        });
        part_end(ui, &head);
        if head.toggled {
            toggle = Some(MachinePart::Stitches);
        }

        // Machines sent to over Wi-Fi: those found or added, for one that
        // ZigZag sends to that way.
        if p.link == Some("brother-wlan") {
            group(ui, tr("Connections"), false);
            if std::mem::take(&mut self.settings_ui.to_connections) {
                ui.scroll_to_cursor(Some(egui::Align::TOP));
            }
            self.settings_connections(ui);
        }

        self.settings_ui.new_hoop = new_hoop;
        // (A name can't be nothing: what was there stays until it's something.)
        if p.name.trim().is_empty() {
            p.name = was.name.clone();
        }
        let mine = self.machines.is_mine(&was.id);
        if mine && p != was {
            self.update_machine(p);
        }
        // A pencil: change that part (one of ZigZag's machines first made
        // yours to change, under the same name); Done: it's kept.
        if let Some(part) = toggle {
            let now = self.settings_ui.edit.as_ref().map(|(_, x)| *x);
            self.settings_ui.edit = if now == Some(part) {
                None
            } else {
                self.machines.make_own(&was.id).map(|id| {
                    self.settings_ui.machine = Some(id.clone());
                    (id, part)
                })
            };
        }
    }

    fn settings_general(&mut self, ui: &mut egui::Ui) {
        let mut prefs = self.prefs.clone();
        let mut units = self.dock.units;
        let gpu = self.gpu.is_some();

        group(ui, tr("Language"), true);
        row(ui, tr("Language"), |ui, lid| {
            let system = crate::language::name(crate::language::system().unwrap_or("en"));
            let match_system = tr!("Match System ({language})", language = system);
            let shown = match prefs.language.as_deref() {
                None => match_system.clone(),
                Some(code) => crate::language::name(code).to_string(),
            };
            egui::ComboBox::from_id_salt("settings-language")
                .selected_text(shown)
                .width(160.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut prefs.language, None, match_system);
                    for (code, name) in crate::language::choices() {
                        ui.selectable_value(&mut prefs.language, Some(code.to_string()), name);
                    }
                })
                .response
                .labelled_by(lid)
                .on_hover_text(tr("The language of the menus and panels"));
        });
        note(
            ui,
            if self.ai() {
                tr("Translations are new: some panels are still in English. Agents, and the files ZigZag makes, use English.")
            } else {
                tr("Translations are new: some panels are still in English. The files ZigZag makes use English.")
            },
        );

        group(ui, tr("Measurements"), false);
        row(ui, tr("Units"), |ui, lid| {
            egui::ComboBox::from_id_salt("settings-units")
                .selected_text(tr(units.label()))
                .width(160.0)
                .show_ui(ui, |ui| {
                    for u in crate::units::Unit::ALL {
                        ui.selectable_value(&mut units, u, tr(u.label()));
                    }
                })
                .response
                .labelled_by(lid)
                .on_hover_text(tr("What lengths are shown and typed in"));
        });

        group(ui, tr("Panels"), false);
        row(ui, tr("Settings"), |ui, _| {
            ui.checkbox(&mut prefs.advanced, tr("Show advanced settings"));
        });
        note(
            ui,
            tr("Off, the Stitch and Document panels show the few settings most designs need, and the fabric sets the rest. A setting that's been changed still shows."),
        );
        note(
            ui,
            tr("More, at the bottom of a panel, has the rest. The Compact layout always keeps its less used settings there."),
        );

        group(ui, tr("Appearance"), false);
        row(ui, tr("Theme"), |ui, _| {
            let options = Appearance::ALL.map(|a| (a, a.label()));
            crate::theme::segmented(ui, "settings-appearance", &mut prefs.appearance, &options);
        });
        let monitor = self.ui_scale.monitor;
        row(ui, tr("Interface size"), |ui, lid| {
            egui::ComboBox::from_id_salt("settings-interface-size")
                .selected_text(format!("{}%", prefs.ui_size))
                .width(160.0)
                .show_ui(ui, |ui| {
                    for size in crate::ui_scale::SIZES {
                        // (One that's in use stays choosable, wherever the
                        // window has since gone.)
                        let room = size <= crate::ui_scale::USUAL
                            || size == prefs.ui_size
                            || monitor.is_none_or(|m| crate::ui_scale::fits(size, m));
                        ui.add_enabled_ui(room, |ui| {
                            ui.selectable_value(&mut prefs.ui_size, size, format!("{size}%"))
                        })
                        .response
                        .on_disabled_hover_text(tr("This display doesn't have room for it."));
                    }
                })
                .response
                .labelled_by(lid)
                .on_hover_text(tr("How large everything in the window is drawn"));
        });
        let in_use = self.ui_size_in_use();
        note(
            ui,
            &if in_use < prefs.ui_size {
                tr!(
                    "Shown at {size}%, the most this display has room for. Panels, text, buttons and the handles on the canvas; your design stays the size it is.",
                    size = in_use
                )
            } else {
                tr("Panels, text, buttons and the handles on the canvas. Your design stays the size it is.").to_string()
            },
        );

        row(ui, tr("Layout"), |ui, _| {
            crate::theme::segmented(
                ui,
                "settings-layout",
                &mut prefs.compact,
                &[(false, tr("Standard")), (true, tr("Compact"))],
            );
        });
        note(
            ui,
            tr("Compact has slimmer bars, and panels that fit a narrow dock, leaving more of the window to your design."),
        );

        if crate::platform::PROGRAMS {
            group(ui, tr("AI"), false);
            row(ui, tr("Features"), |ui, _| {
                ui.checkbox(&mut prefs.ai, tr("Use AI features"));
            });
            note(ui, crate::ai::about_off());
        }

        // (Only where there's a choice: see `platform`.)
        if crate::platform::STITCH_RENDERER_CHOICE {
            group(ui, tr("Performance"), false);
            row(ui, tr("Stitches"), |ui, _| {
                ui.add_enabled(
                    gpu,
                    egui::Checkbox::new(&mut prefs.gpu, tr("Draw stitches on the GPU")),
                )
                .on_disabled_hover_text(
                    tr("This computer's graphics can't draw them: they're drawn by the CPU."),
                );
            });
            note(
                ui,
                tr("Faster for big designs. Turn it off if stitches don't show, or show wrongly, on this computer."),
            );
            let running = self.renderer;
            row(ui, tr("Renderer"), |ui, lid| {
                let label = |r: RendererChoice| match r {
                    RendererChoice::Automatic => tr!(
                        "Automatic ({renderer})",
                        renderer = crate::gpu::label(crate::gpu::resolve(RendererChoice::Automatic))
                    ),
                    RendererChoice::Wgpu => crate::gpu::label(crate::gpu::Renderer::Wgpu).to_string(),
                    RendererChoice::OpenGl => "OpenGL".to_string(),
                };
                egui::ComboBox::from_id_salt("settings-renderer")
                    .selected_text(label(prefs.renderer))
                    .width(160.0)
                    .show_ui(ui, |ui| {
                        for r in RendererChoice::ALL {
                            ui.add_enabled_ui(
                                r != RendererChoice::Wgpu || crate::gpu::HAS_WGPU,
                                |ui| ui.selectable_value(&mut prefs.renderer, r, label(r)),
                            )
                            .response
                            .on_disabled_hover_text(tr("This build of ZigZag has OpenGL only."));
                        }
                    })
                    .response
                    .labelled_by(lid)
                    .on_hover_text(tr("What draws ZigZag's window"));
            });
            let wanted = crate::gpu::resolve(prefs.renderer);
            note(
                ui,
                &if wanted != running {
                    tr!(
                        "Drawn with {running} now; with {wanted} from the next time ZigZag opens.",
                        running = crate::gpu::label(running),
                        wanted = crate::gpu::label(wanted)
                    )
                } else {
                    tr!(
                        "Drawn with {running}. A change takes effect the next time ZigZag opens; if it can't start, ZigZag opens with the other.",
                        running = crate::gpu::label(running)
                    )
                },
            );
        }

        if crate::platform::UPDATES {
            group(ui, tr("Updates"), false);
            let mut check = false;
            row(ui, tr("Automatic"), |ui, _| {
                ui.checkbox(&mut prefs.auto_update, tr("Look for updates when ZigZag opens"))
                    .on_hover_text(tr("Asks GitHub for ZigZag's latest release, when it opens and once a day. Nothing about you or your designs is sent."));
            });
            row(ui, "", |ui, _| {
                ui.add_enabled(
                    prefs.auto_update,
                    egui::Checkbox::new(&mut prefs.auto_download, tr("Download updates so they're ready")),
                )
                .on_hover_text(tr("Downloads an update that's found and checks it, without asking. Nothing changes until you choose Relaunch to Update. Off: the toolbar offers the update, and downloads it when you ask."));
            });
            row(ui, tr("This version"), |ui, lid| {
                value(ui, env!("CARGO_PKG_VERSION")).labelled_by(lid);
                check = ui.button(tr("Check Now")).clicked();
            });
            if check {
                let ctx = ui.ctx().clone();
                self.updater.check(&ctx, true);
            }
        }

        if units != self.dock.units {
            self.set_units(units);
        }
        if prefs != self.prefs {
            let ai = prefs.ai != self.prefs.ai;
            self.prefs = prefs;
            self.prefs.save();
            self.apply_prefs();
            if ai {
                self.apply_ai(&ui.ctx().clone());
            }
            // (The interface size is taken up at the start of a frame.)
            ui.ctx().request_repaint();
        }
    }

    fn settings_agent(&mut self, ui: &mut egui::Ui) {
        use crate::agent::AgentKind;
        let mut prefs = self.prefs.clone();
        let mut kind = self.agent.kind;

        group(ui, tr("Agent Panel"), true);
        row(ui, tr("Runs"), |ui, _| {
            let options = AgentKind::ALL.map(|k| (k, k.name()));
            crate::theme::segmented(ui, "settings-agent-kind", &mut kind, &options);
        });
        note(
            ui,
            tr("The agent the Agent panel talks to. Changing it starts a new chat."),
        );
        // Its model and effort (also /model and /effort in its prompt).
        let ctx = ui.ctx().clone();
        let models = self.agent.models(&ctx);
        let efforts = self.agent.efforts(&ctx);
        let mut model = self.agent.model().map(str::to_string);
        let mut effort = self.agent.effort().map(str::to_string);
        let name_of = |m: &Option<String>| match m {
            None => tr("Default").to_string(),
            Some(id) => models
                .iter()
                .find(|x| x.id.eq_ignore_ascii_case(id))
                .map_or(id.clone(), |x| x.name.clone()),
        };
        row(ui, tr("Model"), |ui, lid| {
            egui::ComboBox::from_id_salt("settings-agent-model")
                .selected_text(name_of(&model))
                .width(180.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut model, None, tr("Default"));
                    for m in &models {
                        ui.selectable_value(&mut model, Some(m.id.clone()), &m.name)
                            .on_hover_text(&m.about);
                    }
                })
                .response
                .labelled_by(lid);
        });
        row(ui, tr("Effort"), |ui, lid| {
            egui::ComboBox::from_id_salt("settings-agent-effort")
                .selected_text(effort.clone().unwrap_or_else(|| tr("Default").into()))
                .width(180.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut effort, None, tr("Default"));
                    for e in &efforts {
                        ui.selectable_value(&mut effort, Some(e.clone()), e);
                    }
                })
                .response
                .labelled_by(lid);
        });
        note(
            ui,
            tr("Default is what the agent uses on its own. A change applies from the next message. Each agent keeps its own."),
        );
        row(ui, tr("Prompts"), |ui, _| {
            ui.checkbox(
                &mut prefs.agent_prompts,
                tr("Keep the prompt with what the agent makes"),
            );
        });
        note(
            ui,
            tr("Saved in the design with each object the agent adds, so it can look back at what was asked for. Shared files carry them too."),
        );
        let mut clear = false;
        row(ui, tr("History"), |ui, _| {
            ui.checkbox(&mut prefs.agent_history, tr("Keep chats on this computer"));
            clear = ui
                .add_enabled(self.agent.store.kept(), egui::Button::new(tr("Clear History")))
                .on_hover_text(tr("Forget every kept chat"))
                .clicked();
        });
        note(
            ui,
            tr("Each design's chats with the agent, kept in ZigZag's settings folder (not in the file). A design's last chat comes back with it for a day; older ones are under the clock in the Agent panel."),
        );
        if clear {
            self.agent.store.clear();
            self.agent.forget_kept();
            for t in &mut self.tabs.list {
                t.chat.forget_kept();
            }
        }
        if model.as_deref() != self.agent.model() {
            self.agent.set_model(model, &ctx);
        }
        if effort.as_deref() != self.agent.effort() {
            self.agent.set_effort(effort);
        }

        group(ui, tr("Agent Server"), false);
        row(ui, tr("Connections"), |ui, _| {
            ui.checkbox(&mut prefs.agent_server, tr("Let agents connect"));
        });
        note(
            ui,
            tr("For Claude Code, Claude Desktop, Codex and other agents on this computer (MCP). It listens to this computer only."),
        );
        row(ui, tr("Port"), |ui, lid| {
            ui.add_enabled(
                prefs.agent_server,
                egui::DragValue::new(&mut prefs.agent_port)
                    .range(1024..=u16::MAX)
                    .speed(1.0),
            )
            .labelled_by(lid);
        });
        row(ui, tr("Status"), |ui, lid| {
            value(
                ui,
                &match (&self.mcp_ui.start_error, self.mcp_ui.port) {
                    (Some(e), _) => tr!("Not running ({error})", error = e),
                    (None, Some(port)) => tr!("Listening on port {port}", port = port),
                    (None, None) => tr("Off").to_string(),
                },
            )
            .labelled_by(lid);
        });
        note(
            ui,
            tr("A change to the server takes effect the next time ZigZag opens."),
        );

        group(ui, tr("Log"), false);
        let mut show = false;
        row(ui, tr("Tool calls"), |ui, _| {
            ui.checkbox(&mut prefs.agent_log, tr("Keep a log of what agents do"));
            let file = self.agent_log.file().is_some();
            show = ui
                .add_enabled(file, egui::Button::new(tr("Show Log")))
                .on_disabled_hover_text(tr("Nothing has been logged yet."))
                .clicked();
        });
        note(
            ui,
            tr("Every tool call: when, which tool, what it was asked and what it answered. Kept on this computer, in ZigZag's settings folder."),
        );
        if show && let Some(file) = self.agent_log.file() {
            crate::agent_log::open_text(file);
        }

        if kind != self.agent.kind {
            self.agent.set_kind(kind);
        }
        if prefs != self.prefs {
            let log = prefs.agent_log != self.prefs.agent_log;
            self.prefs = prefs;
            self.prefs.save();
            if log {
                self.apply_agent_log();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_remembered_and_odd_ones_ignored() {
        let file =
            std::env::temp_dir().join(format!("zigzag-settings-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut p = Prefs::load_from(Some(file.clone()));
        assert!(p.advanced, "every setting, unless it's turned off");
        assert_eq!(p.appearance, Appearance::System);
        assert!(p.gpu && p.agent_server && p.agent_log && p.auto_update);
        assert!(p.agent_prompts, "prompts kept unless it's turned off");
        assert!(p.fold_open("before-you-sew", true) && !p.fold_open("machine-details", false));
        assert_eq!(p.agent_port(), Some(crate::mcp::DEFAULT_PORT));
        assert_eq!(p.ui_size, 100);
        assert!(!p.compact, "the Standard layout, on a computer");
        p.ui_size = 125;
        p.compact = true;
        p.appearance = Appearance::Dark;
        p.gpu = false;
        assert_eq!(p.renderer, RendererChoice::Automatic);
        p.renderer = RendererChoice::OpenGl;
        assert!(p.ai, "the AI features, unless they're turned off");
        p.ai = false;
        p.agent_port = 9000;
        p.agent_log = false;
        p.agent_prompts = false;
        p.auto_update = false;
        assert!(p.show_jumps, "jump stitches drawn unless they're turned off");
        p.show_jumps = false;
        assert!(p.smart_guides, "smart guides on unless they're turned off");
        p.smart_guides = false;
        p.set_fold("before-you-sew", false);
        p.set_fold("machine-details", true);
        assert!(!p.fold_open("before-you-sew", true) && p.fold_open("machine-details", false));
        let back = Prefs::load_from(Some(file.clone()));
        assert_eq!(back, p);
        p.agent_server = false;
        p.save();
        assert_eq!(Prefs::load_from(Some(file.clone())).agent_port(), None);
        // A file someone else wrote: what's readable is read, the rest is
        // as it comes.
        std::fs::write(
            &file,
            r#"{"appearance":"plaid","gpu":"yes","agent_port":80,"interface_size":400,"layout":"tiny","renderer":"vulkan"}"#,
        )
        .unwrap();
        let odd = Prefs::load_from(Some(file.clone()));
        assert!(odd.folds.is_empty());
        assert!(odd.advanced, "settings that don't say: every setting");
        assert!(!odd.compact, "a layout that isn't offered");
        std::fs::write(
            &file,
            r#"{"sew_checklist":false,"sections":{"mcp-tools":true,"x":"open"}}"#,
        )
        .unwrap();
        let kept = Prefs::load_from(Some(file.clone()));
        assert!(!kept.fold_open("before-you-sew", true) && kept.fold_open("mcp-tools", false));
        assert_eq!(kept.folds.len(), 2);
        assert_eq!(odd.appearance, Appearance::System);
        assert_eq!(odd.ui_size, 100, "a size that isn't offered");
        assert!(odd.gpu);
        assert_eq!(odd.renderer, RendererChoice::Automatic, "a renderer that isn't offered");
        assert_eq!(odd.agent_port, crate::mcp::DEFAULT_PORT);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_machine_changed_in_settings_reaches_the_document_set_up_for_it() {
        let mut s = Studio::with_file(None, None);
        // One of your own, from the document as it is: its hoop.
        s.doc.settings.hoop = (150.0, 220.0);
        let id = s.machines.add_from("Shop Tajima", &s.doc.settings.clone());
        s.choose_machine(Some(&id));
        assert_eq!(s.doc.settings.hoop, (150.0, 220.0));
        assert_eq!(s.doc.settings.min_stitch_mm, DEFAULT_MIN_STITCH_MM);
        // In Settings it's told it drops short stitches, wants triangle
        // locks and has another hoop: the document follows the first two,
        // and stays in the hoop it's in.
        let mut p = s.machines.find(&id).unwrap().clone();
        p.min_stitch_mm = Some(0.4);
        p.lock = Some(Lock::new(LockStyle::Triangle, 0.5, 3));
        p.hoops.push((300.0, 200.0));
        p.format = profile::machine_format("dst");
        s.update_machine(p);
        assert_eq!(s.doc.settings.min_stitch_mm, 0.4);
        assert_eq!(s.doc.settings.lock.style, LockStyle::Triangle);
        assert_eq!(s.doc.settings.hoop, (150.0, 220.0));
        assert_eq!(s.machine().and_then(|m| m.format), Some("dst"));
        // The hoop it's in taken away: it moves to the machine's default.
        let mut p = s.machines.find(&id).unwrap().clone();
        p.hoops.retain(|&h| !profile::same_hoop(h, (150.0, 220.0)));
        p.default_hoop = p.hoops[0];
        s.update_machine(p);
        assert_eq!(s.doc.settings.hoop, (300.0, 200.0));
        // A document on another machine is left alone; and ZigZag's own
        // machines aren't changed from here.
        s.choose_machine(Some("brother-5x7"));
        let mut p = s.machines.find(&id).unwrap().clone();
        p.min_stitch_mm = Some(0.6);
        s.update_machine(p);
        assert_eq!(s.doc.settings.min_stitch_mm, DEFAULT_MIN_STITCH_MM);
        let mut builtin = s.machines.find("melco-summit").unwrap().clone();
        builtin.min_stitch_mm = Some(0.9);
        s.update_machine(builtin);
        assert_eq!(
            s.machines.find("melco-summit").unwrap().min_stitch_mm,
            Some(0.4)
        );
        // A copy of one of ZigZag's is yours to change.
        let copy = s.machines.duplicate("melco-summit").unwrap();
        assert!(s.machines.is_mine(&copy));
        let c = s.machines.find(&copy).unwrap();
        assert_eq!(
            (c.name.as_str(), c.min_stitch_mm, c.format),
            ("Melco Summit copy", Some(0.4), Some("exp"))
        );
        assert!(!c.tested && c.source.is_empty());
    }
}
