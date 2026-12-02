//! Panels, Illustrator-style. Each panel lives in the left dock, the right
//! dock, or floats over the canvas; drag a panel by its header to move it
//! (between panels, to the other dock, or out onto the canvas). A dock can
//! collapse to a strip of icons (» at its top): click an icon and the panel
//! flies out beside the strip. Panels can also be collapsed, hidden, and
//! shown again from the Window menu. The layout is remembered.

use crate::app::{Mixed, Setting, Studio, Tool};
use crate::commands::Flag;
use crate::icons::{self, Icon};
use crate::theme::{self, Advanced, Form, ShowValue as _, caption, form_for, icon_button, pal_ui, value_row};
use crate::widgets::*;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use zigzag::checks::Level;
use zigzag::design;
use zigzag::params::{FABRICS, Join, Kind, Params, defaults, fill_underlay, underlay};
use zigzag::i18n::{tr, trc};
use zigzag::svg::Geometry;
use zigzag::{tr, trn};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PanelId {
    Objects,
    Stitch,
    Transform,
    Lettering,
    Threads,
    Document,
    /// The in-app agent (Claude Code or Codex): its conversation and prompt.
    Agent,
    /// The Layers list as it's sewn: color blocks in the sewing order and
    /// the objects each sews (Tajima's Sequence View, Wilcom's
    /// Color-Object List). A tab beside Layers until it's dragged away.
    Sequence,
}

/// How many panels there are.
pub const N: usize = 8;

/// What the plan does after each object (by uid), so every row that sews
/// has something to say for its end: the thread cut, sewn on to the next
/// object, changed for another, or the design finished.
#[derive(Default)]
pub struct PlannedAfter {
    cut: std::collections::HashSet<usize>,
    sewn: std::collections::HashSet<usize>,
    /// The last of a color block: the thread it changes to.
    change: std::collections::HashMap<usize, [u8; 3]>,
    /// The last object sewn.
    end: Option<usize>,
    /// The object sewn next, where the thread's cut between the two
    /// (uid to uid): its Trim Before is the same cut, shown on this row.
    cut_by: std::collections::HashMap<usize, usize>,
    /// The object sewn next in its block (uid to uid), cut or not.
    next: std::collections::HashMap<usize, usize>,
}

/// A color block kept in the order it's listed, for when a cut, a stop or
/// a join is set on one of its objects: see `Studio::block_pin`.
pub(crate) struct BlockPin {
    /// The document's objects in the order they're to be in.
    order: Vec<usize>,
    /// The ones kept where they're listed (`keep=1`).
    keep: Vec<usize>,
    /// The objects as listed (uids), until the plan of it is here.
    pub(crate) uids: Vec<usize>,
}

impl BlockPin {
    /// Done to the document (in the edit's own undo step).
    pub(crate) fn apply(&self, d: &mut zigzag::document::Document) {
        if self.order.len() != d.shapes.len() {
            return;
        }
        for &j in &self.keep {
            d.shapes[j].params.keep = Some(true);
        }
        if !self.order.iter().copied().eq(0..self.order.len()) {
            let mut old: Vec<Option<zigzag::svg::Shape>> =
                std::mem::take(&mut d.shapes).into_iter().map(Some).collect();
            d.shapes = self.order.iter().filter_map(|&j| old[j].take()).collect();
        }
    }

    /// Where the object that was at `i` is afterwards.
    pub(crate) fn index_of(&self, i: usize) -> usize {
        self.order.iter().position(|&j| j == i).unwrap_or(i)
    }
}

/// What the thread does between two objects, for showing on the canvas
/// (design units): cut (where), or sewn on (the way it goes).
#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Cut(zigzag::geom::P),
    Way(Vec<zigzag::geom::P>),
}

/// A color block's bar in the Sequence panel.
#[derive(Clone, Copy)]
struct Bar {
    /// The machine's color blocks it sews, counted from 1: the first and
    /// the last (the same, but for an object that sews several threads).
    /// None: nothing in it sews.
    at: Option<(usize, usize)>,
    /// Its thread (the first, of several).
    color: Option<[u8; 3]>,
    /// The machine stops before it: the same thread as the block before.
    stop: bool,
    /// Hidden, all of it: named for its thread still, struck through.
    hid: bool,
    /// Where a layer dropped above it and below it goes: before which
    /// object (its first, and the first of the bar after it).
    first: usize,
    after: usize,
}

/// A color block of the Sequence view and the objects listed under it.
#[derive(Clone)]
pub(crate) struct SeqRun {
    pub color: Option<[u8; 3]>,
    pub members: Vec<usize>,
    /// The machine's color blocks it sews: see [`Bar::at`].
    pub at: Option<(usize, usize)>,
    pub stop: bool,
    /// A block that's hidden (nothing of it sews): the thread its objects
    /// are in, shown on its bar. It keeps its place in the list, and its
    /// eye to show it again.
    pub hid: Option<[u8; 3]>,
}

enum ObjRow {
    Group {
        id: String,
        depth: usize,
        members: Vec<usize>,
        /// The ones listed under this row. All of them, unless other
        /// objects come between the group's in the order listed: then the
        /// group has a row for each run of its own, and this is that run.
        part: Vec<usize>,
        /// Its layers are listed under it.
        open: bool,
        /// The group it's in (none: it's at the top).
        within: Option<String>,
        /// In the Sequence panel, a color block's bar rather than a
        /// group's row: its number in the sewing order, its thread (none
        /// while nothing in it sews), and where a layer dropped above it
        /// and below it goes: before which object (its first, and the
        /// first of the block after it; as many as there are objects:
        /// last of all).
        block: Option<Bar>,
    },
    Item {
        i: usize,
        depth: usize,
        /// The group it's in (none: it's at the top).
        within: Option<String>,
        /// In the Sequence panel, where a layer dropped on the row's top
        /// half and on its bottom half goes: before which object (this
        /// one, and the one listed after it). The rows are in the order
        /// sewn, which among layers of one thread needn't be the
        /// document's.
        drop: Option<(usize, usize)>,
    },
    /// A letter of a text whose row is open, listed under it in the order
    /// sewn: not an object (it can't be selected or moved), a place to
    /// see and say what the thread does on leaving it for the next.
    Letter {
        /// The text.
        i: usize,
        depth: usize,
        visit: LetterVisit,
    },
}

/// One stretch of a text's sewing that's in one letter: which glyph (its
/// place in the text), what to call it, and how the thread leaves it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LetterVisit {
    pub glyph: usize,
    pub label: String,
    pub after: LetterAfter,
}

/// How the plan has the thread leave a letter for the next one sewn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LetterAfter {
    Cut,
    Sewn,
    Jump,
    /// The last of the text sewn: what follows is the text's to say.
    End,
}

pub const ALL: [PanelId; N] = [
    PanelId::Objects,
    PanelId::Stitch,
    PanelId::Transform,
    PanelId::Lettering,
    PanelId::Threads,
    PanelId::Document,
    PanelId::Agent,
    PanelId::Sequence,
];

/// Where a panel lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Left,
    Right,
    Float,
}

impl Place {
    fn key(self) -> &'static str {
        match self {
            Place::Left => "left",
            Place::Right => "right",
            Place::Float => "float",
        }
    }
    fn side(self) -> usize {
        match self {
            Place::Left => 0,
            _ => 1,
        }
    }
}

/// Width of a dock collapsed to icons, and of floating and flyout panels.
pub const ICON_STRIP_W: f32 = 40.0;

/// Padding round the issues list's title and each of its issues.
pub const ISSUE_PAD: egui::Margin = egui::Margin {
    left: 14,
    right: 14,
    top: 10,
    bottom: 10,
};

/// A line across the whole width (between a list's items).
pub fn divider(ui: &mut egui::Ui) {
    let p = pal_ui(ui);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .hline(r.x_range(), r.center().y, Stroke::new(1.0, p.separator));
}
pub const FLOAT_W: f32 = 300.0;

/// A layer's name in its row, inside `rect`: a name too long for it ends
/// in "…" rather than being cut off mid-letter. Whether it was.
fn row_name(painter: &egui::Painter, rect: Rect, name: &str, color: Color32) -> bool {
    row_name_as(painter, rect, name, color, false)
}

/// A row's name, struck through for what's hidden (a block of the
/// Sequence that isn't sewn).
fn row_name_as(
    painter: &egui::Painter,
    rect: Rect,
    name: &str,
    color: Color32,
    struck: bool,
) -> bool {
    if rect.width() <= 0.0 {
        return true;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(
        name.to_string(),
        egui::FontId::proportional(13.0),
        color,
    );
    if struck {
        for s in &mut job.sections {
            s.format.strikethrough = Stroke::new(1.0, color);
        }
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = painter.layout_job(job);
    let at = Pos2::new(rect.left(), rect.center().y - galley.size().y / 2.0);
    let cut = galley.elided;
    painter.galley(at, galley, color);
    cut
}

/// Whether this is a touch screen, where nothing is hovered to find a
/// dock's edge by: an iPad or Android device, or any screen touched since
/// ZigZag started.
pub fn touch_screen(ctx: &egui::Context) -> bool {
    use egui::os::OperatingSystem;
    let id = egui::Id::unique("touch-screen");
    if ctx.input(|i| i.any_touches()) {
        ctx.data_mut(|d| d.insert_temp(id, true));
    }
    matches!(ctx.os(), OperatingSystem::IOS | OperatingSystem::Android)
        || ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false)
}

/// How far either side of a dock's edge it can be taken hold of to resize
/// the dock: a finger needs more than egui's few points for a mouse. (On
/// the dock's side, that is: out over the canvas, the canvas is on top.)
pub fn grab_radius(ctx: &egui::Context, default: f32) -> f32 {
    if touch_screen(ctx) {
        default.max(12.0)
    } else {
        default
    }
}

/// The grabber on a dock's resizable edge (at `x`, along `ys`) on a touch
/// screen: a short pill that shows where to drag, brighter while it's
/// dragged. (With a mouse, the edge lights up when hovered instead.) Only
/// shown; the panel's own handle (`handle`) does the resizing.
pub fn paint_grabber(ui: &egui::Ui, x: f32, ys: egui::Rangef, handle: egui::Id) {
    if !touch_screen(ui.ctx()) {
        return;
    }
    let p = pal_ui(ui);
    let (hot, held) = ui
        .ctx()
        .read_response(handle)
        .map_or((false, false), |r| (r.hovered(), r.dragged()));
    let color = if held {
        p.accent
    } else if hot {
        p.secondary
    } else {
        p.tertiary.gamma_multiply(0.8)
    };
    let size = Vec2::new(if hot || held { 5.0 } else { 4.0 }, 36.0);
    let pill = Rect::from_center_size(Pos2::new(x, ys.center()), size);
    // Over the docks and the canvas both, not clipped to either.
    let painter = ui.painter().with_clip_rect(ui.ctx().content_rect());
    painter.rect_filled(pill.expand(1.0), 3.5, p.dock);
    painter.rect_filled(pill, size.x / 2.0, color);
}

/// The room a row's command place takes (Show Trims and Stops), and so how
/// much wider a panel is made for them.
pub const COMMANDS_W: f32 = 20.0;

/// A floating (or flyout) panel's width: the Agent's conversation is wider.
pub fn float_w(p: PanelId) -> f32 {
    match p {
        PanelId::Agent => 330.0,
        // Room for X and Y (W and H) with the reference point (the lock)
        // beside them, on one line.
        PanelId::Transform => FLOAT_W + 40.0,
        _ => FLOAT_W,
    }
}

/// How near the window's side (points; on the left, past the tool strip)
/// a dragged panel opens an empty dock there to drop into.
const DOCK_EDGE: f32 = 32.0;

/// An on/off item in a panel's menu: its words where the other items'
/// are, a box at the far right with a tick when it's on, and the whole
/// row to click.
pub(crate) fn menu_toggle(ui: &mut egui::Ui, on: &mut bool, label: &str) -> egui::Response {
    // (A menu's items fill its width; this one asks for room at the right
    // for the box, beyond its words.)
    let words = egui::WidgetText::from(label)
        .into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button)
        .size()
        .x;
    let pad = ui.spacing().button_padding.x;
    let size = ui.spacing().icon_width;
    let resp = ui.add(egui::Button::new(label).min_size(Vec2::new(words + 2.0 * pad + 3.0 * size, 0.0)));
    if resp.clicked() {
        *on = !*on;
    }
    let r = Rect::from_center_size(
        egui::pos2(
            resp.rect.right() - pad - size / 2.0,
            resp.rect.center().y,
        ),
        Vec2::splat(size),
    );
    let v = ui.visuals().widgets.inactive;
    ui.painter()
        .rect(r, v.corner_radius, v.bg_fill, v.bg_stroke, egui::StrokeKind::Inside);
    if *on {
        icons::paint(ui.painter(), r.shrink(2.0), Icon::Check, ui.visuals().strong_text_color());
    }
    let state = *on;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, state, label));
    resp
}

/// Panel interaction that isn't saved: the open flyout, a panel being
/// dragged, and where things were drawn this frame (for dropping).
#[derive(Default)]
pub struct DockUi {
    pub flyout: Option<PanelId>,
    /// Window › Reset Panels was chosen: the docks go back to the widths
    /// they start at when next drawn.
    pub reset_widths: bool,
    /// What ZigZag does after each object of its own accord, and the
    /// plan that's of: see `Studio::planned_after`.
    planned_after: Option<(u64, std::rc::Rc<PlannedAfter>)>,
    /// Objects (uids) an agent's batch set a cut, a stop or a join on,
    /// and the order listed when the first was: `Studio::apply_agent_pins`.
    pub(crate) agent_pins: Vec<usize>,
    pub(crate) agent_pin_listed: Option<(Vec<usize>, Vec<usize>)>,
    /// A panel's menu held open for a screenshot (capture mode's
    /// `ZIGZAG_CAPTURE_SHOW=agent-menu`).
    pub peek_menu: Option<PanelId>,
    /// The first row's After menu held open for a screenshot (capture
    /// mode's `ZIGZAG_CAPTURE_SHOW=row-command`).
    pub peek_command: bool,
    /// Every text's letters listed, for a screenshot (capture mode's
    /// `ZIGZAG_CAPTURE_SHOW=letters`).
    pub peek_letters: bool,
    /// A row's command place is pointed at (or its bar is open): what
    /// the thread does there, to light up on the canvas this frame.
    pub link_shown: Option<Link>,
    drag: Option<PanelDrag>,
    /// Panels drawn this frame: (where, which, whole panel rect).
    drawn: Vec<(Place, PanelId, Rect)>,
    /// The dock columns this frame (left, right).
    columns: [Option<Rect>; 2],
    /// A dock offered to the panel being dragged (left, right): from when
    /// the pointer comes to that edge of the window, while it stays in the
    /// dock. An empty dock opens then; a floating panel docks only then.
    offered: [bool; 2],
    /// Where the panel being drawn lives.
    pub(crate) current: Option<Place>,
    /// The height set for the docked panel being drawn, when it's the
    /// Layers list (which takes it as its list's height; other panels
    /// scroll in theirs, by `body_max`).
    pub(crate) set_h: Option<f32>,
    /// The docked panel being drawn is held at its height (`body_max`)
    /// whatever is in it: the Stitch panel.
    body_fixed: bool,
    /// How tall the docked Stitch panel's body is with all of a fill's
    /// settings in it, as last laid out (none yet: `STITCH_H`): with its
    /// advanced ones put away, and with them showing.
    stitch_fill_h: [Option<f32>; 2],
    /// The layout those are for (Compact, narrow), and what they were in
    /// the others: a fill's settings are laid out again in each.
    stitch_fill_key: (bool, bool),
    stitch_fill_kept: std::collections::HashMap<(bool, bool), [Option<f32>; 2]>,
    /// More (or Less: it's open) for the foot of the scrolling panel
    /// being drawn, and which panels had one there last frame.
    foot_more: Option<(&'static str, bool)>,
    had_foot: [bool; N],
    /// What the Layers panel's body has besides its list (its buttons, its
    /// padding), as last drawn.
    layers_overhead: [f32; 2],
    /// How tall all the Layers list's rows are together.
    layers_rows_h: [f32; 2],
    /// How tall each panel's body would be with nothing holding it in
    /// (by lead), as last drawn: the most its edge is dragged to.
    natural: [f32; N],
    /// A panel's bottom edge being dragged: whose, and its body's height
    /// when the drag began.
    height_drag: Option<(PanelId, f32, Option<f32>)>,
    /// The Layers rows' pictures of their objects.
    pub(crate) thumbs: crate::thumbs::Thumbs,
    /// Height of each dock column (for sizing the Layers list).
    pub(crate) column_h: [f32; 2],
    /// The panel being drawn sits in a rounded window (floating, flyout).
    pub(crate) in_window: bool,
    /// In a window: how tall the panel's body may be, scrolling under its
    /// header (which stays put) past that.
    pub(crate) body_max: Option<f32>,
    /// The most height a floating panel or flyout being shown has room
    /// for (the Agent's keeps to it, whatever height it was given).
    pub(crate) window_max: Option<f32>,
    /// The tab group being drawn: its lead and the tabs showing.
    tabs: Option<(PanelId, Vec<PanelId>)>,
    /// The Agent panel's whole height when it's pinned to the bottom of
    /// the dock being drawn.
    pub(crate) pinned_h: Option<f32>,
    /// The next panel header drawn is the first in this dock's column: it
    /// carries the dock's « / » (collapse to icons), at its right end.
    collapse_btn: Option<Place>,
    /// Layers being dragged to another place in the sewing order: the
    /// objects (by uid), and what the copy at the pointer says.
    pub(crate) layer_drag: Option<(Vec<usize>, String, Option<String>)>,
    pub(crate) image_drag: Option<String>,
    /// The Sequence panel's color blocks that are closed (each known by
    /// the uid of the first object it sews).
    pub(crate) closed_blocks: std::collections::HashSet<String>,
    /// Texts (uids) whose letters are listed under them.
    pub(crate) open_texts: std::collections::HashSet<usize>,
    /// Each open text's letters as sewn, and the plan that's of (see
    /// `Studio::letter_visits`).
    letters: std::collections::HashMap<usize, (u64, std::rc::Rc<Vec<LetterVisit>>)>,
    /// Its color blocks, as worked out for the frame being drawn.
    seq_runs: Vec<SeqRun>,
    /// Its objects in the order last listed from a plan of the document
    /// as it was then (by uid): what's listed while a plan is behind.
    pub(crate) sequence_listed: Vec<usize>,
    /// The Layers list being drawn or acted on is the Sequence panel's.
    pub(crate) in_sequence: bool,
    /// The layers being dragged are the Sequence panel's rows.
    drag_in_sequence: bool,
}

#[derive(Clone, Copy)]
struct PanelDrag {
    id: PanelId,
    /// Pointer offset from the panel header's top-left.
    grab: Vec2,
    /// The whole group moves (dragged by its header), not one tab.
    whole: bool,
}

/// Where a dragged panel would land.
#[derive(Clone, Copy, Debug, PartialEq)]
enum DropAt {
    /// In a dock, before a panel (or at the end).
    Dock(Place, Option<PanelId>),
    /// Into a panel's tab group.
    Tab(PanelId),
    Float,
}

impl PanelId {
    pub fn icon(self) -> Icon {
        match self {
            PanelId::Objects => Icon::Layers,
            PanelId::Stitch => Icon::Stitch,
            PanelId::Transform => Icon::Transform,
            PanelId::Lettering => Icon::Text,
            PanelId::Threads => Icon::Swatches,
            PanelId::Document => Icon::Page,
            PanelId::Agent => Icon::Sparkle,
            PanelId::Sequence => Icon::Layers,
        }
    }

    /// The name a saved layout knows the panel by. (The Layers panel was
    /// called Objects once, and layouts saved then still say so.)
    fn key(self) -> &'static str {
        match self {
            PanelId::Objects => "Objects",
            p => p.title(),
        }
    }

    /// Its name, in English: a saved layout's key too, so translated where
    /// it's shown (`tr(id.title())`).
    pub fn title(self) -> &'static str {
        match self {
            PanelId::Objects => "Layers",
            PanelId::Stitch => "Stitch",
            PanelId::Transform => "Transform",
            PanelId::Lettering => "Lettering",
            PanelId::Threads => "Threads",
            PanelId::Document => "Document",
            PanelId::Agent => "Agent",
            PanelId::Sequence => "Sequence",
        }
    }
    pub(crate) fn index(self) -> usize {
        ALL.iter().position(|&p| p == self).unwrap()
    }
}

#[derive(Clone, PartialEq)]
pub struct DockState {
    pub left: bool,
    pub right: bool,
    hidden: [bool; N],
    collapsed: [bool; N],
    /// The Threads panel shows a palette to click (its menu's Show Palette).
    /// Off by default: the thread picker has the same palettes.
    pub show_palette: bool,
    /// Layers lists what's sewn first at the top (its menu's List in Sewing
    /// Order; View › Sewing Order is the numbers on the canvas),
    /// as the Threads panel does and embroidery software's object lists.
    /// Off by default: what's on top is at the top, as in Illustrator.
    pub layers_sewing_order: bool,
    /// Every Sequence row shows what the thread does after its object
    /// all the time (the panel's menu, or a click on its count of
    /// trims). Off: what the person set, and the rest for the row that's
    /// pointed at or selected.
    pub sequence_commands: bool,
    /// The same for the Layers panel's rows.
    pub layers_commands: bool,
    /// The Stitch panel keeps its stitch types to one row, the rest
    /// behind "…" (its menu's Auto-Adjust); off, they all show, wrapping.
    pub stitch_types_collapse: bool,
    /// The stitch types' order in the Stitch panel, as dragged there (every
    /// type; empty for the usual order). Kept until Window › Reset Panels.
    pub stitch_order: Vec<Kind>,
    /// The floating Agent panel steps out of the way when you click the
    /// canvas or pick another tool (its menu's Auto-Hide); the
    /// Agent button brings it back. On by default.
    pub agent_auto_hide: bool,
    /// The AI features are off (see `ai`): there's no Agent panel, however
    /// it was left. That's kept for when they're on, and this isn't saved.
    pub without_agent: bool,
    /// Where each panel lives.
    pub place: [Place; N],
    /// Panel order within the docks.
    pub order: Vec<PanelId>,
    /// Bottom-left corners of floating panels (so one collapses down to
    /// its header where it was, not up): `IN_THE_CORNER` until moved.
    pub float_at: [Pos2; N],
    /// Each dock (left, right) collapsed to a strip of icons.
    pub iconic: [bool; 2],
    /// Tab groups: the panel each one is a tab of (the group's lead), and
    /// each lead's tab in front.
    pub tab_of: [Option<PanelId>; N],
    pub active: [Option<PanelId>; N],
    /// The contextual task bar under the selection.
    pub task_bar: bool,
    /// How much of its dock the Agent panel takes (it sits at the bottom).
    pub agent_share: f32,
    /// The floating Agent panel's height (its top edge drags it taller).
    pub agent_float_h: f32,
    /// How tall each docked panel's body is (by its group's lead), once
    /// its bottom edge has been dragged; `None`: as tall as what's in it
    /// (a double click on the edge puts that back).
    pub heights: [Option<f32>; N],
    /// The unit lengths are shown in (View › Units).
    pub units: crate::units::Unit,
    /// Where the layout is remembered between launches (`None`: not saved).
    path: Option<std::path::PathBuf>,
}

fn default_place(p: PanelId) -> Place {
    match p {
        // The conversation floats in the canvas's lower left (see
        // `IN_THE_CORNER`). (Tests keep it docked, as the dock tests
        // expect.) Everything else is on the right.
        PanelId::Agent if cfg!(test) => Place::Left,
        PanelId::Agent => Place::Float,
        _ => Place::Right,
    }
}

/// A floating Agent panel's height at first, and the least it's dragged to.
pub const AGENT_FLOAT_H: f32 = 400.0;
/// The least a docked panel's body is dragged to.
const PANEL_MIN_H: f32 = 48.0;
/// The docked Stitch panel's height until a fill's settings have been laid
/// out and measured (`DockUi::stitch_fill_h`): about what they come to.
const STITCH_H: f32 = 444.0;
/// How tall the place for More is, under a panel that scrolls.
const FOOT_H: f32 = theme::MORE_H + theme::space::XS;
/// How much of a docked panel's bottom edge takes hold of its height.
const PANEL_EDGE: f32 = 5.0;
/// A panel dragged to within this of all that's in it takes all of it.
const PANEL_SNAP: f32 = 36.0;
const AGENT_FLOAT_MIN: f32 = 220.0;

/// A floating panel's place until it's moved: its lower-left corner in the
/// canvas's (wherever that is as the window changes size). Where a panel
/// goes when it's floated from its menu, and the Agent's at first. Not
/// finite, so not saved.
const IN_THE_CORNER: Pos2 = Pos2::new(f32::INFINITY, f32::INFINITY);

impl Default for DockState {
    fn default() -> Self {
        // Tests start without the Agent panel, so the others have the
        // whole dock (its own tests open it).
        let mut hidden = [false; N];
        hidden[PanelId::Agent.index()] = cfg!(test);
        // The Sequence panel is a tab beside Layers.
        let mut tab_of = [None; N];
        tab_of[PanelId::Sequence.index()] = Some(PanelId::Objects);
        DockState {
            left: true,
            right: true,
            hidden,
            collapsed: [false; N],
            show_palette: false,
            layers_sewing_order: false,
            sequence_commands: false,
            layers_commands: false,
            stitch_types_collapse: true,
            stitch_order: Vec::new(),
            agent_auto_hide: true,
            without_agent: false,
            units: Default::default(),
            place: ALL.map(default_place),
            order: ALL.to_vec(),
            float_at: [IN_THE_CORNER; N],
            iconic: [false, false],
            tab_of,
            // (The Sequence in front of Layers to begin with: the list
            // embroidery software opens on, the order things are sewn in.
            // A layout that's been saved keeps the tab it had.)
            active: {
                let mut active = [None; N];
                active[PanelId::Objects.index()] = Some(PanelId::Sequence);
                active
            },
            task_bar: true,
            agent_share: 0.55,
            agent_float_h: AGENT_FLOAT_H,
            heights: [None; N],
            path: None,
        }
    }
}

fn layout_file() -> Option<std::path::PathBuf> {
    config_file("panels.json")
}

/// A settings file in ZigZag's folder (Application Support on a Mac,
/// AppData on Windows).
pub(crate) fn config_file(name: &str) -> Option<std::path::PathBuf> {
    Some(config_dir()?.join(name))
}

/// ZigZag's settings folder. The first time it's missing and one it used
/// to have is there (the app used to be called Threadline, and on Windows
/// it was kept under `.config` when started from a shell that sets HOME),
/// that one is moved over, so sessions, panel layouts and palettes come
/// along.
fn config_dir() -> Option<std::path::PathBuf> {
    use std::sync::OnceLock;
    static DIR: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let os = if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Other
        };
        let (new, old) = config_dirs(os, |k| std::env::var_os(k))?;
        if !new.exists()
            && let Some(old) = old.iter().find(|d| d.is_dir())
        {
            // Best effort: if the move fails the app simply starts fresh.
            let _ = std::fs::rename(old, &new);
        }
        Some(new)
    })
    .clone()
}

#[derive(Clone, Copy)]
enum Os {
    Mac,
    Windows,
    Other,
}

/// ZigZag's settings folder on `os`, with the environment `env`, and the
/// folders it used to be kept in (most likely first).
///
/// Windows sets no HOME (only shells such as Git Bash do), so the folder
/// there is in AppData: whether the app is started from Explorer or from
/// a shell, it's the same one. XDG_CONFIG_HOME, where it's set, comes
/// first everywhere but on a Mac.
fn config_dirs(
    os: Os,
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<(std::path::PathBuf, Vec<std::path::PathBuf>)> {
    use std::path::PathBuf;
    let var = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    match os {
        Os::Mac => {
            let base = var("HOME")?.join("Library/Application Support");
            Some((base.join("ZigZag"), vec![base.join("threadline")]))
        }
        Os::Windows => {
            if let Some(base) = var("XDG_CONFIG_HOME") {
                return Some((base.join("zigzag"), vec![base.join("threadline")]));
            }
            let base = var("APPDATA")
                .or_else(|| Some(var("USERPROFILE")?.join("AppData").join("Roaming")))?;
            let mut old = Vec::new();
            for name in ["zigzag", "threadline"] {
                for home in [var("HOME"), var("USERPROFILE")].into_iter().flatten() {
                    let d = home.join(".config").join(name);
                    if !old.contains(&d) {
                        old.push(d);
                    }
                }
            }
            old.push(base.join("threadline"));
            Some((base.join("ZigZag"), old))
        }
        Os::Other => {
            let base = var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?;
            Some((base.join("zigzag"), vec![base.join("threadline")]))
        }
    }
}

impl DockState {
    /// The panel layout from last time (or the default), saved from now on.
    pub fn load() -> DockState {
        Self::load_from(layout_file())
    }

    fn load_from(path: Option<std::path::PathBuf>) -> DockState {
        let mut d = DockState {
            path: path.clone(),
            ..DockState::default()
        };
        let Some(v) = path
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        else {
            return d;
        };
        d.left = v["left"].as_bool().unwrap_or(true);
        d.right = v["right"].as_bool().unwrap_or(true);
        d.show_palette = v["show_palette"].as_bool().unwrap_or(false);
        d.layers_sewing_order = v["layers_sewing_order"].as_bool().unwrap_or(false);
        d.sequence_commands = v["sequence_trims_always"].as_bool().unwrap_or(false);
        d.layers_commands = v["layers_trims_always"].as_bool().unwrap_or(false);
        d.stitch_types_collapse = v["stitch_types_collapse"].as_bool().unwrap_or(true);
        d.stitch_order = v["stitch_order"]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|n| n.as_str())
                    .filter_map(|n| ALL_KINDS.iter().copied().find(|k| kind_name(*k) == n))
                    .collect()
            })
            .unwrap_or_default();
        d.agent_auto_hide = v["agent_auto_hide"].as_bool().unwrap_or(true);
        d.units = v["units"]
            .as_str()
            .and_then(crate::units::Unit::named)
            .unwrap_or_default();
        d.task_bar = v["task_bar"].as_bool().unwrap_or(true);
        d.agent_share = v["agent_share"].as_f64().unwrap_or(0.55).clamp(0.15, 0.95) as f32;
        d.agent_float_h = v["agent_float_h"]
            .as_f64()
            .map_or(AGENT_FLOAT_H, |h| (h as f32).clamp(AGENT_FLOAT_MIN, 4000.0));
        for (k, id) in ALL.iter().enumerate() {
            let e = &v["panels"][id.key()];
            d.hidden[k] = e["hidden"].as_bool().unwrap_or(false);
            d.collapsed[k] = e["collapsed"].as_bool().unwrap_or(false);
            d.heights[k] = e["height"]
                .as_f64()
                .map(|h| (h as f32).clamp(PANEL_MIN_H, 4000.0));
            d.place[k] = match e["place"].as_str() {
                Some("left") => Place::Left,
                Some("right") => Place::Right,
                Some("float") => Place::Float,
                _ => default_place(*id),
            };
            // (Saved by its bottom; an older file's "y", its top, is left
            // for the corner.)
            if let (Some(x), Some(y)) = (e["x"].as_f64(), e["bottom"].as_f64()) {
                d.float_at[k] = Pos2::new(x as f32, y as f32);
            }
        }
        let mut order: Vec<PanelId> = v["order"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| ALL.iter().copied().find(|p| Some(p.key()) == t.as_str()))
            .collect();
        for p in ALL {
            if !order.contains(&p) {
                order.push(p);
            }
        }
        d.order = order;
        // A layout saved before the Agent panel: the Layers list moves to
        // the top of the right dock, and the Agent has the left to itself.
        if v["panels"].get("Agent").is_none() {
            d.place[PanelId::Objects.index()] = Place::Right;
            d.place[PanelId::Agent.index()] = Place::Left;
            d.order.retain(|&p| p != PanelId::Objects);
            d.order.insert(0, PanelId::Objects);
            d.left = true;
        }
        d.iconic = [
            v["iconic"]["left"].as_bool().unwrap_or(false),
            v["iconic"]["right"].as_bool().unwrap_or(false),
        ];
        let by_title = |t: Option<&str>| ALL.iter().copied().find(|p| Some(p.key()) == t);
        for (k, id) in ALL.iter().enumerate() {
            let e = &v["panels"][id.key()];
            d.tab_of[k] = by_title(e["tab_of"].as_str()).filter(|l| l != id);
            d.active[k] = by_title(e["active"].as_str());
        }
        // A layout saved before the Sequence panel: it's a tab of Layers.
        if v["panels"].get("Sequence").is_none() {
            let (seq, layers) = (PanelId::Sequence.index(), PanelId::Objects);
            let lead = d.lead_of(layers);
            d.tab_of[seq] = Some(lead);
            // (Where its lead is, as a tab is: in its dock, or its window.)
            d.place[seq] = d.place[lead.index()];
            d.float_at[seq] = d.float_at[lead.index()];
            d.hidden[seq] = d.hidden[layers.index()];
        }
        // A lead can't itself be a tab of another: flatten.
        for k in 0..ALL.len() {
            if let Some(l) = d.tab_of[k]
                && d.tab_of[l.index()].is_some()
            {
                d.tab_of[k] = None;
            }
        }
        for k in 0..ALL.len() {
            if let Some(l) = d.tab_of[k] {
                d.place[k] = d.place[l.index()];
            }
        }
        d
    }

    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        let panels: serde_json::Map<String, serde_json::Value> = ALL
            .iter()
            .enumerate()
            .map(|(k, id)| {
                (
                    id.key().to_string(),
                    serde_json::json!({
                        "hidden": self.hidden[k],
                        "collapsed": self.collapsed[k],
                        "height": self.heights[k],
                        "place": self.place[k].key(),
                        "x": self.float_at[k].x,
                        "bottom": self.float_at[k].y,
                        "tab_of": self.tab_of[k].map(|l| l.key()),
                        "active": self.active[k].map(|a| a.key()),
                    }),
                )
            })
            .collect();
        let v = serde_json::json!({
            "left": self.left,
            "right": self.right,
            "show_palette": self.show_palette,
            "layers_sewing_order": self.layers_sewing_order,
            "sequence_trims_always": self.sequence_commands,
            "layers_trims_always": self.layers_commands,
            "stitch_types_collapse": self.stitch_types_collapse,
            "stitch_order": self.stitch_order.iter().map(|k| kind_name(*k)).collect::<Vec<_>>(),
            "agent_auto_hide": self.agent_auto_hide,
            "units": self.units.suffix(),
            "task_bar": self.task_bar,
            "agent_share": self.agent_share,
            "agent_float_h": self.agent_float_h,
            "panels": panels,
            "order": self.order.iter().map(|p| p.key()).collect::<Vec<_>>(),
            "iconic": { "left": self.iconic[0], "right": self.iconic[1] },
        });
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = zigzag::safe_write::write(path, serde_json::to_string_pretty(&v).unwrap_or_default().as_bytes());
    }
}

impl DockState {
    pub fn visible(&self, p: PanelId) -> bool {
        !self.hidden[p.index()] && !self.lacks(p)
    }
    /// Whether there's no panel `p` to show at all.
    fn lacks(&self, p: PanelId) -> bool {
        p == PanelId::Agent && self.without_agent
    }
    pub fn toggle(&mut self, p: PanelId) {
        if self.lacks(p) {
            return;
        }
        let i = p.index();
        self.hidden[i] = !self.hidden[i];
        if !self.hidden[i] {
            self.collapsed[i] = false;
            match self.place[i] {
                Place::Left => self.left = true,
                Place::Right => self.right = true,
                Place::Float => {}
            }
        }
    }

    pub fn place_of(&self, p: PanelId) -> Place {
        self.place[p.index()]
    }

    /// Move panel `p` to `to`, before panel `before` (or at the end). A
    /// group's lead takes its tabs along; a tab leaves its group.
    pub fn move_panel(&mut self, p: PanelId, to: Place, before: Option<PanelId>) {
        if self.tab_of[p.index()].is_some() {
            self.separate(p);
        }
        let group = self.members(p);
        let before = before.filter(|b| !group.contains(b));
        self.order.retain(|x| !group.contains(x));
        let at = before
            .and_then(|b| self.order.iter().position(|&x| x == b))
            .unwrap_or(self.order.len());
        for (k, &q) in group.iter().enumerate() {
            self.order.insert(at + k, q);
            self.place[q.index()] = to;
        }
        // Moving a hidden panel shows it; a group moved by a showing tab
        // keeps its hidden lead hidden.
        if group.iter().all(|q| self.hidden[q.index()]) {
            self.hidden[p.index()] = false;
        }
        match to {
            Place::Left => self.left = true,
            Place::Right => self.right = true,
            Place::Float => {}
        }
    }

    /// The group a panel leads or belongs to.
    pub fn lead_of(&self, p: PanelId) -> PanelId {
        self.tab_of[p.index()].unwrap_or(p)
    }

    /// A group's panels: its lead, then its tabs in panel order.
    pub fn members(&self, lead: PanelId) -> Vec<PanelId> {
        let mut v = vec![lead];
        v.extend(
            self.order
                .iter()
                .copied()
                .filter(|&q| self.tab_of[q.index()] == Some(lead)),
        );
        v
    }

    /// Put panel `p` (and its own tabs, if it leads a group) into the group
    /// of `onto`, in front.
    pub fn join_tab(&mut self, p: PanelId, onto: PanelId) {
        let lead = self.lead_of(onto);
        if self.lead_of(p) == lead {
            return;
        }
        let moving = if self.tab_of[p.index()].is_none() {
            self.members(p)
        } else {
            vec![p]
        };
        for q in moving {
            self.tab_of[q.index()] = Some(lead);
            self.place[q.index()] = self.place[lead.index()];
            // (Not a panel there isn't: that's as it was left.)
            if !self.lacks(q) {
                self.hidden[q.index()] = false;
            }
            // Tabs follow their lead in the order.
            self.order.retain(|&x| x != q);
            let after = self
                .order
                .iter()
                .rposition(|&x| self.lead_of(x) == lead)
                .map_or(self.order.len(), |i| i + 1);
            self.order.insert(after, q);
        }
        self.active[lead.index()] = Some(p);
    }

    /// Take panel `p` out of its group (a lead hands the group to its next tab).
    pub fn separate(&mut self, p: PanelId) {
        if self.tab_of[p.index()].take().is_some() {
            return;
        }
        let followers: Vec<PanelId> = self.members(p).into_iter().skip(1).collect();
        if let Some((&new, rest)) = followers.split_first() {
            self.tab_of[new.index()] = None;
            for &q in rest {
                self.tab_of[q.index()] = Some(new);
            }
            self.float_at[new.index()] = self.float_at[p.index()];
            // The one leaving steps aside rather than covering the group.
            self.float_at[p.index()] = self.float_at[p.index()] + Vec2::new(28.0, 28.0);
            self.collapsed[new.index()] = self.collapsed[p.index()];
            let front = self.active[p.index()].take().filter(|a| *a != p);
            self.active[new.index()] = front;
        }
    }

    /// Back to the standard layout (Window › Reset Panels). The Agent
    /// panel goes back to its place too, but isn't opened, or closed.
    pub fn reset_layout(&mut self) {
        let path = self.path.take();
        let (show_palette, units) = (self.show_palette, self.units);
        let (layers_sewing_order, agent_auto_hide) = (self.layers_sewing_order, self.agent_auto_hide);
        let without_agent = self.without_agent;
        let stitch_types_collapse = self.stitch_types_collapse;
        let sequence_commands = self.sequence_commands;
        let layers_commands = self.layers_commands;
        let mut hidden = DockState::default().hidden;
        hidden[PanelId::Agent.index()] = self.hidden[PanelId::Agent.index()];
        *self = DockState {
            path,
            hidden,
            show_palette,
            layers_sewing_order,
            sequence_commands,
            layers_commands,
            stitch_types_collapse,
            agent_auto_hide,
            without_agent,
            units,
            ..DockState::default()
        };
    }
    pub fn collapsed(&self, p: PanelId) -> bool {
        self.collapsed[p.index()]
    }

    /// Show panel `p` open: unhidden, its group expanded with it in front,
    /// its dock on.
    pub fn reveal(&mut self, p: PanelId) {
        if self.lacks(p) {
            return;
        }
        let lead = self.lead_of(p);
        self.hidden[p.index()] = false;
        self.collapsed[lead.index()] = false;
        if lead != p {
            self.active[lead.index()] = Some(p);
        }
        match self.place[lead.index()] {
            Place::Left => self.left = true,
            Place::Right => self.right = true,
            Place::Float => {}
        }
    }
}

impl Studio {
    /// The name a panel's header shows: the Agent's is the agent's own
    /// ("Claude Code", "Codex").
    pub fn panel_name(&self, p: PanelId) -> &'static str {
        if p == PanelId::Agent {
            if self.agent.setup_page() { tr("Setup") } else { self.agent.kind.name() }
        } else {
            tr(p.title())
        }
    }
}

/// Where a panel's open/closed animation lives (the same in any dock).
fn body_id(lead: PanelId) -> egui::Id {
    egui::Id::unique(("panel-body", lead.index()))
}

/// The height of a panel header.
pub const HEADER_H: f32 = 26.0;

impl Studio {
    /// A panel: a header bar that collapses it, then its body.
    fn panel(
        &mut self,
        ui: &mut egui::Ui,
        id: PanelId,
        body: impl FnOnce(&mut Studio, &mut egui::Ui),
    ) {
        self.panel_with(ui, id, None, body);
    }

    /// A panel whose header also shows `detail`: (what it's showing, a
    /// figure on the right), like the Stitch panel's object and stitch count.
    fn panel_with(
        &mut self,
        ui: &mut egui::Ui,
        id: PanelId,
        detail: Option<(String, String)>,
        body: impl FnOnce(&mut Studio, &mut egui::Ui),
    ) {
        if !self.dock.visible(id) {
            return;
        }
        let tabs = self.dock_ui.tabs.clone();
        // A group collapses and moves as one, by its lead.
        let key = tabs.as_ref().map_or(id, |t| t.0);
        let p = pal_ui(ui);
        let (rect, resp) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), 26.0),
            Sense::click_and_drag(),
        );
        // Drag the header to move the panel (or the whole group).
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(at) = ui.input(|i| i.pointer.press_origin())
        {
            self.begin_panel_drag(key, rect, at, true);
        }
        if resp.hovered() && !resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                tr!("{panel} panel", panel = tr(id.title())),
            )
        });
        if let Some((what, figure)) = &detail {
            resp.clone().on_hover_text(format!("{what} · {figure}"));
        }
        // The first panel in a dock holds the dock's « / » at its right end,
        // so the dock needs no bar of its own.
        let collapse_side = if self.dock_ui.in_window {
            None
        } else {
            self.dock_ui.collapse_btn.take()
        };
        let inset = if collapse_side.is_some() { 24.0 } else { 0.0 };
        let painter = ui.painter();
        // In a floating window the header follows its rounded top corners.
        let corners = if self.dock_ui.in_window {
            egui::CornerRadius {
                nw: 8,
                ne: 8,
                sw: 0,
                se: 0,
            }
        } else {
            egui::CornerRadius::ZERO
        };
        painter.rect_filled(rect, corners, p.header);
        painter.hline(
            rect.x_range(),
            rect.top() + 0.5,
            Stroke::new(1.0, p.separator),
        );
        painter.hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(1.0, p.separator),
        );
        // Alone in a dock there's nothing to make room for: it can't be
        // collapsed (no chevron, no Collapse in its menu).
        let alone = tabs.is_none()
            && !self.dock_ui.in_window
            && match self.dock_ui.current {
                Some(side @ (Place::Left | Place::Right)) => self.panels_in(side).len() == 1,
                _ => false,
            };
        if alone && self.dock.collapsed(key) {
            self.dock.collapsed[key.index()] = false;
        }
        let collapsed = self.dock.collapsed(key);
        if !alone {
            let chev = Rect::from_center_size(
                Pos2::new(rect.left() + 14.0, rect.center().y),
                Vec2::splat(9.0),
            );
            icons::paint(
                painter,
                chev,
                if collapsed {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronDown
                },
                p.secondary,
            );
        }
        let title_x = rect.left() + if alone { 12.0 } else { 26.0 };
        let title = match &tabs {
            // "Agent: Claude Code ⌄": the name picks the agent.
            None if id == PanelId::Agent => {
                let font = egui::FontId::proportional(12.0);
                let a = painter.text(
                    Pos2::new(title_x, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    tr("Agent:"),
                    font.clone(),
                    p.secondary,
                );
                let n = painter.text(
                    Pos2::new(a.right() + 4.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    self.panel_name(PanelId::Agent),
                    font,
                    p.text,
                );
                let chev = Rect::from_center_size(
                    Pos2::new(n.right() + 9.0, rect.center().y + 1.0),
                    Vec2::splat(8.0),
                );
                icons::paint(painter, chev, Icon::ChevronDown, p.secondary);
                a.union(chev)
            }
            None => painter.text(
                Pos2::new(title_x, rect.center().y),
                egui::Align2::LEFT_CENTER,
                self.panel_name(id),
                egui::FontId::proportional(12.0),
                p.text,
            ),
            Some((lead, members)) => {
                // One tab per panel: click to bring it to the front, drag
                // it out of the group.
                let mut x = rect.left() + 24.0;
                let mut last = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::ZERO);
                for &t in members {
                    let galley = ui.painter().layout_no_wrap(
                        self.panel_name(t).to_string(),
                        egui::FontId::proportional(12.0),
                        p.text,
                    );
                    let tab = Rect::from_min_max(
                        Pos2::new(x, rect.top() + 3.0),
                        Pos2::new(x + galley.size().x + 16.0, rect.bottom()),
                    );
                    let front = t == id;
                    let tresp = ui.interact(
                        tab,
                        ui.make_persistent_id(("panel-tab", lead.index(), t.index())),
                        Sense::click_and_drag(),
                    );
                    tresp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::Tab,
                            true,
                            front,
                            tr!("{panel} tab", panel = tr(t.title())),
                        )
                    });
                    if front {
                        let r = egui::CornerRadius {
                            nw: 5,
                            ne: 5,
                            sw: 0,
                            se: 0,
                        };
                        ui.painter().rect_filled(tab, r, p.dock);
                    } else if tresp.hovered() {
                        let r = egui::CornerRadius {
                            nw: 5,
                            ne: 5,
                            sw: 0,
                            se: 0,
                        };
                        ui.painter().rect_filled(tab, r, p.hover);
                    }
                    ui.painter().galley(
                        Pos2::new(tab.left() + 8.0, tab.center().y - galley.size().y / 2.0),
                        galley,
                        if front { p.text } else { p.secondary },
                    );
                    if tresp.clicked() {
                        self.dock.active[lead.index()] = Some(t);
                        self.dock.collapsed[lead.index()] = false;
                    }
                    if tresp.drag_started_by(egui::PointerButton::Primary)
                        && let Some(at) = ui.input(|i| i.pointer.press_origin())
                    {
                        self.begin_panel_drag(t, tab, at, false);
                    }
                    last = tab;
                    x = tab.right() + 2.0;
                }
                last
            }
        };
        let painter = ui.painter();
        if let Some((what, figure)) = &detail {
            let right = painter.text(
                Pos2::new(rect.right() - 34.0 - inset, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                figure,
                egui::FontId::proportional(11.0),
                p.secondary,
            );
            // The name, cut to fit between the title and the figure.
            let room = (right.left() - title.right() - 22.0).max(0.0);
            let galley = painter.layout(
                what.clone(),
                egui::FontId::proportional(12.0),
                p.secondary,
                f32::INFINITY,
            );
            let mut job = egui::text::LayoutJob::simple_singleline(
                what.clone(),
                egui::FontId::proportional(12.0),
                p.secondary,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            // (With room for hardly a letter, it's left to the hover text.)
            let g = if room < 24.0 {
                painter.layout_no_wrap(String::new(), egui::FontId::proportional(12.0), p.secondary)
            } else if galley.size().x > room {
                painter.layout_job(job)
            } else {
                galley
            };
            painter.galley(
                Pos2::new(title.right() + 8.0, rect.center().y - g.size().y / 2.0),
                g,
                p.secondary,
            );
        }
        // The agent's name opens a small menu of agents.
        let mut picked_agent = false;
        if id == PanelId::Agent && tabs.is_none() {
            let pick = Rect::from_min_max(
                Pos2::new(title.left() - 5.0, rect.top() + 3.0),
                Pos2::new(title.right() + 5.0, rect.bottom() - 3.0),
            );
            let presp = ui.interact(pick, ui.make_persistent_id("agent-pick"), Sense::click());
            presp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Choose Agent"))
            });
            let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&presp));
            if presp.hovered() || open {
                ui.painter().rect_filled(pick, 4.0, p.hover);
            }
            picked_agent = presp.clicked();
            egui::Popup::menu(&presp)
                .align(egui::RectAlign::BOTTOM_START)
                .show(|ui| {
                    ui.set_min_width(150.0);
                    // (A menu's own buttons sit tight to the left: room.)
                    ui.spacing_mut().button_padding = Vec2::new(12.0, 4.0);
                    use crate::agent::AgentKind;
                    // Setup: installing and signing in, for any of them.
                    let setup = self.agent.setup_page();
                    if ui.add(egui::Button::new(tr("Setup")).selected(setup)).clicked() {
                        // (Leaving a sign-in for Setup stops it: Setup can
                        // start another.)
                        if matches!(self.agent.setup.step, crate::agent_setup::Step::SigningIn(_)) {
                            self.agent.setup.cancel();
                        }
                        self.agent.on_setup = true;
                        ui.close();
                    }
                    ui.separator();
                    for k in AgentKind::ALL {
                        if ui
                            .add(egui::Button::new(k.name()).selected(!setup && self.agent.kind == k))
                            .clicked()
                        {
                            self.agent.set_kind(k);
                            ui.close();
                        }
                    }
                });
        }
        // The panel menu, at the right of the header (Illustrator's flyout).
        let mrect = Rect::from_center_size(
            Pos2::new(rect.right() - 16.0 - inset, rect.center().y),
            Vec2::new(22.0, 20.0),
        );
        let mut collapse_clicked = false;
        if let Some(side) = collapse_side {
            let crect = Rect::from_center_size(
                Pos2::new(rect.right() - 16.0, rect.center().y),
                Vec2::new(22.0, 20.0),
            );
            let cresp = ui.interact(
                crect,
                ui.make_persistent_id(("dock-collapse", side.side())),
                Sense::click(),
            );
            cresp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Collapse to Icons"))
            });
            if cresp.hovered() {
                ui.painter().rect_filled(crect, 4.0, p.hover);
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(crect.center(), Vec2::splat(10.0)),
                if side == Place::Left {
                    Icon::ChevronsLeft
                } else {
                    Icon::ChevronsRight
                },
                if cresp.hovered() { p.text } else { p.secondary },
            );
            if cresp.on_hover_text(tr("Collapse to icons")).clicked() {
                self.dock.iconic[side.side()] = true;
                collapse_clicked = true;
            }
        }
        let mresp = ui.interact(
            mrect,
            ui.make_persistent_id(("panel-menu", id.index())),
            Sense::click(),
        );
        mresp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                tr!("{panel} menu", panel = tr(id.title())),
            )
        });
        // (Held open, for a screenshot that only shows it.)
        if self.dock_ui.peek_menu == Some(id)
            && !egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&mresp))
        {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&mresp));
        }
        let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&mresp));
        if mresp.hovered() || open {
            ui.painter().rect_filled(mrect, 4.0, p.hover);
        }
        icons::paint(
            ui.painter(),
            Rect::from_center_size(mrect.center(), Vec2::splat(11.0)),
            Icon::Menu,
            if mresp.hovered() || open {
                p.text
            } else {
                p.secondary
            },
        );
        // The Agent's header: + starts a new chat.
        if id == PanelId::Agent {
            let nrect = Rect::from_center_size(
                Pos2::new(rect.right() - 40.0 - inset, rect.center().y),
                Vec2::new(22.0, 20.0),
            );
            let some = !self.agent.log.is_empty() || self.agent.running();
            let nresp = ui.interact(
                nrect,
                ui.make_persistent_id("agent-new-chat"),
                if some { Sense::click() } else { Sense::hover() },
            );
            nresp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, some, tr("New Chat")));
            if some && nresp.hovered() {
                ui.painter().rect_filled(nrect, 4.0, p.hover);
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(nrect.center(), Vec2::splat(11.0)),
                Icon::Plus,
                if !some {
                    p.tertiary
                } else if nresp.hovered() {
                    p.text
                } else {
                    p.secondary
                },
            );
            if nresp
                .on_hover_text(tr("New chat: the agent forgets this conversation"))
                .clicked()
            {
                self.agent.new_chat();
            }
            // Beside it, the clock: this design's earlier chats.
            let hrect = Rect::from_center_size(
                Pos2::new(rect.right() - 64.0 - inset, rect.center().y),
                Vec2::new(22.0, 20.0),
            );
            let hresp = ui.interact(
                hrect,
                ui.make_persistent_id("agent-history"),
                Sense::click(),
            );
            hresp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Chat History"))
            });
            let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&hresp));
            if hresp.hovered() || open {
                ui.painter().rect_filled(hrect, 4.0, p.hover);
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(hrect.center(), Vec2::splat(12.0)),
                Icon::History,
                if hresp.hovered() || open {
                    p.text
                } else {
                    p.secondary
                },
            );
            let hresp = hresp.on_hover_text(tr("Earlier chats about this design"));
            let mut pick: Option<String> = None;
            egui::Popup::menu(&hresp)
                .align(egui::RectAlign::BOTTOM_END)
                .show(|ui| {
                    ui.set_min_width(280.0);
                    ui.spacing_mut().button_padding = Vec2::new(12.0, 4.0);
                    let chats = self.doc_chats();
                    if chats.is_empty() {
                        ui.label(
                            egui::RichText::new(tr("No earlier chats about this design yet."))
                                .color(p.secondary),
                        );
                    }
                    for m in &chats {
                        let current = self.agent.hist_id.as_deref() == Some(m.id.as_str());
                        let title = if m.title.is_empty() {
                            tr("Untitled chat")
                        } else {
                            &m.title
                        };
                        let text = format!("{title}  ·  {}", m.ago());
                        if ui
                            .add(egui::Button::new(text).selected(current).truncate())
                            .on_hover_text(trn!(
                                "{agent} · {n} line",
                                "{agent} · {n} lines",
                                n = m.entries,
                                agent = m.agent.name()
                            ))
                            .clicked()
                        {
                            pick = Some(m.id.clone());
                            ui.close();
                        }
                    }
                });
            if let Some(id) = pick
                && self.agent.hist_id.as_deref() != Some(id.as_str())
            {
                self.open_chat(&id);
            }
        }
        egui::Popup::menu(&mresp)
            .align(egui::RectAlign::BOTTOM_END)
            .show(|ui| {
                ui.set_min_width(170.0);
                if id == PanelId::Agent {
                    // (Which agent: the name in the header.)
                    if ui.button(tr("New Chat")).clicked() {
                        self.agent.new_chat();
                        ui.close();
                    }
                    // (Floating over the canvas, it can step out of the way.)
                    if self.dock.place_of(key) == Place::Float {
                        if menu_toggle(ui, &mut self.dock.agent_auto_hide, tr("Auto-Hide"))
                            .on_hover_text(tr(
                                "Put the panel away when you click the canvas or pick another tool. The Agent button brings it back, with a dot when there's a reply.",
                            ))
                            .clicked()
                        {
                            ui.close();
                        }
                    }
                    if ui
                        .button(tr("Turn Off AI Features"))
                        .on_hover_text(crate::ai::about_off())
                        .clicked()
                    {
                        self.turn_off_ai(&ui.ctx().clone());
                        ui.close();
                    }
                    ui.separator();
                }
                if id == PanelId::Objects {
                    if menu_toggle(ui, &mut self.dock.layers_sewing_order, tr("List in Sewing Order"))
                        .on_hover_text(tr(
                            "List the layers as they sew, the first at the top. Off: what's on top is at the top, as in Illustrator.",
                        ))
                        .clicked()
                    {
                        ui.close();
                    }
                    self.commands_toggle(ui, id);
                    ui.separator();
                }
                if id == PanelId::Sequence {
                    self.commands_toggle(ui, id);
                    ui.separator();
                    self.sequence_menu_items(ui);
                    ui.separator();
                    if ui
                        .button(tr("Group Colors"))
                        .on_hover_text(tr("Fewer thread changes, without breaking layering"))
                        .clicked()
                    {
                        self.group_colors();
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .button(tr("Collapse All"))
                        .on_hover_text(tr("The color blocks alone"))
                        .clicked()
                    {
                        self.sequence_fold(true);
                        ui.close();
                    }
                    if ui.button(tr("Expand All")).clicked() {
                        self.sequence_fold(false);
                        ui.close();
                    }
                    ui.separator();
                    // (Layers put in their place by hand: back to the
                    // shortest way round.)
                    let kept = self.doc.shapes.iter().any(|s| s.params.keep.is_some());
                    if ui
                        .add_enabled(kept, egui::Button::new(tr("Reset Sequence Order")))
                        .on_hover_text(tr(
                            "Sew layers of one thread the shortest way round again, where you've put them in an order of your own.",
                        ))
                        .clicked()
                    {
                        self.sequence_reset();
                        ui.close();
                    }
                    ui.separator();
                }
                if id == PanelId::Stitch {
                    if menu_toggle(ui, &mut self.dock.stitch_types_collapse, tr("Auto-Adjust"))
                        .on_hover_text(tr(
                            "Keep the stitch types to one row: those that don't fit are behind …. Off: they all show, on more rows.",
                        ))
                        .clicked()
                    {
                        ui.close();
                    }
                    ui.separator();
                }
                if id == PanelId::Threads {
                    if ui
                        .button(tr("Group Colors"))
                        .on_hover_text(tr("Fewer thread changes, without breaking layering"))
                        .clicked()
                    {
                        self.group_colors();
                        ui.close();
                    }
                    ui.separator();
                    if menu_toggle(ui, &mut self.dock.show_palette, tr("Show Palette")).clicked() {
                        ui.close();
                    }
                    let name = self.palettes.name(self.palettes.source);
                    if ui
                        .button(tr!("Match All to {palette}", palette = name))
                        .on_hover_text(tr(
                            "Change every color in the design to the nearest one in this palette",
                        ))
                        .clicked()
                    {
                        self.match_all_to_palette();
                        ui.close();
                    }
                    ui.separator();
                }
                if !alone {
                    if ui
                        .button(if collapsed { tr("Expand") } else { tr("Collapse") })
                        .clicked()
                    {
                        self.dock.collapsed[key.index()] = !collapsed;
                        ui.close();
                    }
                    ui.separator();
                }
                let here = self.dock.place_of(key);
                for (to, label) in [
                    (Place::Left, tr("Dock Left")),
                    (Place::Right, tr("Dock Right")),
                    (Place::Float, tr("Float")),
                ] {
                    if to != here && ui.button(label).clicked() {
                        if to == Place::Float {
                            self.dock.float_at[key.index()] = IN_THE_CORNER;
                        }
                        self.dock.move_panel(key, to, None);
                        self.dock_ui.flyout = None;
                        ui.close();
                    }
                }
                if tabs.is_some()
                    && ui.button(tr!("Separate {panel}", panel = tr(id.title()))).clicked()
                {
                    // Out of the group, just below it.
                    let place = self.dock.place_of(key);
                    let group = self.dock.members(key);
                    let last = self
                        .dock
                        .order
                        .iter()
                        .rposition(|x| group.contains(x))
                        .unwrap_or(0);
                    let next = self.dock.order[last + 1..].iter().copied().find(|&x| {
                        self.dock.tab_of[x.index()].is_none() && self.dock.place_of(x) == place
                    });
                    self.dock.separate(id);
                    self.dock.move_panel(id, place, next);
                    ui.close();
                }
                ui.separator();
                // (Every panel's, as it is in Settings: not this one's.)
                if menu_toggle(ui, &mut self.prefs.compact, tr("Compact Layout"))
                    .on_hover_text(tr(
                        "Compact has slimmer bars, and panels that fit a narrow dock, leaving more of the window to your design.",
                    ))
                    .clicked()
                {
                    self.prefs.save();
                    ui.close();
                }
                ui.separator();
                if ui.button(tr("Hide Panel")).clicked() {
                    self.dock.toggle(id);
                    self.dock_ui.flyout = None;
                    ui.close();
                }
            });
        if resp.clicked() && !mresp.clicked() && !collapse_clicked && !picked_agent && !alone {
            self.dock.collapsed[key.index()] = !collapsed;
        }
        if id == PanelId::Agent && collapsed {
            // Working with the transcript put away: the step and the time
            // after the title (the transcript's own spinner shows otherwise).
            self.paint_agent_header(ui, title, rect);
        }
        // The body opens and closes smoothly.
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            body_id(key),
            !collapsed,
        );
        state.set_open(!collapsed);
        let scroll = self.dock_ui.body_max;
        state.show_body_unindented(ui, |ui| {
            let padded = |s: &mut Studio, ui: &mut egui::Ui| {
                egui::Frame::new()
                    .inner_margin(theme::pad())
                    .show(ui, |ui| {
                        let w = ui.available_width();
                        ui.set_width(w);
                        theme::fitted(ui, w, |ui| body(s, ui));
                    });
            };
            match scroll {
                Some(h) => {
                    // (In a dock, that tall wherever it is in the dock:
                    // see the Layers list.)
                    // (And no taller than what was in it last, or it
                    // would stand open below that.)
                    // (A panel held at one height is that tall whatever
                    // is in it, and scrolls with the wheel for the rest.)
                    let fixed = self.dock_ui.body_fixed;
                    // (More isn't scrolled away: it's under what is.)
                    let k = key.index();
                    let foot = if self.dock_ui.had_foot[k] { FOOT_H } else { 0.0 };
                    let h = (h - foot).max(0.0);
                    let least = if self.dock_ui.in_window {
                        64.0
                    } else if fixed {
                        h
                    } else {
                        h.min((self.dock_ui.natural[k] - foot).max(0.0))
                    };
                    self.dock_ui.foot_more = None;
                    let out = egui::ScrollArea::vertical()
                        .id_salt(("panel-body", key))
                        .max_height(h)
                        .min_scrolled_height(least)
                        // (In a dock the wheel is the dock's, wherever the
                        // pointer is: a panel made short doesn't catch it
                        // on the way past. Its own bar scrolls it.)
                        .scroll_source(egui::scroll_area::ScrollSource {
                            mouse_wheel: self.dock_ui.in_window || fixed,
                            ..Default::default()
                        })
                        .auto_shrink([false, !fixed])
                        .show(ui, |ui| padded(self, ui));
                    let more = self.dock_ui.foot_more.take();
                    if let Some((panel, open)) = more {
                        let size = Vec2::new(ui.available_width(), FOOT_H);
                        let (foot, _) = ui.allocate_exact_size(size, Sense::hover());
                        let at = foot.shrink2(Vec2::new(theme::space::M, 0.0));
                        let clicked = ui
                            .scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
                                theme::more_button(ui, open)
                            })
                            .inner;
                        if clicked {
                            self.prefs.set_fold(&format!("more-{panel}"), !open);
                        }
                    }
                    if more.is_some() != self.dock_ui.had_foot[k] {
                        // (Not shown at the wrong height: laid out again.)
                        self.dock_ui.had_foot[k] = more.is_some();
                        ui.ctx().request_discard("a panel's More");
                    }
                    let foot = if more.is_some() { FOOT_H } else { 0.0 };
                    self.dock_ui.natural[k] = out.content_size.y + foot;
                }
                None => padded(self, ui),
            }
        });
    }

    // ------------------------------------------------------------ left dock

    /// The panels (group leads) in a place, in order, that have something
    /// to show.
    pub fn panels_in(&self, place: Place) -> Vec<PanelId> {
        let mut v: Vec<PanelId> = self
            .dock
            .order
            .iter()
            .copied()
            .filter(|&p| {
                self.dock.tab_of[p.index()].is_none()
                    && self.dock.place_of(p) == place
                    && !self.group_shown(p).is_empty()
            })
            .collect();
        // Lettering comes up its dock while text is selected, as
        // Illustrator brings the Character panel forward: its settings
        // aren't buried under the others. Layers, at the top, stays there:
        // Lettering's under it. (One that's been put above it stays too.)
        if let Some(k) = v.iter().position(|&p| p == PanelId::Lettering)
            && k > 0
        {
            let l = v.remove(k);
            let layers = self.group_shown(v[0]).contains(&PanelId::Objects);
            v.insert(usize::from(layers), l);
        }
        v
    }

    /// The panels of a group that are showing (visible, with something to show).
    pub fn group_shown(&self, lead: PanelId) -> Vec<PanelId> {
        self.dock
            .members(lead)
            .into_iter()
            .filter(|&q| self.dock.visible(q) && self.applies(q))
            .collect()
    }

    /// Every panel showing in a place, tabs included (for icon strips).
    pub fn panels_flat_in(&self, place: Place) -> Vec<PanelId> {
        self.panels_in(place)
            .into_iter()
            .flat_map(|l| self.group_shown(l))
            .collect()
    }

    /// The icons in a place's strip, each with the panels it's for: one
    /// each, but Layers and Sequence, whose icons are the same, have one
    /// between them while they're tabs of one group.
    fn icons_in(&self, place: Place) -> Vec<Vec<PanelId>> {
        let pair = [PanelId::Objects, PanelId::Sequence];
        let mut icons: Vec<Vec<PanelId>> = Vec::new();
        for id in self.panels_flat_in(place) {
            let lead = self.dock.lead_of(id);
            let with = icons.iter_mut().find(|of| {
                pair.contains(&id) && pair.contains(&of[0]) && self.dock.lead_of(of[0]) == lead
            });
            match with {
                Some(of) => of.push(id),
                None => icons.push(vec![id]),
            }
        }
        icons
    }

    /// Lettering only shows with lettering selected.
    fn applies(&self, p: PanelId) -> bool {
        match p {
            PanelId::Lettering => {
                self.sel_indices().len() == 1
                    && self.doc.xml.contains("data-tl-lettering")
                    && self
                        .sel_index()
                        .is_some_and(|i| self.doc.lettering(i).is_some())
            }
            _ => true,
        }
    }

    /// Whether a dock has anything in it (or is a drop target mid-drag).
    pub fn dock_shown(&self, side: Place) -> bool {
        let on = match side {
            Place::Left => self.dock.left,
            _ => self.dock.right,
        };
        on && (!self.panels_in(side).is_empty()
            || (self.dock_ui.drag.is_some() && self.dock_ui.offered[side.side()]))
    }

    /// The color blocks of the objects `of` kept in the order `listed`
    /// (every object, as the Sequence lists them). An object with a cut,
    /// a stop or a join said of it is no longer moved to shorten the
    /// thread's way (see `design::shorten_travel`), which would sew its
    /// block in another order, and put another object after it than the
    /// one the command was meant for. So its block is kept in the order
    /// listed (`keep=1`), as when it's put in order by hand; the other
    /// blocks stay in the document's order.
    pub(crate) fn block_pin(&self, listed: &[usize], of: &[usize]) -> BlockPin {
        let uids = listed.iter().map(|&j| self.doc.shapes[j].uid).collect();
        // (Cap order sews by where things are on the cap, not by the
        // order they're in: there's no order of the document's to keep,
        // and putting it in the order sewn would restack its layers.)
        if self.doc.settings.hat_order {
            return BlockPin { order: Vec::new(), keep: Vec::new(), uids };
        }
        let mut order: Vec<usize> = Vec::with_capacity(listed.len());
        let mut keep: Vec<usize> = Vec::new();
        for (_, mut run) in self.color_runs(listed) {
            if run.len() > 1 && run.iter().any(|j| of.contains(j)) {
                keep.extend(&run);
            } else {
                run.sort_unstable();
            }
            order.extend(run);
        }
        BlockPin { order, keep, uids }
    }

    /// The pins asked for by an agent's steps (`set_object` with a cut,
    /// a stop or a join), made at the end of its batch: the order as it
    /// was listed when the first was set, so a step's objects stay where
    /// the agent saw them. In the batch's undo step.
    pub(crate) fn apply_agent_pins(&mut self) {
        let pins = std::mem::take(&mut self.dock_ui.agent_pins);
        let Some((was, doc_was)) = self.dock_ui.agent_pin_listed.take() else {
            return;
        };
        let at: std::collections::HashMap<usize, usize> =
            self.doc.shapes.iter().enumerate().map(|(i, s)| (s.uid, i)).collect();
        // Moved about by the batch itself (the objects that were there,
        // no longer in the order they were in): the order it left them
        // in is the one it means, and that's what's kept. Else the order
        // listed when the first was set.
        let now: Vec<usize> = doc_was.iter().filter_map(|u| at.get(u).copied()).collect();
        let moved = now.windows(2).any(|w| w[0] > w[1]);
        let mut listed: Vec<usize> = if moved {
            (0..self.doc.shapes.len()).collect()
        } else {
            was.iter().filter_map(|u| at.get(u).copied()).collect()
        };
        let mut seen = vec![false; self.doc.shapes.len()];
        for &i in &listed {
            seen[i] = true;
        }
        listed.extend((0..seen.len()).filter(|&i| !seen[i]));
        let of: Vec<usize> = pins.iter().filter_map(|u| at.get(u).copied()).collect();
        if of.is_empty() {
            return;
        }
        let pin = self.block_pin(&listed, &of);
        if self.structural(|d| { pin.apply(d); Ok(()) }).is_ok() {
            self.dock_ui.sequence_listed = pin.uids;
        }
    }

    /// What the thread does after object `i` (or, `after` false, before
    /// it) in the plan: cut there, or on to the next (from the one
    /// before) by stitches or a jump. None at a block's end (its start),
    /// and for an object that sews nothing.
    pub(crate) fn link_at(&self, i: usize, after: bool) -> Option<Link> {
        let d = &self.design;
        if !self.sequence_planned() {
            return None;
        }
        // Where its stitches end (begin): block, run, and its place among
        // the run's spans.
        let mut at: Option<(usize, usize, usize)> = None;
        'find: for (b, runs) in d.stitch_shapes.iter().enumerate() {
            for (r, spans) in runs.iter().enumerate() {
                for (k, s) in spans.iter().enumerate() {
                    if s.1 == i {
                        at = Some((b, r, k));
                        if !after {
                            break 'find;
                        }
                    }
                }
            }
        }
        let (b, r, k) = at?;
        let runs = &d.blocks.get(b)?.runs;
        let spans = &d.stitch_shapes[b][r];
        let pts = &runs.get(r)?.pts;
        // In one run with its neighbour: sewn on. The way taken, where
        // the plan noted one (travel is the later object's); else the
        // stitch across.
        let sewn = |join: usize| -> Option<Link> {
            let from = join.checked_sub(1)?;
            let to = d
                .travels
                .iter()
                .find(|t| t.block == b && t.run == r && t.from.abs_diff(from) <= 1)
                .map_or(join, |t| t.to.max(join));
            Some(Link::Way(pts.get(from..=to.min(pts.len() - 1))?.to_vec()))
        };
        // Run to run: a cut. (Uncut, a jump: not lit, since the yellow
        // of a connection says it can be taken in hand and reshaped, and
        // a jump can't; its dashed line is on the canvas as it is.)
        let between = |from: &zigzag::design::Run, to: &zigzag::design::Run| -> Option<Link> {
            to.trim_before.then_some(Link::Cut(*from.pts.last()?))
        };
        if after {
            match spans.get(k + 1) {
                Some(next) => sewn(next.0),
                None => between(&runs[r], runs.get(r + 1)?),
            }
        } else if k > 0 {
            sewn(spans[k].0)
        } else {
            between(runs.get(r.checked_sub(1)?)?, &runs[r])
        }
    }

    /// What ZigZag does of its own accord after each object, by the
    /// objects' uids: cuts the thread ([`Self::planned_cuts`]), or sews
    /// it on to the next (the connections the canvas shows: travel
    /// longer than a hop). Worked out once for each plan (not each
    /// frame); while a plan is behind the document, the last one's, so
    /// the marks don't blink off as the list is edited.
    fn planned_after(&mut self) -> std::rc::Rc<PlannedAfter> {
        let fresh = self.dock_ui.planned_after.as_ref().is_some_and(|c| c.0 == self.replans);
        if !fresh && (self.sequence_planned() || self.dock_ui.planned_after.is_none()) {
            let mut made = PlannedAfter::default();
            if self.sequence_planned() {
                // Where each object's stitches end: the block, the run
                // and its place among the run's spans. What comes next
                // there says what the thread does after it.
                let d = &self.design;
                let mut last: std::collections::HashMap<usize, (usize, usize, usize)> =
                    std::collections::HashMap::new();
                for (b, runs) in d.stitch_shapes.iter().enumerate() {
                    for (r, spans) in runs.iter().enumerate() {
                        for (k, s) in spans.iter().enumerate() {
                            last.insert(s.1, (b, r, k));
                        }
                    }
                }
                for (i, (b, r, k)) in last {
                    let (Some(s), Some(block)) = (self.doc.shapes.get(i), d.blocks.get(b)) else {
                        continue;
                    };
                    let then = d.stitch_shapes[b][r].get(k + 1).or_else(|| {
                        d.stitch_shapes[b].get(r + 1).and_then(|spans| spans.first())
                    });
                    if let Some(to) = then.and_then(|span| self.doc.shapes.get(span.1)) {
                        made.next.insert(s.uid, to.uid);
                    }
                    if d.stitch_shapes[b][r].get(k + 1).is_some() {
                        made.sewn.insert(s.uid);
                    } else if let Some(next) = block.runs.get(r + 1) {
                        // (Uncut: a jump, which only a join asks for, and
                        // that shows as the object's own.)
                        if next.trim_before {
                            made.cut.insert(s.uid);
                            let to = d.stitch_shapes[b]
                                .get(r + 1)
                                .and_then(|spans| spans.first())
                                .and_then(|span| self.doc.shapes.get(span.1));
                            if let Some(to) = to {
                                made.cut_by.insert(s.uid, to.uid);
                            }
                        }
                    } else if let Some(next) = d.blocks.get(b + 1) {
                        made.change.insert(s.uid, next.color);
                    } else {
                        made.end = Some(s.uid);
                    }
                }
            }
            self.dock_ui.planned_after = Some((self.replans, std::rc::Rc::new(made)));
        }
        self.dock_ui.planned_after.as_ref().map(|c| c.1.clone()).unwrap_or_default()
    }

    /// The object the thread goes on to from `i` by a route of its own
    /// (`via`, drawn on the canvas, kept with the object it goes to):
    /// where there's one, it's sewn, so it's a run that's been set. None
    /// where it doesn't count, the thread being cut or the machine
    /// stopped between them.
    fn routed_next(&mut self, i: usize) -> Option<usize> {
        let j = self.route_kept(i)?;
        let p = &self.doc.shapes[i].params;
        (p.trim != Some(true)
            && p.stop != Some(true)
            && self.doc.shapes[j].params.trim_before != Some(true))
        .then_some(j)
    }

    /// What's sewn after what is another document's now (one opened, or
    /// another tab in front): none of it is this one's, though the same
    /// numbers name its objects.
    pub(crate) fn forget_planned_after(&mut self) {
        self.dock_ui.planned_after = None;
    }

    /// [`Self::route_kept`], to take the route off: only while the plan
    /// is the document's. What was sewn after `i` before an edit may be
    /// another object now, whose route isn't this one's to take.
    fn route_to_take_off(&mut self, i: usize) -> Option<usize> {
        self.plan_is_current().then(|| self.route_kept(i)).flatten()
    }

    /// The object sewn after `i` that has a route from it, whether it's
    /// sewn by that or cut: what's chosen for after `i` takes its place.
    fn route_kept(&mut self, i: usize) -> Option<usize> {
        let uid = self.doc.shapes.get(i)?.uid;
        let next = *self.planned_after().next.get(&uid)?;
        self.doc
            .shapes
            .iter()
            .position(|s| s.uid == next)
            .filter(|&j| self.doc.shapes[j].params.via.is_some())
    }

    /// The objects ZigZag cuts the thread after without being told to (by
    /// index): the plan's trims within a color block, between one object
    /// and the next. (Not a cut inside one object, a letter's pieces say;
    /// nor one that's set on either object, which shows as set; nor the
    /// end of a block, which its bar shows.)
    #[cfg(test)]
    pub(crate) fn planned_cuts(&self) -> Vec<bool> {
        let mut cuts = vec![false; self.doc.shapes.len()];
        let d = &self.design;
        for (block, shapes) in d.blocks.iter().zip(&d.stitch_shapes) {
            for (r, run) in block.runs.iter().enumerate().skip(1) {
                if !run.trim_before {
                    continue;
                }
                let from = shapes.get(r - 1).and_then(|s| s.last()).map(|s| s.1);
                let to = shapes.get(r).and_then(|s| s.first()).map(|s| s.1);
                let (Some(from), Some(to)) = (from, to) else { continue };
                let (Some(a), Some(b)) = (self.doc.shapes.get(from), self.doc.shapes.get(to)) else {
                    continue;
                };
                if from != to && a.params.trim != Some(true) && b.params.trim_before != Some(true) {
                    cuts[from] = true;
                }
            }
        }
        cuts
    }

    /// The extra width a floating Layers or Sequence panel has for its
    /// rows' place for a cut, a stop or a join.
    fn commands_room(&self, id: PanelId) -> f32 {
        if matches!(id, PanelId::Objects | PanelId::Sequence) { COMMANDS_W } else { 0.0 }
    }

    /// How wide panel `id` is out of the docks, floating or opened from its
    /// icon: in the Compact layout, as the right dock starts, so what's in
    /// it is fitted as it is there. (Not the Agent's conversation.)
    fn window_w(&self, id: PanelId) -> f32 {
        let agent = id == PanelId::Agent || self.group_shown(id).contains(&PanelId::Agent);
        if self.prefs.compact && !agent {
            crate::app::RIGHT_DOCK_NARROWEST
        } else {
            float_w(id) + self.commands_room(id)
        }
    }

    /// Always Show Trims, in the Layers and the Sequence panels' menus
    /// (each its own).
    fn commands_toggle(&mut self, ui: &mut egui::Ui, id: PanelId) {
        let on = if id == PanelId::Sequence {
            &mut self.dock.sequence_commands
        } else {
            &mut self.dock.layers_commands
        };
        if menu_toggle(ui, on, tr("Always Show Trims"))
            .on_hover_text(tr(
                "Show on every row, all the time, what the thread does after its object: cut, sewn on, jumped, stopped. Off: the ones you set, and the rest for the row you point at or select.",
            ))
            .clicked()
        {
            self.dock.save();
            ui.close();
        }
    }

    pub fn dock_iconic(&self, side: Place) -> bool {
        self.dock.iconic[side.side()]
    }

    /// One panel, header and body.
    fn show_panel(&mut self, ui: &mut egui::Ui, id: PanelId, place: Place) {
        self.dock_ui.current = Some(place);
        let top = ui.cursor().top();
        // A tab group shows one header with a tab each, and its front tab.
        let lead = self.dock.lead_of(id);
        let shown = self.group_shown(lead);
        let id = if shown.len() > 1 {
            let front = self.dock.active[lead.index()]
                .filter(|a| shown.contains(a))
                .unwrap_or(shown[0]);
            self.dock_ui.tabs = Some((lead, shown));
            front
        } else {
            shown.first().copied().unwrap_or(id)
        };
        // In a dock (not a window, a flyout, or the Agent at the foot of
        // one, which has its own divider), a panel is as tall as its
        // bottom edge was dragged to: the Layers list itself that tall,
        // any other panel scrolling within it.
        let docked =
            place != Place::Float && !self.dock_ui.in_window && self.dock_ui.pinned_h.is_none();
        let set = self.dock.heights[lead.index()].filter(|_| docked);
        // (The Sequence panel is the Layers list as it's sewn: a list too,
        // as tall as the same edge was dragged to when they share a panel.)
        let list = matches!(id, PanelId::Objects | PanelId::Sequence);
        // The Stitch panel keeps one height whatever is selected: what's
        // in it changes with the stitch type (a satin has twice a fill's
        // settings), and a panel that grew and shrank with it would move
        // every panel under it at each click on a layer. It scrolls for
        // what doesn't fit, and stands open under what's shorter.
        // (With nothing selected, or objects of several stitch types, it
        // has no settings, and is as tall as what it has: the panels under
        // it are in reach, not below a big empty space.)
        // (One height with its advanced settings put away and another with
        // them showing, as they are now: More changes it once drawn.)
        let rows_shown = self.stitch_rows_shown();
        let fixed = id == PanelId::Stitch
            && docked
            && self.sel_index().is_some()
            && !self.several_kinds();
        if id == PanelId::Stitch && docked {
            // (As wide as its settings will be: see `theme::fitted`.)
            let w = ui.available_width() - theme::pad().sum().x;
            let key = (self.prefs.compact, w < theme::NARROW_W);
            let d = &mut self.dock_ui;
            if d.stitch_fill_key != key {
                // (Not measured in this one yet: as they were, until a
                // fill's selected, rather than a height for neither.)
                let was = d.stitch_fill_h;
                d.stitch_fill_kept.insert(d.stitch_fill_key, was);
                d.stitch_fill_key = key;
                d.stitch_fill_h = d.stitch_fill_kept.get(&key).copied().unwrap_or(was);
            }
        }
        let set = if fixed {
            // (Its own height if its edge was dragged; else a fill's
            // settings exactly, as they were last laid out: no bar to
            // scroll a fill's by a few points.)
            // (With the advanced ones put away, no fill's yet: no taller
            // than what's in it, or it would stand open above More.)
            let usual = match self.dock_ui.natural[lead.index()] {
                now if rows_shown == 0 && now > 0.0 => STITCH_H.min((now + PANEL_EDGE).ceil() + 1.0),
                _ => STITCH_H,
            };
            Some(set.unwrap_or(self.dock_ui.stitch_fill_h[rows_shown].unwrap_or(usual)))
        } else {
            // (A height no less than what's in a panel of settings holds
            // nothing in: it's as tall as that, as if no height were set.)
            set.filter(|h| list || *h + 1.0 < self.dock_ui.natural[lead.index()])
        };
        if list {
            self.dock_ui.set_h = set;
        } else if let Some(h) = set {
            // (Less the strip at its foot that's dragged for its height:
            // what's cut off there would be under it otherwise.)
            self.dock_ui.body_max = Some(h - PANEL_EDGE);
            self.dock_ui.body_fixed = fixed;
        }
        match id {
            PanelId::Stitch => {
                let d = self.stitch_header();
                self.panel_with(ui, id, d, |s, ui| s.stitch_body(ui));
                crate::profile::mark("d:stitch");
            }
            PanelId::Transform => {
                self.panel(ui, id, |s, ui| s.transform_body(ui));
                crate::profile::mark("d:transform");
            }
            PanelId::Lettering => {
                self.panel(ui, id, |s, ui| {
                    if let Some(i) = s.sel_index() {
                        s.lettering_panel(ui, i);
                    }
                });
                crate::profile::mark("d:lettering");
            }
            PanelId::Threads => {
                self.panel(ui, id, |s, ui| s.threads_body(ui));
                crate::profile::mark("d:threads");
            }
            PanelId::Document => {
                self.panel(ui, id, |s, ui| s.document_body(ui));
                crate::profile::mark("d:document");
            }
            PanelId::Objects => {
                self.panel(ui, id, |s, ui| s.objects_body(ui, false));
                crate::profile::mark("d:objects");
            }
            PanelId::Sequence => {
                self.panel(ui, id, |s, ui| s.objects_body(ui, true));
                crate::profile::mark("d:sequence");
            }
            PanelId::Agent => {
                self.panel(ui, id, |s, ui| s.agent_body(ui));
                crate::profile::mark("d:agent");
            }
        }
        self.dock_ui.tabs = None;
        if set.is_some() && !list && !self.dock.collapsed(lead) {
            ui.allocate_exact_size(
                Vec2::new(ui.available_width(), PANEL_EDGE),
                Sense::hover(),
            );
        }
        let r = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
        self.dock_ui.drawn.push((place, lead, r));
        if docked {
            self.dock_ui.set_h = None;
            if set.is_some() && !list {
                self.dock_ui.body_max = None;
                self.dock_ui.body_fixed = false;
            }
            // How tall a fill's settings are, for the Stitch panel's own
            // height: what's in it now, when it's showing one fill's. (It
            // differs with the interface's size, and between Basic and
            // Advanced.)
            if fixed
                && self.sel_indices().len() == 1
                && self.sel_index().is_some_and(|i| {
                    let s = &self.doc.shapes[i];
                    s.params.kind.unwrap_or(Kind::Fill) == Kind::Fill
                })
                && !self.dock.collapsed(lead)
            {
                let all = (self.dock_ui.natural[lead.index()] + PANEL_EDGE).ceil() + 1.0;
                if all > PANEL_MIN_H {
                    self.dock_ui.stitch_fill_h[rows_shown] = Some(all);
                }
            }
            self.panel_edge(ui, lead, id, r, set, fixed);
        }
    }

    /// The bottom edge of a docked panel (`lead`'s group, `front` showing,
    /// drawn in `r`): drag it for the panel's height, double-click it to
    /// have the panel as tall as what's in it again (the Stitch panel, as
    /// tall as it is to begin with). `fixed`: it's held at its height,
    /// whatever's in it. (After VectorCraft's
    /// dividers between docked panels; here the dock scrolls as a whole,
    /// so the panels below move rather than give way.)
    fn panel_edge(
        &mut self,
        ui: &mut egui::Ui,
        lead: PanelId,
        front: PanelId,
        r: Rect,
        set: Option<f32>,
        fixed: bool,
    ) {
        let k = lead.index();
        let open = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            body_id(lead),
            !self.dock.collapsed(lead),
        )
        .openness(ui.ctx());
        if self.dock.collapsed(lead) || open < 1.0 || self.dock_ui.drag.is_some() {
            return;
        }
        let body_h = r.height() - HEADER_H;
        // (A list is as tall as it's made; anything else, no taller than
        // what's in it.)
        let list = matches!(front, PanelId::Objects | PanelId::Sequence);
        if set.is_none() || list {
            self.dock_ui.natural[k] = body_h;
        }
        // (Within the panel's margins, as what's in it is.)
        let bar = Rect::from_x_y_ranges(
            r.shrink2(Vec2::new(theme::space::M, 0.0)).x_range(),
            (r.bottom() - PANEL_EDGE)..=r.bottom(),
        );
        let resp = ui.interact(
            bar,
            ui.make_persistent_id(("panel-height", lead)),
            Sense::click_and_drag(),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Splitter,
                true,
                tr!("{panel} panel height", panel = tr(front.title())),
            )
        });
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            ui.painter().hline(
                r.x_range(),
                r.bottom() - 1.0,
                Stroke::new(2.0, pal_ui(ui).accent),
            );
        }
        if resp.drag_started() {
            self.dock_ui.height_drag = Some((lead, body_h, self.dock.heights[k]));
        }
        if let Some((whose, from, was)) = self.dock_ui.height_drag
            && whose == lead
        {
            if resp.dragged() {
                let moved = ui.input(|i| {
                    i.pointer
                        .press_origin()
                        .zip(i.pointer.interact_pos())
                        .map_or(0.0, |(a, b)| b.y - a.y)
                });
                let want = from + moved;
                // Near all of what's in it, it takes all of it, rather
                // than scroll for the sake of a few points: a list at
                // that height, anything else fitted again (and so
                // growing with what's in it).
                // (The Stitch panel, held at one height: any height, as
                // a list has, with all of what's in it now to snap to.)
                self.dock.heights[k] = if list || fixed {
                    let full = if list {
                        // (Of the list in front: Layers', or the Sequence's.)
                        let of = usize::from(front == PanelId::Sequence);
                        self.dock_ui.layers_rows_h[of] + self.dock_ui.layers_overhead[of]
                    } else {
                        self.dock_ui.natural[k] + PANEL_EDGE
                    };
                    let most = self.dock_ui.column_h.iter().copied().fold(0.0, f32::max);
                    Some(if (want - full).abs() <= PANEL_SNAP {
                        full
                    } else {
                        want.clamp(PANEL_MIN_H, most.max(PANEL_MIN_H))
                    })
                } else if want >= self.dock_ui.natural[k] - PANEL_SNAP {
                    // (The Stitch panel with no settings in it: a height
                    // that's for when it has them, as it was.)
                    was.filter(|h| front == PanelId::Stitch && *h + 1.0 >= self.dock_ui.natural[k])
                } else {
                    Some(want.max(PANEL_MIN_H))
                };
            } else {
                self.dock_ui.height_drag = None;
            }
        }
        if resp.double_clicked() {
            self.dock.heights[k] = None;
        }
        resp.on_hover_text(tr("Drag to set this panel's height; double-click to fit what's in it"));
    }

    /// A dock: its panels in a column, or (collapsed) a strip of icons.
    pub fn dock_column(&mut self, ui: &mut egui::Ui, side: Place) {
        let p = pal_ui(ui);
        self.dock_ui.columns[side.side()] = Some(ui.max_rect());
        self.dock_ui.column_h[side.side()] = ui.max_rect().height();
        let ids = self.panels_in(side);
        if self.dock_iconic(side) {
            // A header-high bar over the icons holding » / « (expand), level
            // with the headers beside it.
            let (bar, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), HEADER_H), Sense::hover());
            ui.painter().rect_filled(bar, 0.0, p.header);
            ui.painter().hline(
                bar.x_range(),
                bar.bottom() - 0.5,
                Stroke::new(1.0, p.separator),
            );
            let b = Rect::from_center_size(bar.center(), Vec2::new(22.0, 20.0));
            let resp = ui.interact(
                b,
                ui.make_persistent_id(("dock-expand", side.side())),
                Sense::click(),
            );
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Expand Panels"))
            });
            if resp.hovered() {
                ui.painter().rect_filled(b, 4.0, p.hover);
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(b.center(), Vec2::splat(10.0)),
                if side == Place::Left {
                    Icon::ChevronsRight
                } else {
                    Icon::ChevronsLeft
                },
                if resp.hovered() { p.text } else { p.secondary },
            );
            if resp.on_hover_text(tr("Expand the panels")).clicked() {
                self.dock.iconic[side.side()] = false;
                self.dock_ui.flyout = None;
            }
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = theme::space::XS;
                ui.add_space(theme::space::S);
                for of in self.icons_in(side) {
                    let id = of[0];
                    let lead = self.dock.lead_of(id);
                    let on = self.dock_ui.flyout.is_some_and(|f| of.contains(&f));
                    let name = of.iter().map(|q| tr(q.title())).collect::<Vec<_>>().join(" · ");
                    // Click for the flyout; drag to move the panel elsewhere.
                    let (rect, r) =
                        ui.allocate_exact_size(Vec2::splat(30.0), Sense::click_and_drag());
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, on, &name)
                    });
                    let bg = if on {
                        Some(if p.dark {
                            Color32::from_rgb(70, 70, 74)
                        } else {
                            Color32::from_rgb(222, 222, 224)
                        })
                    } else if r.is_pointer_button_down_on() {
                        Some(p.pressed)
                    } else if r.hovered() {
                        Some(p.hover)
                    } else {
                        None
                    };
                    if let Some(bg) = bg {
                        ui.painter().rect_filled(rect, 6.0, bg);
                    }
                    // (As the tool strip's buttons draw theirs: `icon_button`.)
                    icons::paint(
                        ui.painter(),
                        rect.shrink(rect.width() * 0.22),
                        id.icon(),
                        if on { p.accent } else { p.secondary },
                    );
                    // (For each of its panels: a flyout opens beside its own.)
                    self.dock_ui.drawn.extend(of.iter().map(|&q| (side, q, rect)));
                    if r.drag_started_by(egui::PointerButton::Primary)
                        && let Some(at) = ui.input(|i| i.pointer.press_origin())
                    {
                        // (Two panels' icon takes them both, with their group.)
                        let whole = of.len() > 1;
                        self.begin_panel_drag(if whole { lead } else { id }, rect, at, whole);
                    }
                    if r.on_hover_text(&name).clicked() {
                        // A tab opens with its group, itself in front (of
                        // two with one icon, the one that was last).
                        let front = self.dock.active[lead.index()]
                            .filter(|a| of.contains(a))
                            .unwrap_or(id);
                        self.dock_ui.flyout = if on { None } else { Some(front) };
                        self.dock.active[lead.index()] = Some(front);
                    }
                }
            });
            return;
        }
        // The Agent's group sits at the bottom of the dock, the rest above
        // it (scrolling on their own), a divider between to share the height.
        let pinned = ids
            .iter()
            .copied()
            .find(|&l| self.group_shown(l).contains(&PanelId::Agent));
        let rest: Vec<PanelId> = ids.iter().copied().filter(|&l| Some(l) != pinned).collect();
        ui.spacing_mut().item_spacing.y = 0.0;
        let total = ui.available_height();
        const DIVIDER: f32 = 7.0;
        let mut top_h = total;
        let mut block = None;
        if let Some(lead) = pinned {
            let full = if rest.is_empty() {
                total
            } else {
                (total * self.dock.agent_share)
                    .clamp(200.0_f32.min(total), (total - 120.0).max(200.0))
            };
            // Collapsing it gives the others the room back, smoothly.
            let open = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                body_id(lead),
                !self.dock.collapsed(lead),
            )
            .openness(ui.ctx());
            let h = HEADER_H + (full - HEADER_H) * open;
            if !rest.is_empty() {
                top_h = (total - h - DIVIDER).max(0.0);
            }
            block = Some((lead, full));
        }
        // The first panel's header carries the dock's « / ».
        self.dock_ui.collapse_btn = Some(side);
        if !rest.is_empty() || pinned.is_none() {
            egui::ScrollArea::vertical()
                .id_salt(("dock", side.side()))
                .auto_shrink([false, false])
                .max_height(top_h)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for id in rest {
                        self.show_panel(ui, id, side);
                    }
                    if self.dock_ui.drag.is_some() {
                        // Room to drop at the end of the column.
                        ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 60.0),
                            Sense::hover(),
                        );
                    }
                });
            if let Some((lead, _)) = block {
                // The divider: drag it to give the Agent more or less room.
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), DIVIDER), Sense::drag());
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Splitter, true, tr("Agent panel divider"))
                });
                let on = resp.hovered() || resp.dragged();
                if on && !self.dock.collapsed(lead) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                }
                ui.painter().hline(
                    r.x_range(),
                    r.center().y,
                    Stroke::new(
                        if on { 2.0 } else { 1.0 },
                        if on { p.accent } else { p.separator },
                    ),
                );
                if resp.dragged() && !self.dock.collapsed(lead) && total > 0.0 {
                    let share = self.dock.agent_share - resp.drag_delta().y / total;
                    self.dock.agent_share = share.clamp(0.15, 0.95);
                }
            }
        }
        if let Some((lead, full)) = block {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.dock_ui.pinned_h = Some(full);
            self.show_panel(ui, lead, side);
            self.dock_ui.pinned_h = None;
        }
        // (Nothing in the dock to carry it: an empty dock mid-drag.)
        self.dock_ui.collapse_btn = None;
    }

    /// Panels outside the docks: floating ones, and the flyout from an icon strip.
    pub fn floating_panels(&mut self, ctx: &egui::Context) {
        // (How many wait in the corner so far: each a step from the last.)
        let mut cornered = 0.0;
        for id in self.panels_in(Place::Float) {
            let canvas = if self.canvas_rect.is_positive() {
                self.canvas_rect
            } else {
                ctx.content_rect()
            };
            let mut at = self.dock.float_at[id.index()];
            if !at.is_finite() {
                // In the canvas's lower left, a little in from its edges.
                // (A second one there steps up and across, so neither
                // hides the other's header.)
                at = canvas.left_bottom()
                    + Vec2::new(theme::space::M, -theme::space::M)
                    + Vec2::new(24.0, -(HEADER_H + 4.0)) * cornered;
                cornered += 1.0;
            }
            // Never down over the bar under the canvas (the player).
            let within = Rect::from_min_max(
                ctx.content_rect().min,
                Pos2::new(ctx.content_rect().right(), canvas.bottom()),
            );
            // (By its bottom: collapsed, its header stays where it ended.)
            egui::Area::new(egui::Id::unique(("float-panel", id.index())))
                .order(egui::Order::Middle)
                .pivot(egui::Align2::LEFT_BOTTOM)
                .fixed_pos(at)
                .constrain_to(within)
                .show(ctx, |ui| {
                    let frame = egui::Frame::popup(ui.style())
                        .inner_margin(egui::Margin::ZERO)
                        .corner_radius(8)
                        .show(ui, |ui| {
                            ui.set_width(self.window_w(id));
                            ui.spacing_mut().item_spacing.y = 0.0;
                            // Its body scrolls under its header, short of
                            // the window's top (it's placed by its bottom). (Not the Agent's: its
                            // conversation scrolls on its own.)
                            if !self.group_shown(id).contains(&PanelId::Agent) {
                                let room = (at.y - ctx.content_rect().top() - 24.0)
                                    .max(HEADER_H + 120.0);
                                // (All of it, not last frame's size: see the
                                // flyout's.)
                                ui.set_max_height(room);
                                self.dock_ui.body_max = Some(room - HEADER_H);
                            }
                            // (The Agent's own height, never more than the
                            // window has above its bottom: a height set in
                            // a bigger window would put its header, and the
                            // edge that resizes it, off the top.)
                            self.dock_ui.window_max =
                                Some((at.y - ctx.content_rect().top() - 8.0).max(AGENT_FLOAT_MIN));
                            self.dock_ui.in_window = true;
                            self.show_panel(ui, id, Place::Float);
                            self.dock_ui.in_window = false;
                            self.dock_ui.body_max = None;
                            self.dock_ui.window_max = None;
                        })
                        .response
                        .rect;
                    // The Agent's top edge takes hold to make it taller or
                    // shorter (it's placed by its bottom, which stays put).
                    let lead = self.dock.lead_of(id);
                    if self.group_shown(id).contains(&PanelId::Agent)
                        && !self.dock.collapsed[lead.index()]
                    {
                        let grab = grab_radius(ui.ctx(), 3.0);
                        let edge = Rect::from_x_y_ranges(
                            frame.x_range().shrink(10.0),
                            egui::Rangef::new(frame.top() - grab, frame.top() + grab),
                        );
                        let r = ui.interact(edge, egui::Id::unique("agent-float-height"), Sense::drag());
                        if r.hovered() || r.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                        }
                        if r.dragged() {
                            let room = (frame.bottom() - ctx.content_rect().top() - 8.0)
                                .max(AGENT_FLOAT_MIN);
                            self.dock.agent_float_h = (self.dock.agent_float_h
                                - r.drag_delta().y)
                                .clamp(AGENT_FLOAT_MIN, room);
                        }
                    }
                });
        }
        // The flyout beside an icon strip.
        let Some(id) = self.dock_ui.flyout else {
            return;
        };
        let place = self.dock.place_of(id);
        let side_iconic = place != Place::Float && self.dock_iconic(place);
        let anchor = self
            .dock_ui
            .drawn
            .iter()
            .find(|(pl, p, _)| *p == id && *pl == place)
            .map(|x| x.2);
        let (Some(anchor), true) = (anchor, side_iconic) else {
            self.dock_ui.flyout = None;
            return;
        };
        let (pivot, pos) = match place {
            Place::Left => (
                egui::Align2::LEFT_TOP,
                Pos2::new(anchor.right() + theme::space::S, anchor.top()),
            ),
            _ => (
                egui::Align2::RIGHT_TOP,
                Pos2::new(anchor.left() - theme::space::S, anchor.top()),
            ),
        };
        let max_h = (ctx.content_rect().bottom() - pos.y - 40.0).max(200.0);
        let area = egui::Area::new(egui::Id::unique("panel-flyout"))
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(pos)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::ZERO)
                    .corner_radius(8)
                    .show(ui, |ui| {
                        ui.set_width(self.window_w(id));
                        // All the height it may take, not just last frame's
                        // (an area's room is the size it was): it shrinks to
                        // what's in it, and grows when that does, as a panel
                        // opened in it.
                        ui.set_max_height(max_h);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        // Its header stays put; the body scrolls under it.
                        self.dock_ui.body_max = Some(max_h - HEADER_H);
                        self.dock_ui.window_max = Some(max_h);
                        self.dock_ui.in_window = true;
                        self.show_panel(ui, id, place);
                        self.dock_ui.in_window = false;
                        self.dock_ui.body_max = None;
                        self.dock_ui.window_max = None;
                    });
            });
        // A click elsewhere closes it (not one in its own menus).
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p) && !anchor.contains(p))
        });
        if outside && !egui::Popup::is_any_open(ctx) {
            self.dock_ui.flyout = None;
        }
    }

    /// Where a dragged panel would land if dropped at `pos`: on another
    /// panel's header (into its tab group), in a dock before a panel, or
    /// floating.
    fn drop_target(&self, pos: Pos2, d: PanelDrag) -> DropAt {
        let own = if d.whole {
            self.dock.lead_of(d.id)
        } else {
            d.id
        };
        // (A panel floating on its own follows the pointer: its own header
        // is always under it, and says nothing about where it's going.)
        let floating = self.dock.place_of(d.id) == Place::Float
            && (d.whole || self.dock.members(self.dock.lead_of(d.id)).len() == 1);
        // Another panel's header (an icon in a strip counts as one): into
        // its group. Its own group's header leaves things as they are.
        for (_, lead, r) in &self.dock_ui.drawn {
            if floating && self.dock.lead_of(*lead) == own {
                continue;
            }
            let header = Rect::from_min_size(r.min, Vec2::new(r.width(), r.height().min(26.0)));
            // Its top edge inserts above it instead (an icon has no edge).
            let edge = if r.height() > 30.0 { 7.0 } else { 0.0 };
            if header.contains(pos) && pos.y > header.top() + edge {
                return DropAt::Tab(self.dock.lead_of(*lead));
            }
        }
        for side in [Place::Left, Place::Right] {
            // (A floating panel docks from that edge of the window, not
            // wherever it's moved over a dock: see `offered`.)
            if floating && !self.dock_ui.offered[side.side()] {
                continue;
            }
            let over = self.dock_ui.columns[side.side()].is_some_and(|r| {
                r.contains(pos) || (floating && self.floating_rect(pos, d).is_some_and(|f| f.intersects(r)))
            });
            if over {
                let before = self
                    .dock_ui
                    .drawn
                    .iter()
                    .filter(|(pl, p, _)| *pl == side && *p != own)
                    .find(|(_, _, r)| pos.y < r.center().y)
                    .map(|x| x.1);
                return DropAt::Dock(side, before);
            }
        }
        DropAt::Float
    }

    /// Where a panel floating on its own is while it's dragged with the
    /// pointer at `pos` (it follows the pointer). None for one that isn't.
    fn floating_rect(&self, pos: Pos2, d: PanelDrag) -> Option<Rect> {
        let own = self.dock.lead_of(d.id);
        let alone = self.dock.place_of(d.id) == Place::Float
            && (d.whole || self.dock.members(own).len() == 1);
        if !alone {
            return None;
        }
        let (_, _, r) = self
            .dock_ui
            .drawn
            .iter()
            .find(|(pl, p, _)| *pl == Place::Float && self.dock.lead_of(*p) == own)?;
        Some(Rect::from_min_size(pos - d.grab, r.size()))
    }

    /// Start dragging a panel by its header.
    fn begin_panel_drag(&mut self, id: PanelId, header: Rect, pointer: Pos2, whole: bool) {
        self.dock_ui.drag = Some(PanelDrag {
            id,
            grab: pointer - header.min,
            whole,
        });
        self.dock_ui.flyout = None;
    }

    /// Feedback while a panel is dragged, and the drop. Call after the
    /// panels are drawn.
    pub fn panel_drag(&mut self, ctx: &egui::Context) {
        // Each frame starts with a fresh record of where panels were drawn.
        let Some(d) = self.dock_ui.drag else {
            self.dock_ui.drawn.clear();
            self.dock_ui.columns = [None, None];
            return;
        };
        let (pos, down) = ctx.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down()));
        let Some(pos) = pos else {
            self.dock_ui.drag = None;
            self.dock_ui.offered = [false; 2];
            return;
        };
        // An empty dock opens only at the window's edge, not wherever the
        // panel goes: a floating panel can be moved anywhere over the
        // canvas without the dock opening under it.
        // A floating panel's own edge counts too: over the tool strip, or
        // at the window's right side (the pointer is mid-header, far in).
        let window = ctx.content_rect();
        let panel = self.floating_rect(pos, d);
        for side in [Place::Left, Place::Right] {
            let tools = crate::chrome::bars(&ctx).tools;
            let at_edge = match side {
                Place::Left => {
                    pos.x < window.left() + tools + DOCK_EDGE
                        || panel.is_some_and(|r| r.left() < window.left() + tools)
                }
                _ => {
                    pos.x > window.right() - DOCK_EDGE
                        || panel.is_some_and(|r| r.right() > window.right())
                }
            };
            let inside = self.dock_ui.columns[side.side()].is_some_and(|r| {
                r.contains(pos) || panel.is_some_and(|f| f.intersects(r))
            });
            let k = side.side();
            self.dock_ui.offered[k] = at_edge || (self.dock_ui.offered[k] && inside);
        }
        let target = self.drop_target(pos, d);
        let pal = crate::theme::pal(ctx);
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("panel-drag"),
        ));
        // Whether the dragged panel floats on its own already (it then just
        // follows the pointer).
        let floats_alone = self.dock.place_of(d.id) == Place::Float
            && (d.whole || self.dock.members(self.dock.lead_of(d.id)).len() == 1);
        match target {
            DropAt::Float => {
                if floats_alone {
                    let lead = self.dock.lead_of(d.id);
                    self.dock.float_at[lead.index()] = self
                        .floating_rect(pos, d)
                        .map_or(pos - d.grab, |r| r.left_bottom());
                } else {
                    let r = Rect::from_min_size(pos - d.grab, Vec2::new(self.window_w(d.id), 26.0));
                    painter.rect_filled(r, 6.0, pal.accent.gamma_multiply(0.25));
                    painter.rect_stroke(
                        r,
                        6.0,
                        Stroke::new(1.0, pal.accent),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        r.left_center() + Vec2::new(10.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        tr(d.id.title()),
                        egui::FontId::proportional(12.0),
                        pal.text,
                    );
                }
            }
            DropAt::Tab(lead) => {
                // The header it would join, outlined.
                if lead != self.dock.lead_of(d.id)
                    && let Some((_, _, r)) = self.dock_ui.drawn.iter().find(|x| x.1 == lead)
                {
                    let header =
                        Rect::from_min_size(r.min, Vec2::new(r.width(), r.height().min(26.0)));
                    painter.rect_filled(header, 4.0, pal.accent.gamma_multiply(0.2));
                    painter.rect_stroke(
                        header,
                        4.0,
                        Stroke::new(2.0, pal.accent),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            DropAt::Dock(side, before) => {
                let own = self.dock.lead_of(d.id);
                let col = self.dock_ui.columns[side.side()].unwrap_or(Rect::NOTHING);
                let y = match before {
                    Some(b) => self
                        .dock_ui
                        .drawn
                        .iter()
                        .find(|x| x.0 == side && x.1 == b)
                        .map(|x| x.2.top())
                        .unwrap_or(col.top()),
                    None => self
                        .dock_ui
                        .drawn
                        .iter()
                        .filter(|x| x.0 == side && x.1 != own)
                        .map(|x| x.2.bottom())
                        .fold(col.top() + 20.0, f32::max),
                };
                painter.line_segment(
                    [
                        Pos2::new(col.left() + 4.0, y),
                        Pos2::new(col.right() - 4.0, y),
                    ],
                    Stroke::new(3.0, pal.accent),
                );
            }
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        if !down {
            self.dock_ui.drag = None;
            self.dock_ui.offered = [false; 2];
            match target {
                DropAt::Tab(lead) => {
                    if lead != self.dock.lead_of(d.id) {
                        if !d.whole {
                            self.dock.separate(d.id);
                        }
                        self.dock.join_tab(d.id, lead);
                    }
                }
                DropAt::Float if floats_alone => {}
                DropAt::Float => {
                    if !d.whole {
                        self.dock.separate(d.id);
                    }
                    // (As tall as it was in the dock: its top where it's
                    // dropped.)
                    let h = self
                        .dock_ui
                        .drawn
                        .iter()
                        .find(|x| x.1 == d.id)
                        .map_or(HEADER_H, |x| x.2.height());
                    self.dock.float_at[d.id.index()] = pos - d.grab + Vec2::new(0.0, h);
                    self.dock.move_panel(d.id, Place::Float, None);
                }
                DropAt::Dock(side, before) => {
                    if !d.whole {
                        self.dock.separate(d.id);
                    }
                    self.dock.move_panel(d.id, side, before);
                }
            }
        }
        ctx.request_repaint();
        self.dock_ui.drawn.clear();
        self.dock_ui.columns = [None, None];
    }

    /// The Layers list as a tree: groups (open or closed) and their objects,
    /// what's on top first (as Illustrator's Layers, and VectorCraft's): the
    /// list reads as the stack does, so the last layer sewn is the first row
    /// and the background the last. Or, with the panel menu's List in Sewing Order,
    /// the other way up: what's sewn first is first. Layers aren't groups
    /// (see `svg::layer_ids`), and a group of one object is listed as the
    /// object.
    fn object_rows(&self) -> Vec<ObjRow> {
        if self.dock_ui.in_sequence {
            return self.sequence_rows();
        }
        let n = self.doc.shapes.len();
        let mut members: std::collections::HashMap<&str, Vec<usize>> =
            std::collections::HashMap::new();
        for (i, s) in self.doc.shapes.iter().enumerate() {
            for g in &s.groups {
                members.entry(g.as_str()).or_default().push(i);
            }
        }
        let mut rows = Vec::new();
        let mut stack: Vec<String> = Vec::new();
        // The row of each group on the stack (None: not shown).
        let mut open: Vec<Option<usize>> = Vec::new();
        // Whether each is open (its layers listed under it).
        let mut wide: Vec<bool> = Vec::new();
        let sewn = self.dock.layers_sewing_order;
        for i in (0..n).map(|k| if sewn { k } else { n - 1 - k }) {
            // A group of one (a shape and its outline are one) is shown as
            // just its object.
            let gs: Vec<&String> = self.doc.shapes[i]
                .groups
                .iter()
                .filter(|g| !crate::layout::one_thing(&self.doc.shapes, &members[g.as_str()]))
                .collect();
            let mut k = 0;
            while k < stack.len() && k < gs.len() && stack[k] == *gs[k] {
                k += 1;
            }
            stack.truncate(k);
            open.truncate(k);
            wide.truncate(k);
            for g in &gs[k..] {
                // (Open or shut row by row: a group listed in runs has
                // each of them as it was left.)
                let is_open = self.run_open(g, i);
                if wide.iter().all(|&w| w) {
                    open.push(Some(rows.len()));
                    rows.push(ObjRow::Group {
                        id: (*g).clone(),
                        depth: stack.len(),
                        members: members[g.as_str()].clone(),
                        part: Vec::new(),
                        open: is_open,
                        within: stack.last().cloned(),
                        block: None,
                    });
                } else {
                    open.push(None);
                }
                stack.push((*g).clone());
                wide.push(is_open);
            }
            // (Under each group row it's within, shown or not.)
            for &row in open.iter().flatten() {
                if let ObjRow::Group { part, .. } = &mut rows[row] {
                    part.push(i);
                }
            }
            if wide.iter().all(|&w| w) {
                rows.push(ObjRow::Item {
                    i,
                    depth: stack.len(),
                    within: stack.last().cloned(),
                    drop: None,
                });
                self.push_letters(&mut rows, i, stack.len() + 1);
            }
        }
        rows
    }

    /// The letters of text `i`, if its row is open, as rows under it.
    fn push_letters(&self, rows: &mut Vec<ObjRow>, i: usize, depth: usize) {
        let Some(uid) = self.doc.shapes.get(i).map(|s| s.uid) else {
            return;
        };
        if !self.dock_ui.open_texts.contains(&uid) {
            return;
        }
        if let Some((_, visits)) = self.dock_ui.letters.get(&uid) {
            rows.extend(visits.iter().map(|v| ObjRow::Letter { i, depth, visit: v.clone() }));
        }
    }

    /// The letters of each open text in the order they're sewn, with how
    /// the thread leaves each: worked out once for each plan (it reads
    /// every stitch of the text), for the texts that are open.
    fn refresh_letters(&mut self) {
        // (For a screenshot: every text's letters listed.)
        if std::mem::take(&mut self.dock_ui.peek_letters) {
            for i in 0..self.doc.shapes.len() {
                if self.doc.is_lettering(i) {
                    self.dock_ui.open_texts.insert(self.doc.shapes[i].uid);
                }
            }
        }
        let open: Vec<usize> = self.dock_ui.open_texts.iter().copied().collect();
        if open.is_empty() {
            self.dock_ui.letters.clear();
            return;
        }
        self.dock_ui.letters.retain(|uid, _| open.contains(uid));
        if !self.sequence_planned() {
            return;
        }
        for uid in open {
            if self.dock_ui.letters.get(&uid).is_some_and(|l| l.0 == self.replans) {
                continue;
            }
            let Some(i) = self.doc.shapes.iter().position(|s| s.uid == uid) else {
                self.dock_ui.open_texts.remove(&uid);
                continue;
            };
            let visits = self.letter_visits(i);
            self.dock_ui.letters.insert(uid, (self.replans, std::rc::Rc::new(visits)));
        }
    }

    /// Text `i`'s sewing, letter by letter: each stretch of its stitches
    /// that's in one glyph, in the order sewn, and whether the thread is
    /// cut, sewn on or carried from it to the next. (A stitch or two in
    /// another letter's space on the way past isn't a stretch.)
    pub(crate) fn letter_visits(&self, i: usize) -> Vec<LetterVisit> {
        let marks = self.doc.letter_places(i, &[]);
        if marks.is_empty() {
            return Vec::new();
        }
        let text: Vec<char> = self.doc.lettering(i).map(|s| s.text.chars().collect()).unwrap_or_default();
        let boxes = self.doc.glyph_boxes(i);
        let label = |g: usize| -> String {
            boxes
                .get(g)
                .and_then(|b| text.get(b.chars.clone()))
                .map(|c| c.iter().collect::<String>())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("{}", g + 1))
        };
        let d = &self.design;
        let mut out: Vec<LetterVisit> = Vec::new();
        // The glyph being sewn, and how many stitches of it so far.
        let mut cur: Option<(usize, usize)> = None;
        let close = |cur: &mut Option<(usize, usize)>, after: LetterAfter, out: &mut Vec<LetterVisit>| {
            if let Some((g, _)) = cur.take() {
                match out.last_mut() {
                    // (Back in the letter it was in: the same stretch.)
                    Some(last) if last.glyph == g && last.after == LetterAfter::Sewn => last.after = after,
                    _ => out.push(LetterVisit { glyph: g, label: label(g), after }),
                }
            }
        };
        for (b, runs) in d.stitch_shapes.iter().enumerate() {
            for (r, spans) in runs.iter().enumerate() {
                let Some(run) = d.blocks.get(b).and_then(|blk| blk.runs.get(r)) else {
                    continue;
                };
                // (Begun without the text's stitches before it in this
                // block: the run's own cut, or its jump.)
                if cur.is_some() && spans.first().is_some_and(|s| s.1 == i) {
                    let how = if run.trim_before { LetterAfter::Cut } else { LetterAfter::Jump };
                    close(&mut cur, how, &mut out);
                }
                for (k, &(from, shape)) in spans.iter().enumerate() {
                    if shape != i {
                        continue;
                    }
                    let to = spans.get(k + 1).map_or(run.pts.len(), |s| s.0).min(run.pts.len());
                    for &q in run.pts.get(from..to).unwrap_or(&[]) {
                        let Some(g) = zigzag::design::letter_at(&marks, q) else {
                            continue;
                        };
                        match &mut cur {
                            Some((at, n)) if *at == g => *n += 1,
                            // (Passing through: not a stretch of its own.)
                            Some((at, n)) if *n < 3 => (*at, *n) = (g, 1),
                            Some(_) => {
                                close(&mut cur, LetterAfter::Sewn, &mut out);
                                cur = Some((g, 1));
                            }
                            None => cur = Some((g, 1)),
                        }
                    }
                }
            }
        }
        close(&mut cur, LetterAfter::End, &mut out);
        out
    }

    /// The Layers list lists what's sewn first at the top: the Sequence
    /// view, or the panel menu's List in Sewing Order.
    pub(crate) fn layers_sewn(&self) -> bool {
        self.dock_ui.in_sequence || self.dock.layers_sewing_order
    }

    /// The plan shown is of the document as it is, and says where every
    /// object is sewn. (A big design is planned off this thread: an edit
    /// shows before its plan does, and until then the plan's places are of
    /// the document as it was.)
    fn sequence_planned(&self) -> bool {
        let n = self.doc.shapes.len();
        let d = &self.design;
        let mut seen = vec![false; n];
        self.plan_is_current()
            && d.block_shapes.len() == d.blocks.len()
            && d.sew_order.len() == n
            && d.sew_order
                .iter()
                .all(|&i| i < n && !std::mem::replace(&mut seen[i], true))
    }

    /// The objects in the order the Sequence view lists them: the order
    /// they're sewn, which is the plan's (among objects of one thread
    /// that don't overlap, the shortest way round them, not the
    /// document's). While the plan is behind the document: as they were
    /// last listed (or put, by a move here), by the objects themselves,
    /// with any added since after them.
    pub(crate) fn sequence_order(&self) -> Vec<usize> {
        if self.sequence_planned() {
            return self.design.sew_order.clone();
        }
        let n = self.doc.shapes.len();
        let at: std::collections::HashMap<usize, usize> = self
            .doc
            .shapes
            .iter()
            .enumerate()
            .map(|(i, s)| (s.uid, i))
            .collect();
        let mut seen = vec![false; n];
        let mut order: Vec<usize> = Vec::with_capacity(n);
        for uid in &self.dock_ui.sequence_listed {
            if let Some(&i) = at.get(uid)
                && !std::mem::replace(&mut seen[i], true)
            {
                order.push(i);
            }
        }
        order.extend((0..n).filter(|&i| !seen[i]));
        order
    }

    /// The Sequence view's color blocks, in the order sewn: the machine's
    /// own (the plan's), so a bar's number is the one the machine shows.
    /// Objects sewn in one of its blocks are under one bar; an object
    /// that sews several threads (a multicolor satin, a tartan, an
    /// appliqué's steps) has a bar to itself, numbered for all of them;
    /// one that sews nothing (hidden, off, or wholly under what's sewn on
    /// top) is listed in the block it falls in. While the plan is behind
    /// the document: cut where the objects' own threads change, and
    /// numbered as listed.
    pub(crate) fn sequence_runs(&self) -> Vec<SeqRun> {
        let order = self.sequence_order();
        if !self.sequence_planned() {
            let mut k = 0;
            let mut last: Option<[u8; 3]> = None;
            return self
                .color_runs_hid(&order)
                .into_iter()
                .map(|(color, members, hid)| {
                    let stop = color.is_some() && color == last;
                    last = color.or(last);
                    let at = color.map(|_| {
                        k += 1;
                        (k, k)
                    });
                    SeqRun { color, members, at, stop, hid }
                })
                .collect();
        }
        let d = &self.design;
        // Each object's machine blocks: the first and the last (from 0).
        let mut span: Vec<Option<(usize, usize)>> = vec![None; self.doc.shapes.len()];
        for (k, shapes) in d.block_shapes.iter().enumerate() {
            for &i in shapes {
                if let Some(s) = span.get_mut(i) {
                    *s = Some(s.map_or((k, k), |(a, _)| (a, k)));
                }
            }
        }
        let run = |i: usize, s: Option<(usize, usize)>| SeqRun {
            color: s.map(|(a, _)| d.blocks[a].color),
            members: vec![i],
            at: s.map(|(a, b)| (a + 1, b + 1)),
            // (The same thread as the block before: the machine stops.)
            stop: s.is_some_and(|(a, _)| a > 0 && d.blocks[a - 1].color == d.blocks[a].color),
            hid: None,
        };
        let mut runs: Vec<SeqRun> = Vec::new();
        for &i in &order {
            let s = span[i];
            // Hidden: with its thread's block while that's listed just
            // before it; else under a bar of its own (not one of another
            // thread's, where a block hidden whole would be lost).
            let own = self.doc.shapes[i].color;
            let hidden = s.is_none() && self.doc.shapes[i].params.hidden();
            match (runs.last_mut(), s) {
                (Some(r), None) if hidden && r.color != Some(own) && r.hid != Some(own) => {
                    runs.push(SeqRun { hid: Some(own), ..run(i, None) })
                }
                (None, None) if hidden => runs.push(SeqRun { hid: Some(own), ..run(i, None) }),
                (Some(r), None) => r.members.push(i),
                // (The first to sew of a block begun by ones that don't;
                // not of a hidden block, which is another's.)
                (Some(r), Some(_)) if r.at.is_none() && r.hid.is_none() => {
                    let first = run(i, s);
                    r.members.push(i);
                    (r.color, r.at, r.stop) = (first.color, first.at, first.stop);
                }
                (Some(r), Some((a, b))) if a == b && r.at == Some((a + 1, a + 1)) => {
                    r.members.push(i)
                }
                _ => runs.push(run(i, s)),
            }
        }
        runs
    }

    /// The Sequence view's color blocks: each one's thread (none while
    /// nothing in it sews) and its objects. See [`Self::sequence_runs`].
    fn sequence_blocks(&self) -> Vec<(Option<[u8; 3]>, Vec<usize>)> {
        self.sequence_runs()
            .into_iter()
            .map(|r| (r.color, r.members))
            .collect()
    }

    /// Objects in an order they'd be sewn in, cut where their thread
    /// changes and where the machine stops (after an object that says so:
    /// the same thread again is a block of its own, as it is at the
    /// machine). By the objects' own threads, not a plan: for an order
    /// that isn't planned yet.
    fn color_runs(&self, order: &[usize]) -> Vec<(Option<[u8; 3]>, Vec<usize>)> {
        self.color_runs_hid(order).into_iter().map(|(c, v, _)| (c, v)).collect()
    }

    /// [`Self::color_runs`], and for a block that's hidden whole the
    /// thread it's in (see [`SeqRun::hid`]): it's a block of its own, as
    /// it is in the plan's list, so hiding one doesn't shuffle the list
    /// while the plan catches up.
    #[allow(clippy::type_complexity)]
    fn color_runs_hid(
        &self,
        order: &[usize],
    ) -> Vec<(Option<[u8; 3]>, Vec<usize>, Option<[u8; 3]>)> {
        let mut blocks: Vec<(Option<[u8; 3]>, Vec<usize>, Option<[u8; 3]>)> = Vec::new();
        // The object before stops the machine.
        let mut stopped = false;
        for &i in order {
            let s = &self.doc.shapes[i];
            let hidden = s.params.hidden();
            let sews = !hidden && s.params.kind != Some(Kind::Skip);
            let after_stop = stopped && sews;
            if sews {
                stopped = s.params.stop == Some(true);
            }
            let joins = |c: &Option<[u8; 3]>, hid: &Option<[u8; 3]>| {
                if sews {
                    !after_stop && hid.is_none() && (c.is_none() || *c == Some(s.color))
                } else if hidden {
                    *hid == Some(s.color) || (hid.is_none() && *c == Some(s.color))
                } else {
                    true
                }
            };
            match blocks.last_mut() {
                Some((c, v, hid)) if joins(c, hid) => {
                    if sews {
                        *c = Some(s.color);
                    }
                    v.push(i);
                }
                _ => blocks.push((sews.then_some(s.color), vec![i], hidden.then_some(s.color))),
            }
        }
        blocks
    }

    /// The Sequence view's rows: a bar for each color block, and under it
    /// (while it's open) the objects it sews. (From the blocks worked out
    /// for this frame: see [`Self::objects_body`].)
    fn sequence_rows(&self) -> Vec<ObjRow> {
        let n = self.doc.shapes.len();
        let runs = &self.dock_ui.seq_runs;
        let mut rows = Vec::new();
        for (k, run) in runs.iter().enumerate() {
            let members = &run.members;
            let id = self.doc.shapes[members[0]].uid.to_string();
            let open = !self.dock_ui.closed_blocks.contains(&id);
            // What's listed after the block: the next one's first object.
            let after = runs.get(k + 1).map_or(n, |r| r.members[0]);
            rows.push(ObjRow::Group {
                id,
                depth: 0,
                members: members.clone(),
                part: members.clone(),
                open,
                within: None,
                block: Some(Bar {
                    at: run.at,
                    color: run.color.or(run.hid),
                    stop: run.stop,
                    hid: run.hid.is_some(),
                    first: members[0],
                    after,
                }),
            });
            if open {
                for (j, &i) in members.iter().enumerate() {
                    let below = members.get(j + 1).copied().unwrap_or(after);
                    rows.push(ObjRow::Item {
                        i,
                        depth: 1,
                        within: None,
                        drop: Some((i, below)),
                    });
                    self.push_letters(&mut rows, i, 2);
                }
            }
        }
        rows
    }

    /// A bar's name: the machine's number for its block and its thread
    /// (for an object that sews several, the numbers and the threads).
    /// `short`: without the threads' own numbers.
    fn bar_name(&self, bar: &Bar, short: bool) -> String {
        let thread = |c: [u8; 3]| {
            let (_, name, number) = crate::threads::named(self.view_tools.brand, c);
            crate::threads::label(name, number.filter(|_| !short))
        };
        let (Some((a, b)), Some(c)) = (bar.at, bar.color) else {
            // (A hidden block is its thread's still.)
            return match bar.color.filter(|_| bar.hid) {
                Some(c) => thread(c),
                None => tr("Not sewn").to_string(),
            };
        };
        if b > a
            && let Some(blocks) = self.design.blocks.get(a - 1..b)
        {
            let mut names: Vec<String> = blocks.iter().map(|k| thread(k.color)).collect();
            names.dedup();
            return format!("{a}–{b}  {}", names.join(" + "));
        }
        let name = thread(c);
        if bar.stop {
            format!("{a}  {}", tr!("{thread} · stop", thread = name))
        } else {
            format!("{a}  {name}")
        }
    }

    /// Move the objects at `moving` to just before the one at `before` in
    /// the Sequence view (as many as there are objects: last of all), in
    /// the order they're listed. The list is the order sewn, so the
    /// document follows it where they land: the objects of their thread
    /// there are put in the order listed and kept so (`keep=1`), where
    /// the plan would otherwise sew them the shortest way round. A whole
    /// block moved keeps the order it had. One undo step; whether
    /// anything moved.
    pub(crate) fn sequence_move(&mut self, moving: &[usize], before: usize) -> bool {
        let n = self.doc.shapes.len();
        let blocks = self.sequence_blocks();
        let listed: Vec<usize> = blocks.iter().flat_map(|(_, v)| v.iter().copied()).collect();
        let moved: Vec<usize> = listed
            .iter()
            .copied()
            .filter(|i| moving.contains(i))
            .collect();
        if moved.is_empty() {
            return false;
        }
        // (Before one of those moving: before what's listed after them.)
        let before = match listed.iter().position(|&i| i == before) {
            Some(at) => listed[at..]
                .iter()
                .copied()
                .find(|i| !moved.contains(i))
                .unwrap_or(n),
            None => n,
        };
        let mut now: Vec<usize> = Vec::with_capacity(n);
        for &i in &listed {
            if i == before {
                now.extend(&moved);
            }
            if !moved.contains(&i) {
                now.push(i);
            }
        }
        if before >= n {
            now.extend(&moved);
        }
        self.sequence_apply(&blocks, now, &moved)
    }

    /// Sew the objects in the order `now` (the Sequence view's blocks
    /// being `blocks`), `moved` being the ones put somewhere else: see
    /// [`Self::sequence_move`]. One undo step; whether anything moved.
    fn sequence_apply(
        &mut self,
        blocks: &[(Option<[u8; 3]>, Vec<usize>)],
        now: Vec<usize>,
        moved: &[usize],
    ) -> bool {
        let n = self.doc.shapes.len();
        if now.len() != n || blocks.iter().flat_map(|(_, v)| v).eq(now.iter()) {
            return false;
        }
        // (What the move changes is told by the objects' own threads, as
        // the blocks there'll be are: the order isn't planned yet.)
        let listed: Vec<usize> = blocks.iter().flat_map(|(_, v)| v.iter().copied()).collect();
        let was = self.color_runs(&listed);
        // As listed from now, until the plan of it is here.
        let listed: Vec<usize> = now.iter().map(|&i| self.doc.shapes[i].uid).collect();
        // The blocks there'll be. One the move reordered or added to is
        // kept as listed; the others stay in the document's order (and
        // the plan's, among themselves).
        let mut order: Vec<usize> = Vec::with_capacity(n);
        let mut keep: Vec<usize> = Vec::new();
        for (_, mut run) in self.color_runs(&now) {
            let changed = run.len() > 1
                && run.iter().any(|i| moved.contains(i))
                && !was.iter().any(|(_, v)| *v == run);
            if changed {
                keep.extend(&run);
            } else {
                run.sort_unstable();
            }
            order.extend(run);
        }
        let label = match moved {
            [i] => self.names.get(*i).cloned().unwrap_or_default(),
            many => trn!("{n} layer", "{n} layers", n = many.len()),
        };
        let done = self.structural(|d| {
            for &i in &keep {
                d.shapes[i].params.keep = Some(true);
            }
            let mut old: Vec<Option<zigzag::svg::Shape>> = std::mem::take(&mut d.shapes)
                .into_iter()
                .map(Some)
                .collect();
            d.shapes = order.iter().filter_map(|&i| old[i].take()).collect();
            Ok(())
        });
        if done.is_ok() {
            self.dock_ui.sequence_listed = listed;
            self.status = tr!("Moved {what} in the sewing order.", what = label);
        }
        done.is_ok()
    }

    /// The selection one color block earlier or later in the Sequence
    /// view (Wilcom's Back and Forward 1 Color): before the block before
    /// the first of it, or after the block after the last of it.
    pub(crate) fn sequence_step_color(&mut self, delta: isize) {
        let sel = self.sel_indices();
        let blocks = self.sequence_blocks();
        let of = |i: usize| blocks.iter().position(|(_, v)| v.contains(&i));
        let mut at: Vec<usize> = sel.iter().filter_map(|&i| of(i)).collect();
        at.sort_unstable();
        let (Some(&first), Some(&last)) = (at.first(), at.last()) else {
            return;
        };
        let before = if delta < 0 {
            match first.checked_sub(1) {
                Some(k) => blocks[k].1[0],
                None => return,
            }
        } else {
            if last + 1 >= blocks.len() {
                return;
            }
            blocks
                .get(last + 2)
                .map_or(self.doc.shapes.len(), |(_, v)| v[0])
        };
        self.sequence_move(&sel, before);
    }

    /// Sew the selected objects one after another in the order they were
    /// selected (Wilcom's Sequence by Selects), where the first of them
    /// to be sewn is now.
    pub(crate) fn sequence_by_selection(&mut self) {
        let sel = self.sel_indices();
        if sel.len() < 2 {
            return;
        }
        let blocks = self.sequence_blocks();
        let listed: Vec<usize> = blocks.iter().flat_map(|(_, v)| v.iter().copied()).collect();
        let mut now: Vec<usize> = Vec::with_capacity(listed.len());
        let mut placed = false;
        for &i in &listed {
            if !sel.contains(&i) {
                now.push(i);
            } else if !std::mem::replace(&mut placed, true) {
                now.extend(&sel);
            }
        }
        if !self.sequence_apply(&blocks, now, &sel) {
            self.status = tr("Already sewn in the order selected.").to_string();
        }
    }

    /// The Sequence view's color blocks all closed over their objects (the
    /// colors alone, as Hatch's color list), or all open.
    pub(crate) fn sequence_fold(&mut self, close: bool) {
        self.dock_ui.closed_blocks.clear();
        if close {
            for (_, v) in self.sequence_blocks() {
                let id = self.doc.shapes[v[0]].uid.to_string();
                self.dock_ui.closed_blocks.insert(id);
            }
        }
    }

    /// The Sequence panel's commands (its menu, and under a row's).
    fn sequence_menu_items(&mut self, ui: &mut egui::Ui) {
        let n = self.sel_indices().len();
        let fixed = self.doc.settings.hat_order;
        let mut act = None;
        ui.add_enabled_ui(n > 0 && !fixed, |ui| {
            if ui
                .button(tr("Back 1 Color"))
                .on_hover_text(tr("Sew the selection one color block earlier"))
                .clicked()
            {
                act = Some(0);
            }
            if ui
                .button(tr("Forward 1 Color"))
                .on_hover_text(tr("Sew the selection one color block later"))
                .clicked()
            {
                act = Some(1);
            }
        });
        ui.add_enabled_ui(n > 1 && !fixed, |ui| {
            if ui
                .button(tr("Sequence by Selection"))
                .on_hover_text(tr(
                    "Sew the selected layers one after another, in the order you selected them",
                ))
                .clicked()
            {
                act = Some(2);
            }
        });
        match act {
            Some(0) => self.sequence_step_color(-1),
            Some(1) => self.sequence_step_color(1),
            Some(2) => self.sequence_by_selection(),
            _ => return,
        }
        ui.close();
    }

    /// The selected layer one place earlier or later in the Sequence view.
    fn sequence_step(&mut self, delta: isize) {
        let Some(i) = self.sel_index() else { return };
        let n = self.doc.shapes.len();
        let listed: Vec<usize> = self
            .sequence_blocks()
            .iter()
            .flat_map(|(_, v)| v.iter().copied())
            .collect();
        let Some(k) = listed.iter().position(|&x| x == i) else {
            return;
        };
        // Earlier: before the one before it. Later: before the one two on.
        let before = if delta < 0 {
            match k.checked_sub(1) {
                Some(j) => listed[j],
                None => return,
            }
        } else if k + 1 >= listed.len() {
            return;
        } else {
            listed.get(k + 2).copied().unwrap_or(n)
        };
        self.sequence_move(&[i], before);
    }

    /// Back to the shortest way round: nothing is kept where it was put.
    pub(crate) fn sequence_reset(&mut self) {
        if !self.doc.shapes.iter().any(|s| s.params.keep.is_some()) {
            return;
        }
        let _ = self.structural(|d| {
            for s in &mut d.shapes {
                s.params.keep = None;
            }
            Ok(())
        });
        self.status =
            tr("Layers of one thread are sewn the shortest way round again.").to_string();
    }

    /// The Layers panel's list, or (`sequence`) the Sequence panel's.
    fn objects_body(&mut self, ui: &mut egui::Ui, sequence: bool) {
        self.dock_ui.in_sequence = sequence;
        if sequence {
            // The color blocks, once for the frame (its rows and what's
            // counted under them), and the order they list the objects
            // in, for while a plan is behind.
            let runs = self.sequence_runs();
            if self.sequence_planned() {
                self.dock_ui.sequence_listed = runs
                    .iter()
                    .flat_map(|r| &r.members)
                    .map(|&i| self.doc.shapes[i].uid)
                    .collect();
            }
            self.dock_ui.seq_runs = runs;
        }
        self.objects_list(ui);
        self.dock_ui.in_sequence = false;
    }

    fn objects_list(&mut self, ui: &mut egui::Ui) {
        let p = pal_ui(ui);
        let body_top = ui.cursor().top();
        // The stack as drawn, or (the Sequence panel) the sequence as
        // sewn. Cap order sews in an order of its own: nothing to drag to.
        let sequence = self.dock_ui.in_sequence;
        let fixed = sequence && self.doc.settings.hat_order;
        self.refresh_letters();
        let rows = self.object_rows();
        let images = if sequence {
            Vec::new()
        } else {
            self.image_placements().into_iter().rev().collect::<Vec<_>>()
        };
        let row_count = rows.len() + images.len();
        // (Most designs have no route drawn by hand: then no row has one
        // to look up, each frame, among all the objects.)
        let any_route = self.doc.shapes.iter().any(|s| s.params.via.is_some());
        // A letter's row: what's said of the thread after it.
        let mut letter_cmd: Option<(usize, usize, Option<zigzag::params::Link>)> = None;
        // A stitch type picked from a row's bar, and for which objects.
        let mut kind_cmd: Option<(Vec<usize>, Kind)> = None;
        let mut open_text: Option<usize> = None;
        // The list fills its dock when it's alone there; sharing, it's as
        // tall as its rows, up to a third of the dock (then it scrolls).
        let list_h = match self.dock_ui.current {
            Some(Place::Float) | None => 320.0,
            Some(side) if self.dock_iconic(side) => 320.0,
            // (As tall as its edge was dragged to, less its buttons.)
            Some(_) if self.dock_ui.set_h.is_some() => {
                (self.dock_ui.set_h.unwrap_or(0.0)
                    - self.dock_ui.layers_overhead[usize::from(sequence)])
                .max(26.0)
            }
            Some(side) => {
                let h = self.dock_ui.column_h[side.side()];
                if self.panels_in(side).len() > 1 {
                    (row_count.max(3) as f32 * 26.0 + 8.0).clamp(110.0, (h * 0.36).max(110.0))
                } else {
                    (h - 20.0 - 26.0 - 64.0).max(120.0)
                }
            }
        };
        let cols = RowCols::of(theme::compact(ui.ctx()) || theme::narrow(ui));
        let sel = self.sel_index();
        let mut all_sel: std::collections::HashSet<usize> = self.sel_indices().into_iter().collect();
        // Objects with a warning, found once rather than per row.
        let warned: std::collections::HashSet<usize> = self
            .issues
            .iter()
            .filter(|x| x.level >= Level::Warning)
            .filter_map(|x| x.shape)
            .collect();
        let toggle = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        let mut clicked = None;
        let mut group_click: Option<Vec<usize>> = None;
        // A name being typed for an object that's no longer there (another
        // document, an undo) is dropped.
        if self
            .renaming
            .as_ref()
            .is_some_and(|r| !self.doc.shapes.iter().any(|s| s.uid == r.0))
        {
            self.renaming = None;
        }
        // The name typed, when it's done with: (uid, name), or `None` for
        // the name left as it was.
        let mut renamed: Option<Option<(usize, String)>> = None;
        // Only the rows in view are laid out and painted (a traced design
        // has hundreds; each row is text, an icon and a hover check).
        const ROW: f32 = 26.0;
        // The rows' pictures: checked again when the document or its plan
        // changes, left alone during a drag.
        let thumb_stamp = crate::thumbs::Stamp {
            rev: self.doc.rev(),
            plans: self.replans,
        };
        let thumb_hold = self.editing;
        // An eye or a lock clicked: whose, which, and with Option held
        // (then it's everything else's).
        let mut flag_click: Option<(Vec<usize>, Flag, bool)> = None;
        let others = ui.input(|i| i.modifiers.alt);
        // Layers dragged to another place in the sewing order: where the
        // pointer is while some are (the rows under it say where they'd
        // go: before which layer, and the line that shows it, its height
        // and its left end); and a drag begun this frame.
        let over = self
            .dock_ui
            .layer_drag
            .as_ref()
            .and_then(|_| ui.input(|i| i.pointer.interact_pos()));
        let mut drop: Option<LayerDrop> = None;
        // (The layers, what they're called, and the group whose row it is
        // when it's a group's.)
        let mut drag_start: Option<(Vec<usize>, String, Option<String>)> = None;
        let mut image_drop: Option<(String, bool)> = None;
        // A command chosen from a Sequence row: whose, and which.
        let mut command: Option<(usize, RowCommand)> = None;
        let mut peek = true;
        // Where ZigZag cuts the thread of its own accord, for the rows'
        // dim marks (Show Commands).
        let cuts = self.planned_after();
        // A connection lit on the canvas (under the pointer, or in hand):
        // the objects at both its ends are marked here too (or the closed
        // groups they're in), with a Run after the one it comes from.
        let lit = self.route_ends;
        let lit_from = lit.and_then(|l| l.0);
        let at_end = |uid: usize| lit.is_some_and(|(from, to)| to == uid || from == Some(uid));
        let route_yellow = {
            let [r, g, b] = crate::tools::ROUTE_RGB;
            Color32::from_rgb(r, g, b)
        };
        // The widest count there is to show: the column the commands
        // stand beside.
        let count_w = {
            let most = self.design.per_shape.iter().copied().max().unwrap_or(0);
            let wide: String = fmt_int(most)
                .chars()
                .map(|c| if c.is_ascii_digit() { '8' } else { c })
                .collect();
            let w = |s: String| {
                ui.painter()
                    .layout_no_wrap(s, egui::FontId::proportional(11.0), Color32::WHITE)
                    .size()
                    .x
            };
            w(wide)
        };
        // A color block's swatch clicked: its objects, and where the
        // thread picker opens.
        let mut swatch_click: Option<(Vec<usize>, Pos2)> = None;
        // Which way up the list is: a row up is a layer later, unless it's
        // in sewing order (then it's a layer earlier).
        let sewn = self.layers_sewn();
        // (A height that was set is the list's height wherever the panel is
        // in its dock: without the least height too, a list low in a dock
        // is cut to what's left of the dock below it.)
        let held = self.dock_ui.set_h.is_some();
        let list_top = ui.cursor().top();
        self.dock_ui.layers_rows_h[usize::from(sequence)] = row_count as f32 * ROW;
        egui::ScrollArea::vertical()
            .id_salt(("objects", sequence))
            .max_height(list_h)
            .min_scrolled_height(if held { list_h } else { 64.0 })
            .auto_shrink([false, false])
            .show_rows(ui, ROW, row_count, |ui, range| {
                // The last layer's row laid out, for a drop below them all.
                let mut last_row: Option<(Rect, f32, Option<String>)> = None;
                let list = ui.clip_rect();
                let shown_to_the_end = range.end == row_count;
                if row_count == 0 {
                    ui.add_space(8.0);
                    caption(
                        ui,
                        tr("No layers yet. Open or drop an SVG, add text, or draw with the pen."),
                    );
                }
                // The rows were listed from the document as it was. A row's
                // menu can change it there and then (Delete, Remove Outline):
                // the rows after it are of layers that may be gone, so
                // they wait for the next frame's list.
                let listed = (self.doc.rev(), self.doc.shapes.len(), self.redo_cleared);
                for row_index in range {
                    if (self.doc.rev(), self.doc.shapes.len(), self.redo_cleared) != listed {
                        ui.ctx().request_repaint();
                        break;
                    }
                    if row_index >= rows.len() {
                        let image = &images[row_index - rows.len()];
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), ROW),
                            Sense::click_and_drag(),
                        );
                        let selected = self.selected_images().contains(&image.id);
                        let painter = ui.painter();
                        let body = cols.body(rect);
                        let gutter = cols.flag(rect, resp.interact_pointer_pos());
                        let thumb = Rect::from_center_size(
                            Pos2::new(rect.left() + cols.gutter + cols.picture, rect.center().y),
                            Vec2::splat(THUMB),
                        );
                        let badge = cols.badge(
                            thumb,
                            resp.interact_pointer_pos(),
                            image.hidden,
                            image.locked,
                        );
                        if !cols.compact {
                            eye_and_lock(
                                painter,
                                rect,
                                resp.hover_pos(),
                                image.hidden,
                                image.locked,
                                &p,
                            );
                        }
                        if selected || resp.hovered() {
                            painter.rect_filled(
                                body,
                                5.0,
                                if selected { p.accent } else { p.hover },
                            );
                        }
                        let fg = if selected { Color32::WHITE } else { p.text };
                        let fg2 = if selected {
                            Color32::from_white_alpha(200)
                        } else {
                            p.secondary
                        };
                        let label = image.label.as_deref().unwrap_or_else(|| tr("Image"));
                        // (On white, as the layers' pictures are.)
                        self.paint_image_thumb(painter, thumb, image, Color32::WHITE);
                        if let Some(kind) = cols.kind {
                            let at = Pos2::new(rect.left() + cols.gutter + kind, rect.center().y);
                            crate::widgets::draw_reference_icon(painter, at, fg2);
                        }
                        let mut right = rect.right() - 8.;
                        // Its menu, as a layer's.
                        let more = cols
                            .compact
                            .then(|| {
                                let id = ui.make_persistent_id(("image-menu", &image.id));
                                row_menu_button(ui, rect, id, fg)
                            })
                            .flatten();
                        // (In a compact row what's hidden or locked says so
                        // over its picture, as a layer's does.)
                        if cols.compact {
                            paint_flags(
                                painter,
                                thumb,
                                image.hidden,
                                image.locked,
                                resp.hover_pos(),
                            );
                            right -= compact_end(0.0, more.is_some());
                        } else if !image.hidden {
                            // Where a layer's count is, how strongly it's
                            // drawn: a click sets it, locked or not.
                            let galley = painter.layout_no_wrap(
                                format!("{}%", self.image_percent(image)),
                                egui::FontId::proportional(11.),
                                fg2,
                            );
                            let size = galley.size();
                            let at = Rect::from_min_max(
                                Pos2::new(right - size.x - 4., rect.top() + 3.),
                                Pos2::new(right + 4., rect.bottom() - 3.),
                            );
                            let id = ui.make_persistent_id(("image-opacity", &image.id));
                            let chip = ui
                                .interact(at, id, Sense::click())
                                .on_hover_text(tr("Opacity"));
                            chip.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    tr("Image opacity"),
                                )
                            });
                            if chip.hovered() {
                                painter.rect_filled(at, 5., fg.gamma_multiply(0.16));
                            }
                            painter.galley(
                                Pos2::new(right - size.x, rect.center().y - size.y / 2.),
                                galley,
                                fg2,
                            );
                            right -= size.x + 6.;
                            egui::Popup::menu(&chip)
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .show(|ui| {
                                    let ids = [image.id.clone()];
                                    self.image_strength_slider(ui, image, &ids);
                                });
                        } else {
                            let galley = painter.layout_no_wrap(
                                tr("hidden").into(),
                                egui::FontId::proportional(11.),
                                fg2,
                            );
                            right -= galley.size().x;
                            painter.galley(
                                Pos2::new(right, rect.center().y - galley.size().y / 2.),
                                galley,
                                fg2,
                            );
                            right -= 6.;
                        }
                        row_name(
                            painter,
                            Rect::from_min_max(
                                Pos2::new(rect.left() + cols.gutter + cols.name, rect.top()),
                                Pos2::new(right, rect.bottom()),
                            ),
                            label,
                            if image.hidden { fg2 } else { fg },
                        );
                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, label)
                        });
                        if resp.drag_started_by(egui::PointerButton::Primary)
                            && gutter.is_none()
                            && !image.locked
                            && !image.hidden
                        {
                            self.dock_ui.image_drag = Some(image.id.clone());
                            if !selected {
                                self.select_image(image.id.clone(), false);
                            }
                        }
                        if let Some(moving) = self.dock_ui.image_drag.as_ref()
                            && moving != &image.id
                            && images
                                .iter()
                                .any(|i| &i.id == moving && i.parent_start == image.parent_start)
                            && let Some(q) = ui
                                .input(|i| i.pointer.interact_pos())
                                .filter(|q| rect.contains(*q))
                        {
                            let above = q.y < rect.center().y;
                            image_drop = Some((image.id.clone(), above));
                            let y = if above { rect.top() } else { rect.bottom() };
                            painter.line_segment(
                                [Pos2::new(body.left(), y), Pos2::new(list.right() - 4., y)],
                                Stroke::new(2., p.accent),
                            );
                        }
                        if resp.clicked() {
                            match gutter.or(badge) {
                                Some(flag) => {
                                    let lock = flag == Flag::Lock;
                                    let on = if lock { !image.locked } else { !image.hidden };
                                    self.flag_images(&[image.id.clone()], lock, on);
                                }
                                None if !image.locked && !image.hidden => {
                                    self.select_image(image.id.clone(), toggle)
                                }
                                None => {}
                            }
                        } else if !selected
                            && gutter.is_none()
                            && !image.locked
                            && !image.hidden
                            && (resp.secondary_clicked()
                                || more.as_ref().is_some_and(|m| m.clicked()))
                        {
                            self.select_image(image.id.clone(), false);
                        }
                        // (Open while its slider's dragged: its rows close
                        // it themselves.)
                        let stay = egui::PopupCloseBehavior::CloseOnClickOutside;
                        if let Some(more) = &more {
                            egui::Popup::menu(more)
                                .close_behavior(stay)
                                .show(|ui| scrolled(ui, |ui| self.image_menu_items(ui, image)));
                        }
                        egui::Popup::context_menu(&resp)
                            .close_behavior(stay)
                            .show(|ui| scrolled(ui, |ui| self.image_menu_items(ui, image)));
                        continue;
                    }
                    let row = &rows[row_index];
                    let drop_at: Option<(usize, usize)>;
                    let (i, depth, within) = match row {
                        ObjRow::Group {
                            id,
                            depth,
                            members: whole,
                            part,
                            open: is_open,
                            within,
                            block,
                        } => {
                            // The row is of the layers under it, and so is
                            // everything done with it (selected, hidden,
                            // locked, dragged): a group listed in runs is,
                            // here, a group for each, since that's what the
                            // list shows. (`whole`: all of it, for the tip.)
                            let members = part;
                            // A color block is called by its number and its
                            // thread; a group by its name.
                            let name = match block {
                                Some(bar) => self.bar_name(bar, false),
                                None => self.group_label(id),
                            };
                            // (A thread without its number, for the room.)
                            let shown_name = match block {
                                Some(bar) if cols.compact => self.bar_name(bar, true),
                                _ => name.clone(),
                            };
                            let indent = *depth as f32 * cols.nest + cols.gutter;
                            let (rect, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), ROW),
                                Sense::click_and_drag(),
                            );
                            let body = cols.body(rect);
                            let gutter = cols.flag(rect, resp.interact_pointer_pos());
                            // Dragged: the group's layers go (with the rest
                            // of the selection, when they're all in it).
                            if resp.drag_started_by(egui::PointerButton::Primary)
                                && gutter.is_none()
                            {
                                let mut moving = members.clone();
                                if members.iter().all(|m| all_sel.contains(m)) {
                                    moving.extend(all_sel.iter().filter(|m| !members.contains(m)));
                                }
                                drag_start = Some((
                                    moving,
                                    name.clone(),
                                    block.is_none().then(|| id.clone()),
                                ));
                            }
                            // Dragged over: above the group, or below it
                            // (at the top of it, while it's open).
                            if let Some(q) = over.filter(|q| rect.contains(*q)) {
                                let open = *is_open;
                                let (first, last) = (
                                    members.iter().copied().min().unwrap_or(0),
                                    members.iter().copied().max().unwrap_or(0),
                                );
                                let (above, below) = if sewn {
                                    (first, last + 1)
                                } else {
                                    (last + 1, first)
                                };
                                // Above it or below it, beside it in the
                                // group it's in; or into it: at the top of
                                // it while it's open, and shut, on the
                                // middle of its row (which lights up).
                                let line = |before, y, x, group: &Option<String>| LayerDrop {
                                    before,
                                    y,
                                    x,
                                    group: group.clone(),
                                    onto: None,
                                };
                                let third = rect.height() / 3.0;
                                let inside = Some(id.clone());
                                drop = Some(if let Some(Bar { first, after, .. }) = block {
                                    // A color block: before it, at the top
                                    // of it (open), or after it.
                                    if q.y < rect.center().y {
                                        line(*first, rect.top(), rect.left() + indent, &None)
                                    } else if open {
                                        line(*first, rect.bottom(), rect.left() + indent + cols.nest, &None)
                                    } else {
                                        line(*after, rect.bottom(), rect.left() + indent, &None)
                                    }
                                } else if open && q.y >= rect.center().y {
                                    line(above, rect.bottom(), rect.left() + indent + cols.nest, &inside)
                                } else if open || q.y < rect.top() + third {
                                    line(above, rect.top(), rect.left() + indent, within)
                                } else if q.y > rect.bottom() - third {
                                    line(below, rect.bottom(), rect.left() + indent, within)
                                } else {
                                    LayerDrop {
                                        onto: Some(body),
                                        ..line(below, rect.center().y, rect.left() + indent, &inside)
                                    }
                                });
                            }
                            let (hidden, locked) = (
                                self.flagged(members, Flag::Hide),
                                self.flagged(members, Flag::Lock),
                            );
                            if !cols.compact {
                                eye_and_lock(ui.painter(), rect, resp.hover_pos(), hidden, locked, &p);
                            }
                            // Its picture (a block's, its thread), and
                            // whether a click is on the mark over it.
                            let picture = Rect::from_center_size(
                                Pos2::new(rect.left() + indent + cols.picture, rect.center().y),
                                Vec2::splat(if block.is_some() { 14.0 } else { THUMB }),
                            );
                            let badge =
                                cols.badge(picture, resp.interact_pointer_pos(), hidden, locked);
                            let marked = cols.compact && (hidden || locked);
                            let open = *is_open;
                            let label = name;
                            let all = members.iter().all(|m| all_sel.contains(m));
                            let some = members.iter().any(|m| all_sel.contains(m));
                            resp.widget_info(|| {
                                egui::WidgetInfo::selected(egui::Role::ListItem, true, all, &label)
                            });
                            let painter = ui.painter();
                            if all {
                                painter.rect_filled(body, 5.0, p.accent);
                            } else if resp.hovered() {
                                painter.rect_filled(body, 5.0, p.hover);
                            } else if some {
                                painter.rect_filled(body, 5.0, p.accent.gamma_multiply(0.18));
                            }
                            if !open && members.iter().any(|&m| at_end(self.doc.shapes[m].uid)) {
                                paint_route_end(painter, body, route_yellow);
                            }
                            let fg = if all { Color32::WHITE } else { p.text };
                            let fg2 = if all {
                                Color32::from_white_alpha(200)
                            } else {
                                p.secondary
                            };
                            let chev = Rect::from_center_size(
                                Pos2::new(rect.left() + indent + cols.arrow, rect.center().y),
                                Vec2::splat(9.0),
                            );
                            icons::paint(
                                painter,
                                chev,
                                if open {
                                    Icon::ChevronDown
                                } else {
                                    Icon::ChevronRight
                                },
                                fg2,
                            );
                            // The objects under this row together (those
                            // shown): the group's, or this run of them.
                            let shown: Vec<&zigzag::svg::Shape> = part
                                .iter()
                                .map(|&m| &self.doc.shapes[m])
                                .filter(|s| !s.params.hidden())
                                .collect();
                            if let Some(Bar { at, color, .. }) = block {
                                // The block's thread, as the Threads panel
                                // shows it. A click on it changes it.
                                let sw = Rect::from_center_size(
                                    Pos2::new(rect.left() + indent + cols.picture, rect.center().y),
                                    Vec2::splat(14.0),
                                );
                                if let Some(c) = color {
                                    painter.rect_filled(sw, 3.0, crate::canvas::color32(*c));
                                }
                                let swr = ui
                                    .interact(
                                        sw.expand(2.0),
                                        ui.make_persistent_id(("block-swatch", id)),
                                        // (Under a mark, a click is the
                                        // mark's: the row's to take.)
                                        if marked { Sense::hover() } else { Sense::click() },
                                    )
                                    .on_hover_text(match (marked, hidden) {
                                        (true, true) => tr("Show"),
                                        (true, false) => tr("Unlock"),
                                        _ => tr("Change this block's thread"),
                                    });
                                swr.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        !marked,
                                        tr!(
                                            "Thread of block {n}",
                                            n = at.map_or(String::new(), |(a, b)| {
                                                if a == b {
                                                    a.to_string()
                                                } else {
                                                    format!("{a}–{b}")
                                                }
                                            })
                                        ),
                                    )
                                });
                                ui.painter().rect_stroke(
                                    sw,
                                    3.0,
                                    Stroke::new(
                                        if swr.hovered() { 1.5 } else { 1.0 },
                                        if swr.hovered() {
                                            p.text
                                        } else {
                                            Color32::from_black_alpha(50)
                                        },
                                    ),
                                    egui::StrokeKind::Middle,
                                );
                                if swr.clicked() {
                                    // Just left of the dock, level with the row.
                                    let w = crate::threads::PICKER_W + 2.0 * theme::space::M;
                                    swatch_click = Some((
                                        members.clone(),
                                        Pos2::new(
                                            list.left() - theme::space::M - theme::space::S - w,
                                            rect.top() - theme::space::M,
                                        ),
                                    ));
                                }
                            } else {
                                self.dock_ui.thumbs.paint(
                                    painter,
                                    Rect::from_center_size(
                                        Pos2::new(rect.left() + indent + cols.picture, rect.center().y),
                                        Vec2::splat(THUMB),
                                    ),
                                    // (A row of its own for each run.)
                                    crate::thumbs::Key::Group(
                                        id.clone(),
                                        part.first().map_or(0, |&m| self.doc.shapes[m].uid),
                                    ),
                                    &shown,
                                    thumb_stamp,
                                    thumb_hold,
                                );
                            }
                            let stitches: usize = part
                                .iter()
                                .map(|&m| self.design.per_shape.get(m).copied().unwrap_or(0))
                                .sum();
                            let right = rect.right() - 8.0;
                            let more = cols
                                .compact
                                .then(|| {
                                    let id = ui.make_persistent_id(("row-menu", self.dock_ui.in_sequence, id, part.first()));
                                    row_menu_button(ui, rect, id, fg)
                                })
                                .flatten();
                            let painter = ui.painter();
                            let galley = painter.layout_no_wrap(
                                if cols.compact {
                                    // (No count: the Threads panel has it.)
                                    String::new()
                                } else {
                                    fmt_int(stitches)
                                },
                                egui::FontId::proportional(11.0),
                                fg2,
                            );
                            let mut cw = galley.size().x + 6.0;
                            if more.is_none() {
                                painter.galley(
                                    Pos2::new(right + 6.0 - cw, rect.center().y - galley.size().y / 2.0),
                                    galley,
                                    fg2,
                                );
                            }
                            if cols.compact {
                                cw = compact_end(0.0, more.is_some());
                                paint_flags(painter, picture, hidden, locked, resp.hover_pos());
                            }
                            let name_rect = Rect::from_min_max(
                                Pos2::new(rect.left() + indent + cols.group_name, rect.top()),
                                Pos2::new(right - cw, rect.bottom()),
                            );
                            // (Its name, or "Group" for one nobody named,
                            // as Illustrator has "<Group>". How many layers,
                            // and how many of them are under this row, is
                            // in its tooltip.)
                            let struck = block.is_some_and(|b| b.hid);
                            let quiet = struck || (cols.compact && hidden);
                            row_name_as(painter, name_rect, &shown_name, if quiet { fg2 } else { fg }, struck);
                            let on_chevron = resp
                                .interact_pointer_pos()
                                .is_some_and(|q| q.x < rect.left() + indent + cols.arrow + 8.0);
                            if let Some(flag) = gutter {
                                if resp.clicked() {
                                    flag_click = Some((members.clone(), flag, others));
                                }
                            } else if let Some(flag) = badge.filter(|_| resp.clicked()) {
                                flag_click = Some((members.clone(), flag, false));
                            } else if (resp.clicked() && on_chevron) || resp.double_clicked() {
                                if block.is_some() {
                                    if !self.dock_ui.closed_blocks.remove(id) {
                                        self.dock_ui.closed_blocks.insert(id.clone());
                                    }
                                } else if let Some(&m) = members.first() {
                                    // (This row: not the group's other runs.)
                                    self.toggle_run(id, m);
                                }
                            } else if resp.clicked() {
                                let free: Vec<usize> =
                                    members.iter().copied().filter(|&m| self.free(m)).collect();
                                if !free.is_empty() {
                                    group_click = Some(free);
                                }
                            } else if !all
                                && (resp.secondary_clicked()
                                    || more.as_ref().is_some_and(|m| m.clicked()))
                            {
                                // (With all that can be selected, selected
                                // already, whatever else is stays so.)
                                let free: Vec<usize> =
                                    members.iter().copied().filter(|&m| self.free(m)).collect();
                                if !free.iter().all(|m| all_sel.contains(m)) {
                                    self.set_selection(&free);
                                    all_sel = free.into_iter().collect();
                                }
                            }
                            let menu = |ui: &mut egui::Ui, s: &mut Studio| {
                                if cols.compact {
                                    let of = menu_of(members, &all_sel);
                                    s.row_menu_items(ui, &of, None, None);
                                } else {
                                    s.object_menu_items(ui);
                                }
                                // (In a compact row's, they're left to the
                                // panel's menu.)
                                if block.is_some() && !cols.compact {
                                    ui.separator();
                                    s.sequence_menu_items(ui);
                                }
                            };
                            if let Some(more) = &more {
                                egui::Popup::menu(more).show(|ui| scrolled(ui, |ui| menu(ui, self)));
                            }
                            resp.on_hover_text(if block.is_some() {
                                trn!(
                                    "{label}: {n} layer, {stitches} stitches. Click to select what this thread sews here.",
                                    "{label}: {n} layers, {stitches} stitches. Click to select what this thread sews here.",
                                    n = members.len(),
                                    label = label,
                                    stitches = fmt_int(stitches)
                                )
                            } else if part.len() < whole.len() {
                                trn!(
                                    "{label}: {n} layer, {stitches} stitches. Click to select them. (In the file they're grouped with {more} more, listed apart: other layers are sewn between.)",
                                    "{label}: {n} layers, {stitches} stitches. Click to select them. (In the file they're grouped with {more} more, listed apart: other layers are sewn between.)",
                                    n = part.len(),
                                    label = label,
                                    stitches = fmt_int(stitches),
                                    more = whole.len() - part.len()
                                )
                            } else {
                                trn!(
                                    "{label}: {n} layer, {stitches} stitches. Click to select the group.",
                                    "{label}: {n} layers, {stitches} stitches. Click to select the group.",
                                    n = members.len(),
                                    label = label,
                                    stitches = fmt_int(stitches)
                                )
                            })
                            .context_menu(|ui| {
                                if cols.compact {
                                    scrolled(ui, |ui| menu(ui, self));
                                } else {
                                    menu(ui, self);
                                }
                            });
                            continue;
                        }
                        ObjRow::Item {
                            i,
                            depth,
                            within,
                            drop,
                        } => {
                            drop_at = *drop;
                            (*i, *depth, within)
                        }
                        ObjRow::Letter { i, depth, visit } => {
                            // Its name (the letter), and the place for what
                            // the thread does after it, in the column the
                            // objects' are in.
                            let (i, depth) = (*i, *depth);
                            let (rect, resp) = ui
                                .allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::hover());
                            let indent = depth as f32 * cols.nest + cols.gutter;
                            let painter = ui.painter();
                            if resp.hovered() {
                                painter.rect_filled(cols.body(rect), 5.0, p.hover);
                            }
                            let said = self.doc.shapes.get(i).and_then(|s| {
                                s.params.letters.as_ref()?.iter().find(|l| l.0 == visit.glyph).map(|l| l.1)
                            });
                            let slot = Rect::from_center_size(
                                Pos2::new(rect.right() - 8.0 - count_w - 6.0 - 9.0, rect.center().y),
                                Vec2::new(18.0, ROW - 4.0),
                            );
                            row_name(
                                painter,
                                Rect::from_min_max(
                                    Pos2::new(rect.left() + indent + cols.letter, rect.top()),
                                    Pos2::new(slot.left() - 4.0, rect.bottom()),
                                ),
                                &visit.label,
                                p.secondary,
                            );
                            // (The last of the text sewn: what's after it
                            // is the text's own to say, on its row.)
                            if visit.after != LetterAfter::End {
                                use zigzag::params::Link;
                                let uid = self.doc.shapes.get(i).map_or(0, |s| s.uid);
                                let place = ui
                                    .interact(
                                        slot,
                                        ui.scope_id().with(("letter", sequence, uid, visit.glyph, row_index)),
                                        Sense::click(),
                                    )
                                    .on_hover_text(match (said, visit.after) {
                                        (Some(Link::Trim), _) => tr("The thread is cut after this letter"),
                                        (Some(Link::Jump), _) => tr("The thread jumps to the next letter, uncut"),
                                        (Some(Link::Run), _) => tr("The thread is sewn on to the next letter, uncut"),
                                        (None, LetterAfter::Cut) => tr("ZigZag cuts the thread after this letter"),
                                        (None, LetterAfter::Jump) => tr("The thread jumps to the next letter, uncut"),
                                        (None, _) => tr("ZigZag sews the thread on to the next letter"),
                                    });
                                place.widget_info(|| {
                                    egui::WidgetInfo::labeled(egui::Role::Button, true, tr("After this letter"))
                                });
                                if place.hovered() {
                                    painter.rect_filled(slot.shrink2(Vec2::new(0.0, 1.0)), 5.0, p.hover);
                                }
                                let quiet = if place.hovered() { p.text } else { p.secondary };
                                match (said, visit.after) {
                                    (Some(Link::Trim), _) => paint_mark(painter, slot, Mark::Trim, p.accent),
                                    (Some(Link::Jump), _) => paint_mark(painter, slot, Mark::Jump, p.accent),
                                    (Some(Link::Run), _) => paint_mark(painter, slot, Mark::Run, p.accent),
                                    (None, LetterAfter::Cut) => paint_mark(painter, slot, Mark::Trim, quiet),
                                    (None, LetterAfter::Jump) => paint_mark(painter, slot, Mark::Jump, quiet),
                                    (None, _) => paint_mark(painter, slot, Mark::Run, quiet),
                                }
                                egui::Popup::menu(&place)
                                    .align(egui::RectAlign::BOTTOM)
                                    .gap(2.0)
                                    .frame(
                                        egui::Frame::popup(ui.style())
                                            .corner_radius(9)
                                            .inner_margin(egui::Margin::same(4)),
                                    )
                                    .show(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            for (how, mark, label) in [
                                                (Link::Trim, Mark::Trim, tr("Trim After")),
                                                (Link::Jump, Mark::Jump, tr("Jump to Next")),
                                                (Link::Run, Mark::Run, tr("Run to Next")),
                                            ] {
                                                let on = said == Some(how);
                                                if mark_button(ui, &p, mark, label, on) {
                                                    letter_cmd = Some((i, visit.glyph, (!on).then_some(how)));
                                                }
                                            }
                                        });
                                    });
                            }
                            continue;
                        }
                    };
                    let indent = depth as f32 * cols.nest + cols.gutter;
                    let (kind, hidden, locked) = {
                        let s = &self.doc.shapes[i];
                        (
                            s.params.kind.unwrap_or(Kind::Fill),
                            s.params.hidden(),
                            s.params.locked(),
                        )
                    };
                    let count = self.design.per_shape.get(i).copied().unwrap_or(0);
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), ROW),
                        Sense::click_and_drag(),
                    );
                    let label = self.names.get(i).cloned().unwrap_or_default();
                    let selected = all_sel.contains(&i);
                    // Dragged over: above this layer, or below it.
                    if let Some(q) = over.filter(|q| rect.contains(*q)) {
                        let (above, below) = match drop_at {
                            Some(at) => at,
                            None if sewn => (i, i + 1),
                            None => (i + 1, i),
                        };
                        // (Beside it: in the group it's in.)
                        let (before, y) = if q.y < rect.center().y {
                            (above, rect.top())
                        } else {
                            (below, rect.bottom())
                        };
                        drop = Some(LayerDrop {
                            before,
                            y,
                            x: rect.left() + indent,
                            group: within.clone(),
                            onto: None,
                        });
                    }
                    last_row = Some((rect, indent, within.clone()));
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, &label)
                    });
                    // A text: an arrow to list its letters under it.
                    // (Painted below, over the row's own background.)
                    let mut letters_arrow: Option<(Rect, bool, bool)> = None;
                    if self.doc.is_lettering(i) && !hidden {
                        let uid = self.doc.shapes[i].uid;
                        let open = self.dock_ui.open_texts.contains(&uid);
                        let at = Rect::from_center_size(
                            Pos2::new(rect.left() + indent + cols.arrow, rect.center().y),
                            Vec2::splat(16.0),
                        );
                        let arrow = ui
                            .interact(at, ui.scope_id().with(("letters of", sequence, uid, row_index)), Sense::click())
                            .on_hover_text(tr("List its letters, to set the thread between them"));
                        arrow.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::Button, true, open, tr("Letters"))
                        });
                        letters_arrow = Some((at, open, arrow.hovered()));
                        if arrow.clicked() {
                            open_text = Some(uid);
                        }
                    }
                    // Its stitch type, to pick another from a small bar
                    // under it, as what the thread does after it is set.
                    // (Not what's locked or hidden, as it can't be
                    // selected. A compact row's is in its menu.)
                    let kind_at = cols.kind.map(|x| {
                        Rect::from_center_size(
                            Pos2::new(rect.left() + indent + x, rect.center().y),
                            Vec2::new(20.0, ROW - 4.0),
                        )
                    });
                    let kind_place = kind_at.filter(|_| !hidden && !locked).map(|at| {
                        // (Its own in each of Layers and Sequence: both can be
                        // showing.)
                        let id = ui
                            .scope_id()
                            .with(("stitch type", self.doc.shapes[i].uid, sequence));
                        let r = ui.interact(at, id, Sense::click());
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Stitch Type"))
                        });
                        r.on_hover_text(kind_label(kind))
                    });
                    let kind_open = kind_place.as_ref().is_some_and(|r| {
                        egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(r))
                    });
                    let on_kind = kind_open || kind_place.as_ref().is_some_and(|r| r.hovered());
                    if let Some(place) = &kind_place {
                        let more = place.id.with("more");
                        if !kind_open {
                            // (Afresh, the next time it's opened.)
                            ui.data_mut(|d| d.remove::<bool>(more));
                        }
                        egui::Popup::menu(place)
                            .align(egui::RectAlign::BOTTOM)
                            .gap(2.0)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .frame(
                                egui::Frame::popup(ui.style())
                                    .corner_radius(9)
                                    .inner_margin(egui::Margin::same(4)),
                            )
                            .show(|ui| {
                                // (One of several selected: for them all.)
                                let of = Some(self.subjects())
                                    .filter(|of| of.contains(&i))
                                    .unwrap_or_else(|| vec![i]);
                                if let Some(k) = self.kind_bar(ui, &of, more) {
                                    kind_cmd = Some((of, k));
                                    ui.close();
                                }
                            });
                    }
                    let painter = ui.painter();
                    let body = cols.body(rect);
                    let gutter = cols.flag(rect, resp.interact_pointer_pos());
                    let picture = Rect::from_center_size(
                        Pos2::new(rect.left() + indent + cols.picture, rect.center().y),
                        Vec2::splat(THUMB),
                    );
                    let badge = cols.badge(picture, resp.interact_pointer_pos(), hidden, locked);
                    if !cols.compact {
                        eye_and_lock(painter, rect, resp.hover_pos(), hidden, locked, &p);
                    }
                    if selected {
                        let c = if Some(i) == sel {
                            p.accent
                        } else {
                            p.accent.gamma_multiply(0.55)
                        };
                        painter.rect_filled(body, 5.0, c);
                    } else if resp.hovered() || on_kind || self.hovered == Some(i) {
                        painter.rect_filled(body, 5.0, p.hover);
                    }
                    if at_end(self.doc.shapes[i].uid) {
                        paint_route_end(painter, body, route_yellow);
                    }
                    let fg = if selected { Color32::WHITE } else { p.text };
                    let fg2 = if selected {
                        Color32::from_white_alpha(200)
                    } else {
                        p.secondary
                    };
                    if let Some((at, open, hot)) = letters_arrow {
                        icons::paint(
                            painter,
                            Rect::from_center_size(at.center(), Vec2::splat(9.0)),
                            if open { Icon::ChevronDown } else { Icon::ChevronRight },
                            if hot { fg } else { fg2 },
                        );
                    }
                    // Its outline in its thread color (in a column with the
                    // groups' pictures, their arrows to the left of it),
                    // then its stitch type.
                    self.dock_ui.thumbs.paint(
                        painter,
                        Rect::from_center_size(
                            Pos2::new(rect.left() + indent + cols.picture, rect.center().y),
                            Vec2::splat(THUMB),
                        ),
                        crate::thumbs::Key::Shape(self.doc.shapes[i].uid),
                        &[&self.doc.shapes[i]],
                        thumb_stamp,
                        thumb_hold,
                    );
                    if let Some(at) = kind_at {
                        if on_kind {
                            painter.rect_filled(at.shrink2(Vec2::new(0.0, 1.0)), 5.0, p.hover);
                        }
                        let icon = Rect::from_center_size(at.center(), Vec2::splat(13.0));
                        draw_kind_icon(painter, icon, kind, if on_kind { fg } else { fg2 });
                    }
                    // (Off, or hidden: dimmed, and saying which.)
                    let name_color = if kind == Kind::Skip || hidden {
                        fg2
                    } else {
                        fg
                    };
                    let right = rect.right() - 8.0;
                    let count_text = if cols.compact && (hidden || kind != Kind::Skip) {
                        // (No count: the Threads panel has it, and the
                        // Stitch panel the selected object's. What's hidden
                        // has an eye crossed out over its picture.)
                        String::new()
                    } else if hidden {
                        tr("hidden").to_string()
                    } else if kind == Kind::Skip {
                        tr("off").to_string()
                    } else {
                        fmt_int(count)
                    };
                    let galley =
                        painter.layout_no_wrap(count_text, egui::FontId::proportional(11.0), fg2);
                    let cw = galley.size().x;
                    let more = cols
                        .compact
                        .then(|| {
                            let id = ui.make_persistent_id(("row-menu", self.dock_ui.in_sequence, self.doc.shapes[i].uid, depth));
                            row_menu_button(ui, rect, id, fg)
                        })
                        .flatten();
                    if more.is_none() {
                        painter.galley(
                            Pos2::new(right - cw, rect.center().y - galley.size().y / 2.0),
                            galley,
                            fg2,
                        );
                    }
                    let warn = warned.contains(&i);
                    // (The commands in one column down the list, whatever
                    // the counts beside them come to.)
                    let mut name_right = right
                        - if cols.compact {
                            compact_end(cw, more.is_some())
                        } else {
                            cw.max(count_w) + 6.0
                        };
                    if cols.compact {
                        paint_flags(painter, picture, hidden, locked, resp.hover_pos());
                    }
                    let mut after_bar: Option<AfterBar> = None;
                    // What the thread does after this object (a cut, a
                    // stop, on to the next), beside its count: what the
                    // person set, always; the rest when the row's pointed
                    // at or selected, or (the panel's menu) always too.
                    // (Its room is the row's always, so a name doesn't
                    // shift as the pointer passes.)
                    let always = if self.dock_ui.in_sequence {
                        self.dock.sequence_commands
                    } else {
                        self.dock.layers_commands
                    };
                    if !hidden && kind != Kind::Skip {
                        let routed = any_route && self.routed_next(i).is_some();
                        let pr = &self.doc.shapes[i].params;
                        let uid = self.doc.shapes[i].uid;
                        let own = if pr.stop == Some(true) {
                            Some(Mark::Stop)
                        } else if pr.trim == Some(true) {
                            Some(Mark::Trim)
                        } else if routed {
                            // (Its route's sewn, whatever else is said.)
                            Some(Mark::Run)
                        } else {
                            // (Not cut: on to the next by a jump or a run.)
                            pr.join.map(|j| match j {
                                Join::Jump => Mark::Jump,
                                Join::Run => Mark::Run,
                            })
                        };
                        // A cut that's asked for before the object sewn
                        // next (its Trim Before): the same cut, shown
                        // here, where the thread is cut. Whose it is, is
                        // that object's to say.
                        let next_cut = cuts
                            .cut_by
                            .get(&uid)
                            .and_then(|next| self.doc.shapes.iter().position(|s| s.uid == *next))
                            .filter(|&j| self.doc.shapes[j].params.trim_before == Some(true))
                            .filter(|_| own.is_none());
                        let after = own.or(next_cut.map(|_| Mark::Trim));
                        // Not asked for, and cut all the same: the plan's.
                        let cut = after.is_none() && cuts.cut.contains(&uid);
                        // Or sewn on to the next all the same.
                        let sewn = after.is_none() && cuts.sewn.contains(&uid);
                        // Or the last of its block (the thread changes),
                        // or of the design.
                        let change = cuts.change.get(&uid).copied().filter(|_| after.is_none());
                        let last = after.is_none() && cuts.end == Some(uid);
                        let block_end = cuts.change.contains_key(&uid) || cuts.end == Some(uid);
                        // (Its block ends there for its own stop, with more
                        // of the same thread after it: that's not the
                        // thread's end.)
                        let stopped = pr.stop == Some(true)
                            && cuts.change.get(&uid) == Some(&self.doc.shapes[i].color);
                        let thread_end = block_end && !stopped;
                        // Set by the person: blue. An agent's: as ZigZag's
                        // own (it's the automatic choice made for them),
                        // as quiet as the count beside it.
                        let by_agent = match next_cut {
                            Some(j) => self.doc.shapes[j].params.agent_set == Some(true),
                            None => self.doc.shapes[i].params.agent_set == Some(true),
                        };
                        // (The canvas's connection, lit: where it begins.)
                        let from_here = lit_from == Some(uid);
                        let bar = AfterBar { i, next_cut, routed, block_end, thread_end, by_agent };
                        // (The last of its thread, nothing set: nothing to
                        // choose, so its mark only says so.)
                        let choices = !thread_end || after.is_some();
                        after_bar = choices.then_some(bar);
                        // (In a compact row there's a place for it only
                        // while something's shown: what's shown at rest, and
                        // the rest under the pointer, beside the ⋮, or while
                        // it's being set. A finger sets it from the row's
                        // menu.)
                        let end_id = ui.scope_id().with(("end command", sequence, uid, row_index));
                        let setting = egui::Popup::is_id_open(ui.ctx(), end_id.with("popup"));
                        let pointed = cols.compact && (more.is_some() || setting);
                        if !cols.compact || pointed || always || from_here || (after.is_some() && !by_agent) {
                            if cols.compact {
                                // (Left of the ⋮ whether or not that's there:
                                // it doesn't move as the pointer comes to it.)
                                name_right = right - compact_end(0.0, true);
                            }
                            let end_r = Rect::from_center_size(
                                Pos2::new(name_right - 9.0, rect.center().y),
                                Vec2::new(18.0, ROW - 4.0),
                            );
                            let end = ui
                                .interact(
                                    end_r,
                                    end_id,
                                    if choices { Sense::click() } else { Sense::hover() },
                                )
                                .on_hover_text(match after {
                                    Some(Mark::Stop) => tr("The machine stops after this object"),
                                    Some(Mark::Jump) => tr("The thread jumps to the next object, uncut"),
                                    Some(Mark::Run) => tr("The thread is sewn on to the next object, uncut"),
                                    Some(_) => tr("The thread is cut after this object"),
                                    None if cut => tr("ZigZag cuts the thread after this object"),
                                    None if sewn => tr("ZigZag sews the thread on to the next object"),
                                    None if change.is_some() => tr("The thread changes after this object"),
                                    None if last => tr("The last object sewn"),
                                    None => tr("After this object: left to ZigZag"),
                                });
                            end.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Button, choices, tr("After this object"))
                            });
                            let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&end));
                            // Pointed at (or being set): where that is, on
                            // the canvas.
                            if end.hovered() || open {
                                self.dock_ui.link_shown = self.link_at(i, true);
                            }
                            let offered = resp.hovered() || end.hovered() || open || pointed;
                            let set = if by_agent {
                                fg2
                            } else if selected {
                                Color32::WHITE
                            } else {
                                p.accent
                            };
                            let faint = if selected {
                                Color32::from_white_alpha(120)
                            } else {
                                p.tertiary
                            };
                            if from_here {
                                painter.rect_filled(
                                    end_r.shrink2(Vec2::new(0.0, 1.0)),
                                    5.0,
                                    route_yellow.gamma_multiply(0.28),
                                );
                            }
                            // At rest a row shows only what the person set
                            // (blue). What ZigZag decided, or an agent set, is
                            // there when the row's pointed at or its object is
                            // selected: a row's worth at a time, not a column
                            // of marks down the list.
                            let mine = !by_agent;
                            let shown = offered || selected || always;
                            // Under the pointer: lit, with its mark brighter,
                            // to say it's to be clicked.
                            let hot = choices && end.hovered();
                            if hot {
                                painter.rect_filled(end_r.shrink2(Vec2::new(0.0, 1.0)), 5.0, p.hover);
                            }
                            let quiet = if hot { fg } else { fg2 };
                            match after {
                                Some(m) if mine || shown => paint_mark(painter, end_r, m, set),
                                Some(_) => {}
                                None if from_here => paint_mark(painter, end_r, Mark::Run, route_yellow),
                                None if cut && shown => paint_mark(painter, end_r, Mark::Trim, quiet),
                                None if sewn && shown => paint_mark(painter, end_r, Mark::Run, quiet),
                                None if cut || sewn => {}
                                // (The next thread, as a dot of its color.)
                                None if change.is_some() && shown => {
                                    let c = change.unwrap_or_default();
                                    painter.circle_filled(end_r.center(), 4.0, crate::canvas::color32(c));
                                    painter.circle_stroke(end_r.center(), 4.0, Stroke::new(1.0, fg2));
                                }
                                None if last && shown => paint_mark(painter, end_r, Mark::End, quiet),
                                None if change.is_some() || last => {}
                                None if offered => {
                                    paint_mark(painter, end_r, Mark::After, if end.hovered() { fg } else { faint })
                                }
                                None => {}
                            }
                            if choices && self.dock_ui.peek_command && std::mem::take(&mut peek) {
                                egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&end));
                            }
                            // What can be set, as a small bar under the place.
                            egui::Popup::menu(&end)
                                .align(egui::RectAlign::BOTTOM)
                                .gap(2.0)
                                .frame(
                                    egui::Frame::popup(ui.style())
                                        .corner_radius(9)
                                        .inner_margin(egui::Margin::same(4)),
                                )
                                .show(|ui| {
                                    if let Some(c) = self.after_bar(ui, bar) {
                                        command = Some(c);
                                    }
                                });
                            name_right -= COMMANDS_W;
                        }
                    }
                    if warn {
                        // (Clear of the mark beside it.)
                        let wr = Rect::from_center_size(
                            Pos2::new(name_right - 10.0, rect.center().y),
                            Vec2::splat(11.0),
                        );
                        icons::paint(
                            painter,
                            wr,
                            Icon::Warning,
                            if selected { Color32::WHITE } else { p.warning },
                        );
                        name_right -= 20.0;
                    }
                    let name_rect = Rect::from_min_max(
                        Pos2::new(rect.left() + indent + cols.name, rect.top()),
                        Pos2::new(name_right, rect.bottom()),
                    );
                    let uid = self.doc.shapes[i].uid;
                    let editing = self.renaming.as_ref().is_some_and(|r| r.0 == uid);
                    let mut cut = false;
                    if let Some((_, text, fresh)) = self.renaming.as_mut().filter(|_| editing) {
                        // The name as a field to type in, where it was.
                        let field = Rect::from_min_max(
                            Pos2::new(name_rect.left() - 4.0, rect.top() + 2.0),
                            Pos2::new(name_rect.right(), rect.bottom() - 2.0),
                        );
                        let out = ui
                            .scope_builder(egui::UiBuilder::new().max_rect(field), |ui| {
                                egui::TextEdit::singleline(text)
                                    .font(egui::FontId::proportional(13.0))
                                    .desired_width(field.width())
                                    .margin(egui::Margin::symmetric(4, 2))
                                    .show(ui)
                            })
                            .inner;
                        out.response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Layer name"))
                        });
                        if *fresh {
                            // Just opened: the keyboard, and the whole name
                            // selected, so typing replaces it.
                            *fresh = false;
                            out.response.request_focus();
                            let mut state = out.state;
                            let end = egui::text::CCursor::new(text.chars().count());
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(0),
                                    end,
                                )));
                            state.store(ui.ctx(), out.response.id);
                        } else if out.response.lost_focus() {
                            // Enter, or a click somewhere else, keeps the
                            // name; Escape leaves the old one.
                            let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            renamed = Some((!escaped).then(|| (uid, text.clone())));
                        }
                    } else {
                        cut = row_name(painter, name_rect, &label, name_color) && cols.compact;
                    }
                    // A double-click on the name itself renames it (as in
                    // Illustrator's Layers). One click only selects, however
                    // soon after another; so does a double-click anywhere
                    // else on the row, or one with Shift or ⌘ held.
                    let on_name = resp
                        .interact_pointer_pos()
                        .is_some_and(|q| name_rect.contains(q));
                    if resp.double_clicked() && on_name && !toggle && !editing && gutter.is_none() {
                        let name = label.strip_suffix(" (outline)").unwrap_or(&label);
                        self.renaming = Some((uid, name.to_string(), true));
                    }
                    // What's locked or hidden can't be selected, here
                    // either (as in Illustrator's Layers): its eye and
                    // lock are what a click on its row is for.
                    // Dragged: this layer, or the selected ones when it's
                    // one of several (as VectorCraft's Layers, and
                    // Illustrator's): to another place in the sewing order.
                    if resp.drag_started_by(egui::PointerButton::Primary)
                        && gutter.is_none()
                        && !editing
                    {
                        drag_start = Some(if selected && all_sel.len() > 1 {
                            (
                                all_sel.iter().copied().collect(),
                                trn!("{n} layer", "{n} layers", n = all_sel.len()),
                                None,
                            )
                        } else {
                            (vec![i], label.clone(), None)
                        });
                    }
                    if let Some(flag) = gutter {
                        if resp.clicked() {
                            flag_click = Some((vec![i], flag, others));
                        }
                    } else if let Some(flag) = badge.filter(|_| resp.clicked()) {
                        flag_click = Some((vec![i], flag, false));
                    } else if !hidden && !locked {
                        if resp.clicked() {
                            clicked = Some(i);
                        } else if !selected
                            && (resp.secondary_clicked() || more.as_ref().is_some_and(|m| m.clicked()))
                        {
                            self.set_selection(&[i]);
                            all_sel = std::iter::once(i).collect();
                        }
                    }
                    let mut menu = |ui: &mut egui::Ui, s: &mut Studio| {
                        if cols.compact {
                            let of = menu_of(&[i], &all_sel);
                            if let Some(c) = s.row_menu_items(ui, &of, Some(i), after_bar) {
                                command = Some(c);
                            }
                        } else {
                            s.object_menu_items(ui);
                        }
                        if sequence && !cols.compact {
                            ui.separator();
                            s.sequence_menu_items(ui);
                        }
                    };
                    if let Some(more) = &more {
                        egui::Popup::menu(more).show(|ui| scrolled(ui, |ui| menu(ui, self)));
                    }
                    // (A name cut short is said in full.)
                    let resp = if cut && !editing { resp.on_hover_text(&label) } else { resp };
                    resp.context_menu(|ui| {
                        if cols.compact {
                            scrolled(ui, |ui| menu(ui, self));
                        } else {
                            menu(ui, self);
                        }
                    });
                }
                // (A little below the list counts: one as tall as its rows
                // has nowhere under the last of them to drop on.)
                if let Some(q) = over.filter(|q| {
                    list.x_range().contains(q.x) && q.y >= list.top() && q.y <= list.bottom() + 28.0
                }) {
                    // Below the last row: under them all (sewn first, or
                    // in sewing order last).
                    if drop.is_none()
                        && shown_to_the_end
                        && let Some((rect, indent, within)) =
                            last_row.clone().filter(|(r, ..)| q.y >= r.bottom())
                    {
                        let end = if sewn { self.doc.shapes.len() } else { 0 };
                        // Under them all, as the last row is: in its
                        // group, if it's in one. Left of where that row
                        // starts: out of every group, at the top.
                        let out = within.is_some() && q.x < rect.left() + indent;
                        drop = Some(LayerDrop {
                            before: end,
                            y: rect.bottom(),
                            x: rect.left() + if out { cols.gutter } else { indent },
                            group: if out { None } else { within },
                            onto: None,
                        });
                    }
                    match &drop {
                        // Into a group: its row, outlined.
                        Some(LayerDrop { onto: Some(r), .. }) => {
                            ui.painter().rect_stroke(
                                *r,
                                5.0,
                                Stroke::new(2.0, p.accent),
                                egui::StrokeKind::Inside,
                            );
                        }
                        Some(d) => {
                            ui.painter().line_segment(
                                [Pos2::new(d.x, d.y), Pos2::new(list.right() - 4.0, d.y)],
                                Stroke::new(2.0, p.accent),
                            );
                        }
                        None => {}
                    }
                    // Near the top or bottom of the list, it scrolls.
                    let edge = 22.0;
                    let by = if q.y < list.top() + edge {
                        6.0
                    } else if q.y > list.bottom() - edge {
                        -6.0
                    } else {
                        0.0
                    };
                    if by != 0.0 {
                        ui.scroll_with_delta(Vec2::new(0.0, by));
                        ui.ctx().request_repaint();
                    }
                }
            });
        let list_drawn = ui.cursor().top() - list_top;
        if fixed {
            (drag_start, drop) = (None, None);
        }
        if let Some((members, at)) = swatch_click {
            // The picker edits the selection: everything the block sews.
            (group_click, clicked) = (None, None);
            self.set_selection(&members);
            self.open_picker(at, None);
        }
        self.layer_drag(ui, drag_start, drop);
        if !sequence && let Some(moving) = self.dock_ui.image_drag.clone() {
            let (down, released, escape) = ui.input(|i| (i.pointer.primary_down(), i.pointer.primary_released(), i.key_pressed(egui::Key::Escape)));
            if escape || !down && !released {
                self.dock_ui.image_drag = None;
            } else if released {
                self.dock_ui.image_drag = None;
                if let Some((target, above)) = image_drop {
                    let siblings: Vec<_> = images.iter().filter(|i| images.iter().any(|m| m.id == moving && m.parent_start == i.parent_start)).map(|i| i.id.as_str()).collect();
                    let from = siblings.iter().position(|i| *i == moving);
                    let to = siblings.iter().position(|i| *i == target);
                    if let (Some(a), Some(b)) = (from, to)
                        && !((above && a + 1 == b) || (!above && b + 1 == a))
                    {
                        if let Err(e) = self.structural(|d| { d.reorder_image(&moving, &target, above)?; Ok(()) }) {
                            self.status = tr!("Couldn't change it: {error}", error = e);
                        }
                    }
                }
            } else {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                ui.ctx().request_repaint();
            }
        }
        if let Some(i) = clicked {
            if toggle {
                self.toggle_selected(i);
            } else if !(ui.input(|i| i.pointer.secondary_released()) && all_sel.contains(&i)) {
                self.set_selection(&[i]);
            }
        }
        if let Some((of, flag, others)) = flag_click {
            // Option-click: every other object instead (Illustrator's Hide
            // Others and Lock Others), or all of them back when they
            // already are.
            let of: Vec<usize> = if others {
                (0..self.doc.shapes.len())
                    .filter(|i| !of.contains(i))
                    .collect()
            } else {
                of
            };
            let on = !self.flagged(&of, flag);
            self.set_flag(&of, flag, on);
        }
        // A command from a row's bar: set on the object as the Stitch
        // panel sets it, in one undo step. The list stays as it is: an
        // object with a cut, a stop or a join said of it is no longer
        // moved to shorten the thread's way (see `design::shorten_travel`),
        // which would sew its block in another order, and put another
        // object after it than the one the command was meant for. So its
        // block is kept in the order listed (`keep=1`), as when it's put
        // in order by hand.
        if let Some(uid) = open_text
            && !self.dock_ui.open_texts.remove(&uid)
        {
            self.dock_ui.open_texts.insert(uid);
        }
        if let Some((of, k)) = kind_cmd {
            self.set_kind_of(&of, k);
        }
        // What a letter says of the thread after it: kept on its text.
        if let Some((i, glyph, how)) = letter_cmd
            && i < self.doc.shapes.len()
        {
            let _ = self.structural(|d| {
                let mut said = d.shapes[i].params.letters.take().unwrap_or_default();
                said.retain(|l| l.0 != glyph);
                if let Some(how) = how {
                    said.push((glyph, how));
                    said.sort_by_key(|l| l.0);
                }
                d.shapes[i].params.letters = (!said.is_empty()).then_some(said);
                Ok(())
            });
        }
        if let Some((i, what)) = command
            && i < self.doc.shapes.len()
        {
            let pin = self.block_pin(&self.sequence_order(), &[i]);
            // (Anything but a run there takes the place of the route the
            // thread went on by, and so does nothing set.)
            let route = match what {
                RowCommand::Before(_) => Some(i),
                RowCommand::Trim(_) | RowCommand::Join(None | Some(Join::Jump)) => self.route_to_take_off(i),
                RowCommand::Join(Some(Join::Run)) | RowCommand::Stop(_) => None,
            };
            let done = self.structural(|d| {
                if let Some(j) = route {
                    d.shapes[j].params.via = None;
                }
                let s = &mut d.shapes[i];
                match what {
                    // (Off, in a group that asks for it: said, so it's off.)
                    RowCommand::Before(on) => s.params.trim_before = s.trim_before_setting(on),
                    // (A cut, or on to the next uncut: not both.)
                    RowCommand::Trim(on) => {
                        s.params.trim = on.then_some(true);
                        if on {
                            s.params.join = None;
                        }
                    }
                    RowCommand::Join(join) => {
                        s.params.join = join;
                        if join.is_some() {
                            s.params.trim = None;
                        }
                    }
                    RowCommand::Stop(on) => s.params.stop = on.then_some(true),
                }
                // (Set by hand now, whoever set them before.)
                s.params.agent_set = None;
                pin.apply(d);
                Ok(())
            });
            if done.is_ok() {
                self.dock_ui.sequence_listed = pin.uids;
            }
        }
        if let Some(done) = renamed {
            self.renaming = None;
            if let Some((uid, name)) = done {
                self.rename_object(uid, &name);
            }
        }
        if let Some(members) = group_click {
            if toggle {
                let mut cur = self.sel_indices();
                if members.iter().all(|m| cur.contains(m)) {
                    cur.retain(|m| !members.contains(m));
                } else {
                    cur.extend(members.iter().filter(|m| !all_sel.contains(m)));
                }
                self.set_selection(&cur);
            } else {
                self.set_selection(&members);
            }
        }
        // Bottom bar, like a Mac source list.
        theme::hline(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let add = icon_button(ui, Icon::Plus, tr("Add"), false, theme::PANEL_ICON);
            egui::Popup::menu(&add).show(|ui| {
                if ui.button(tr("Add Text…")).clicked() {
                    self.open_text_window();
                }
                if ui.button(tr("Place…")).clicked() {
                    self.run_action(crate::commands::Action::Place);
                }
                if ui.button(tr("Draw with Pen")).clicked() {
                    self.set_tool(Tool::Pen);
                }
            });
            let has_shapes = !self.sel_indices().is_empty();
            ui.add_enabled_ui(has_shapes || (!sequence && self.has_selection()), |ui| {
                if icon_button(ui, Icon::Minus, tr("Delete"), false, theme::PANEL_ICON).clicked() {
                    self.delete_selection();
                }
            });
            ui.add_enabled_ui(has_shapes, |ui| {
                ui.add_space(theme::space::S);
                // Up the list is up the stack, sewn later; in sewing
                // order it's sewn earlier.
                let (up, down) = if self.layers_sewn() {
                    ((tr("Sew earlier"), -1), (tr("Sew later"), 1))
                } else {
                    ((tr("Sew later"), 1), (tr("Sew earlier"), -1))
                };
                let mut step = None;
                if icon_button(ui, Icon::ArrowUp, up.0, false, theme::PANEL_ICON).clicked() {
                    step = Some(up.1);
                }
                if icon_button(ui, Icon::ArrowDown, down.0, false, theme::PANEL_ICON).clicked() {
                    step = Some(down.1);
                }
                match step {
                    Some(d) if sequence && !fixed => self.sequence_step(d),
                    Some(d) if !sequence => self.move_selected(d),
                    _ => {}
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let n = self.doc.shapes.len() + images.len();
                let layers = trn!("{n} layer", "{n} layers", n = n);
                if fixed {
                    caption(ui, tr("Cap order")).on_hover_text(tr(
                        "Cap order decides the sequence (Document panel): nothing to drag to.",
                    ));
                } else if sequence {
                    // (The Sequence panel counts what it lists: its color
                    // blocks, and the trims (as the Threads panel had them).
                    // (The machine's count, when the plan is of the
                    // document as it is.)
                    let k = if self.sequence_planned() {
                        self.design.blocks.len()
                    } else {
                        self.dock_ui.seq_runs.iter().filter(|r| r.at.is_some()).count()
                    };
                    let blocks = trn!("{n} color block", "{n} color blocks", n = k);
                    let trims = trn!("{n} trim", "{n} trims", n = self.design.trim_count());
                    let changes = trn!(
                        "{n} change",
                        "{n} changes",
                        n = self.design.blocks.len().saturating_sub(1)
                    );
                    // (The trims: a click keeps every row's showing, or
                    // lets them go again. Right to left: last first.)
                    let on = self.dock.sequence_commands;
                    let blocks = format!("{blocks} ·");
                    // (Where there isn't room for both, the blocks are in
                    // the trims' hover text; nor for that, it's cut short.)
                    let font = egui::FontId::proportional(11.0);
                    let long = |s: &str| {
                        ui.painter()
                            .layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE)
                            .size()
                            .x
                    };
                    let both = long(&trims) + ui.spacing().item_spacing.x + long(&blocks)
                        <= ui.available_width();
                    let text = egui::RichText::new(trims).size(11.0).color(if on {
                        pal_ui(ui).text
                    } else {
                        pal_ui(ui).secondary
                    });
                    let toggle = ui
                        .add(egui::Label::new(text).truncate().sense(Sense::click()))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if on {
                            tr("Showing every row's trims and stops. Click to show them only for the row you point at.")
                        } else {
                            tr("Click to show every row's trims and stops all the time")
                        });
                    if toggle.clicked() {
                        self.dock.sequence_commands = !on;
                        self.dock.save();
                    }
                    let more = format!("{} · {}", layers, changes);
                    if both {
                        caption(ui, blocks).on_hover_text(more);
                    } else {
                        toggle.on_hover_text([blocks, more].join(" "));
                    }
                } else {
                    let text = egui::RichText::new(layers).size(11.0).color(pal_ui(ui).secondary);
                    ui.add(egui::Label::new(text).truncate());
                }
            });
        });
        // (Less the list as it was drawn, not as it was asked for.)
        self.dock_ui.layers_overhead[usize::from(sequence)] =
            (ui.cursor().top() - body_top - list_drawn + theme::pad().sum().y).max(0.0);
    }

    /// Layers dragged in the Layers list (after VectorCraft's): `start`
    /// begins a drag of those objects, called `label`; while one's under
    /// way a dimmed copy of the row follows the pointer; and when the
    /// button's let go they move to `drop` (before the object numbered so
    /// in the sewing order, which in the list is under its row; the line
    /// there shows where), as one undo step. Escape, or
    /// letting go anywhere else, leaves them where they were.
    fn layer_drag(
        &mut self,
        ui: &egui::Ui,
        start: Option<(Vec<usize>, String, Option<String>)>,
        drop: Option<LayerDrop>,
    ) {
        if let Some((moving, label, group)) = start {
            let uids = moving
                .iter()
                .filter_map(|&i| self.doc.shapes.get(i))
                .map(|s| s.uid)
                .collect();
            self.dock_ui.layer_drag = Some((uids, label, group));
            self.dock_ui.drag_in_sequence = self.dock_ui.in_sequence;
        }
        // (A drag in the other list, when both are showing, is its own.)
        if self.dock_ui.drag_in_sequence != self.dock_ui.in_sequence {
            return;
        }
        let Some((uids, label, dragged_group)) = self.dock_ui.layer_drag.clone() else {
            return;
        };
        let (down, released, escape, at) = ui.input(|i| {
            (
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.key_pressed(egui::Key::Escape),
                i.pointer.interact_pos(),
            )
        });
        if escape || (!down && !released) {
            self.dock_ui.layer_drag = None;
            return;
        }
        if released {
            self.dock_ui.layer_drag = None;
            if let Some(d) = drop.as_ref().filter(|_| self.dock_ui.in_sequence) {
                // (The Sequence panel: where they're sewn, and no more.)
                let moving = self.uid_indices(&uids);
                self.sequence_move(&moving, d.before);
            } else if let Some(d) = drop {
                let moving = self.uid_indices(&uids);
                // Into another group than they're in (or out of theirs):
                // that, and where they're sewn; else only where.
                let regroup = match &dragged_group {
                    // A group's row: its layers join another group it's
                    // dropped in or on (the two are merged). Dropped
                    // anywhere else it's moved as it is, still a group.
                    Some(g) => d.group.as_ref().is_some_and(|to| {
                        to != g
                            && !moving
                                .iter()
                                .any(|&i| self.doc.shapes[i].groups.contains(to))
                    }),
                    None => moving.iter().any(|&i| self.shown_group(i) != d.group),
                };
                if regroup {
                    if self.drop_layers(&moving, d.before, d.group.as_deref()) {
                        // (Dropped among a group's layers, they show there.)
                        if let (Some(g), Some(&i), None) = (
                            d.group.as_deref(),
                            self.uid_indices(&uids).first(),
                            d.onto,
                        ) && !self.run_open(g, i)
                        {
                            self.toggle_run(g, i);
                        }
                    }
                } else {
                    self.move_layers(&moving, d.before);
                }
            }
            return;
        }
        // The copy at the pointer.
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(at) = at {
            let p = pal_ui(ui);
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("layer-drag-ghost"),
            ));
            let galley =
                painter.layout_no_wrap(label, egui::FontId::proportional(13.0), Color32::WHITE);
            let r = Rect::from_min_size(
                at + Vec2::new(12.0, -11.0),
                galley.size() + Vec2::new(16.0, 8.0),
            );
            painter.rect_filled(r, 5.0, p.accent.gamma_multiply(0.75));
            painter.galley(r.min + Vec2::new(8.0, 4.0), galley, Color32::WHITE);
        }
        ui.ctx().request_repaint();
    }

    /// Stitch type and editing commands for the selection (context menus).
    /// Give the object with this uid the name typed for it in the Objects
    /// list (one undo step). Nothing typed, or the name it has: no change.
    pub(crate) fn rename_object(&mut self, uid: usize, name: &str) {
        let Some(i) = self.doc.shapes.iter().position(|s| s.uid == uid) else {
            return;
        };
        let name = name.trim();
        let had = self.names.get(i).cloned().unwrap_or_default();
        if name.is_empty() || name == had.strip_suffix(" (outline)").unwrap_or(&had) {
            return;
        }
        match self.structural(|d| d.rename(i, name)) {
            Ok(()) => {
                // (Writing the name can move objects in the list.)
                if let Some(at) = self.doc.shapes.iter().position(|s| s.uid == uid) {
                    self.set_selection(&[at]);
                }
                self.names = self.doc.object_names();
                self.status = tr!("Renamed to {name}.", name = name);
            }
            Err(e) => self.status = tr!("Couldn't rename it: {error}.", error = e),
        }
    }

    /// What the thread can do after an object: each one's mark and name,
    /// whether it's set, and what choosing it does, and to which object
    /// (one that's set is taken off; nothing set, ZigZag decides). Nothing
    /// to do where it can't be chosen.
    fn after_choices(&self, bar: AfterBar) -> [(Mark, &'static str, bool, Option<(usize, RowCommand)>); 4] {
        let AfterBar { i, next_cut, routed, block_end, thread_end, .. } = bar;
        // (A cut and a stop each their own, as in the Stitch panel: both
        // can be set.)
        let pr = &self.doc.shapes[i].params;
        let (trim, stop) = (pr.trim == Some(true), pr.stop == Some(true));
        let cut = match next_cut.filter(|_| !trim) {
            // (The next object's Trim Before: taken off there.)
            Some(j) => (j, RowCommand::Before(false)),
            None => (i, RowCommand::Trim(!trim)),
        };
        // (The last of its thread has nothing to set: the thread ends
        // there, so a cut or a stop comes to nothing in any file, and
        // there's nothing to go on to. What's set can still be taken off.)
        let offer = |on: bool, set: (usize, RowCommand)| (on || !thread_end).then_some(set);
        let trimmed = trim || next_cut.is_some();
        // Or not cut, however far the next is: the needle carried there, or
        // sewn there (one or neither, and not with a cut).
        let set = if routed { Some(Join::Run) } else { pr.join };
        let join = |join: Join| {
            let on = set == Some(join);
            let set = (i, RowCommand::Join((!on).then_some(join)));
            (on, (on || !block_end).then_some(set))
        };
        let (jump, run) = (join(Join::Jump), join(Join::Run));
        [
            (Mark::Trim, tr("Trim After"), trimmed, offer(trimmed, cut)),
            (Mark::Jump, tr("Jump to Next"), jump.0, jump.1),
            (Mark::Run, tr("Run to Next"), run.0, run.1),
            (Mark::Stop, tr("Stop"), stop, offer(stop, (i, RowCommand::Stop(!stop)))),
        ]
    }

    /// [`Self::after_choices`] as a small bar of buttons under a row's mark
    /// (as the canvas's bar under a selection): each named when pointed at,
    /// those set lit. What was clicked.
    fn after_bar(&self, ui: &mut egui::Ui, bar: AfterBar) -> Option<(usize, RowCommand)> {
        let p = pal_ui(ui);
        let mut command = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (mark, label, on, choose) in self.after_choices(bar) {
                let Some(choose) = choose else {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, false, label)
                    });
                    paint_mark(ui.painter(), r, mark, p.tertiary);
                    resp.on_hover_text(nothing_after());
                    continue;
                };
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, on, label)
                });
                if on {
                    ui.painter().rect_filled(r, 6.0, p.pressed);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, 6.0, p.hover);
                }
                let ink = if on && !bar.by_agent {
                    p.accent
                } else if on || resp.hovered() {
                    p.text
                } else {
                    p.secondary
                };
                paint_mark(ui.painter(), r, mark, ink);
                if resp.on_hover_text(label).clicked() {
                    command = Some(choose);
                }
            }
        });
        command
    }

    /// A row's stitch types, as a small bar, for the objects `of`: the
    /// first few that any of them can have, in the order they're kept in
    /// (the one in use always among them), and the rest under "…" (`more`
    /// keeps whether they're showing). The one picked: as in the Stitch
    /// panel, the one in use turns their stitching off.
    fn kind_bar(&self, ui: &mut egui::Ui, of: &[usize], more: egui::Id) -> Option<Kind> {
        const FEW: usize = 4;
        let shapes = || of.iter().filter_map(|&i| self.doc.shapes.get(i));
        let kind = |s: &zigzag::svg::Shape| s.params.kind.unwrap_or(Kind::Fill);
        let first = shapes().next().map(kind)?;
        let current = shapes().all(|s| kind(s) == first).then_some(first);
        let filled = shapes().any(|s| matches!(s.geometry, Geometry::Fill { .. }));
        let can: Vec<Vec<Kind>> = shapes().map(allowed_kinds).collect();
        let kinds: Vec<Kind> = in_order(&ALL_KINDS, &self.dock.stitch_order)
            .into_iter()
            .filter(|k| *k != Kind::Skip && can.iter().any(|c| c.contains(k)))
            .collect();
        let all = ui.data(|d| d.get_temp::<bool>(more)).unwrap_or(false);
        // (None put away where that would be only one, in "…"'s place.)
        let folds = kinds.len() > FEW + 1;
        let shown: Vec<Kind> = match kinds.iter().position(|&k| Some(k) == current) {
            _ if all || !folds => kinds.clone(),
            Some(at) if at >= FEW => {
                kinds[..FEW - 1].iter().copied().chain([kinds[at]]).collect()
            }
            _ => kinds[..FEW].to_vec(),
        };
        let mut picked = None;
        let tiles: Vec<Option<Kind>> =
            shown.into_iter().map(Some).chain(folds.then_some(None)).collect();
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        for row in tiles.chunks(FEW + 1) {
            ui.horizontal(|ui| {
                for &k in row {
                    let Some(k) = k else {
                        let (icon, label) = if all {
                            (Icon::ChevronLeft, tr("Fewer Stitch Types"))
                        } else {
                            (Icon::More, tr("More Stitch Types"))
                        };
                        if icon_button(ui, icon, label, false, theme::PANEL_ICON).clicked() {
                            ui.data_mut(|d| d.insert_temp(more, !all));
                        }
                        continue;
                    };
                    let on = current == Some(k);
                    let mut r = kind_choice(ui, k, on);
                    if on {
                        r = r.on_hover_text(tr("Click again to turn its stitching off."));
                    } else {
                        r = r.on_hover_text(kind_help(k, filled));
                    }
                    if r.clicked() {
                        picked = Some(if on { Kind::Skip } else { k });
                    }
                }
            });
        }
        picked
    }

    /// A Compact row's menu (its ⋮, a right-click or a finger held on it):
    /// first what the row itself has no room for, for the layers `of` (its
    /// own, or the selection it's in), then the selection's. `rename`: the
    /// one object it's of. `bar`: what the thread does after that. What's
    /// hidden or locked can't be selected, so it's shown or unlocked here.
    fn row_menu_items(
        &mut self,
        ui: &mut egui::Ui,
        of: &[usize],
        rename: Option<usize>,
        bar: Option<AfterBar>,
    ) -> Option<(usize, RowCommand)> {
        use crate::flyout::{RowIcon, menu_heading, menu_row, menu_separator};
        ui.spacing_mut().item_spacing.y = 0.0;
        for (flag, set, unset, set_icon, unset_icon) in [
            (Flag::Hide, tr("Hide"), tr("Show"), Icon::EyeOff, Icon::Eye),
            (Flag::Lock, tr("Lock"), tr("Unlock"), Icon::Lock, Icon::Lock),
        ] {
            let on = self.flagged(of, flag);
            let (label, icon) = if on { (unset, unset_icon) } else { (set, set_icon) };
            if menu_row(ui, RowIcon::Icon(icon), label, "", false, true).clicked() {
                self.set_flag(of, flag, !on);
                ui.close();
            }
        }
        if let Some(i) = rename.filter(|&i| i < self.doc.shapes.len())
            && menu_row(ui, RowIcon::Icon(Icon::Pencil), tr("Rename"), "", false, true).clicked()
        {
            let label = self.names.get(i).cloned().unwrap_or_default();
            let name = label.strip_suffix(" (outline)").unwrap_or(&label);
            self.renaming = Some((self.doc.shapes[i].uid, name.to_string(), true));
            ui.close();
        }
        let mut command = None;
        if let Some(bar) = bar {
            menu_separator(ui);
            menu_heading(ui, tr("After this object"));
            for (mark, label, on, choose) in self.after_choices(bar) {
                let row = menu_row(ui, RowIcon::Mark(mark), label, "", on, choose.is_some());
                match choose {
                    Some(choose) if row.clicked() => {
                        command = Some(choose);
                        ui.close();
                    }
                    Some(_) => {}
                    None => {
                        row.on_hover_text(nothing_after());
                    }
                }
            }
        }
        if of.iter().any(|&i| self.free(i)) {
            menu_separator(ui);
            self.object_menu_items(ui);
        }
        command
    }

    pub fn object_menu_items(&mut self, ui: &mut egui::Ui) {
        use crate::commands::Action as A;
        use crate::flyout::{RowIcon, menu_heading, menu_row, menu_separator};
        let Some(i) = self.sel_index() else {
            ui.label(tr("Nothing selected"));
            return;
        };
        ui.set_min_width(240.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        // Stitch types, each with its icon; a square beside the current one.
        menu_heading(ui, tr("Stitch Type"));
        let current = self.doc.shapes[i].params.kind.unwrap_or(Kind::Fill);
        for k in allowed_kinds(&self.doc.shapes[i]) {
            if menu_row(ui, RowIcon::Kind(k), kind_label(k), "", current == k, true).clicked() {
                self.set_kind_selected(k);
                ui.close();
            }
        }
        menu_separator(ui);
        self.action_row(
            ui,
            A::Duplicate,
            tr("Duplicate"),
            RowIcon::Icon(Icon::Duplicate),
        );
        self.action_row(ui, A::Copy, tr("Copy"), RowIcon::None);
        self.action_row(ui, A::Paste, tr("Paste"), RowIcon::None);
        menu_separator(ui);
        self.action_row(ui, A::Group, tr("Group"), RowIcon::None);
        self.action_row(ui, A::Ungroup, tr("Ungroup"), RowIcon::None);
        menu_separator(ui);
        self.action_row(ui, A::FlipH, tr("Flip Horizontal"), RowIcon::Icon(Icon::FlipH));
        self.action_row(ui, A::FlipV, tr("Flip Vertical"), RowIcon::Icon(Icon::FlipV));
        // The arrows point where it goes in the Layers list.
        let (last, first) = if self.layers_sewn() {
            (Icon::ArrowDown, Icon::ArrowUp)
        } else {
            (Icon::ArrowUp, Icon::ArrowDown)
        };
        self.action_row(ui, A::BringToFront, tr("Sew Last"), RowIcon::Icon(last));
        self.action_row(ui, A::SendToBack, tr("Sew First"), RowIcon::Icon(first));
        // Re-read the active selection in case an action above reordered or
        // changed the document.
        let Some(i) = self.sel_index() else {
            return;
        };
        // One path drawing several shapes: offer to split it up.
        let compound = match &self.doc.shapes[i].geometry {
            zigzag::svg::Geometry::Fill { rings, .. } => rings.len() > 1,
            zigzag::svg::Geometry::Stroke { lines, .. } => lines.len() > 1,
        };
        if compound && self.doc.lettering(i).is_none() {
            menu_separator(ui);
            self.action_row(
                ui,
                A::ReleaseCompound,
                tr("Release Compound Path"),
                RowIcon::None,
            );
        }
        // A filled shape with no outline yet: offer one.
        if self.can_outline(i) {
            menu_separator(ui);
            self.action_row(
                ui,
                A::AddOutline,
                tr("Add Outline"),
                RowIcon::Icon(Icon::AddOutline),
            );
        } else if self.outline_index(i).is_some() {
            menu_separator(ui);
            self.action_row(
                ui,
                A::RemoveOutline,
                tr("Remove Outline"),
                RowIcon::Icon(Icon::NoOutline),
            );
        }
        menu_separator(ui);
        if menu_row(ui, RowIcon::Icon(Icon::Close), tr("Delete"), "", false, true).clicked() {
            self.delete_selection();
            ui.close();
        }
    }

    /// The design's issues, a list scrolling within `max_h`: each one's
    /// object (click it to select it) and what's wrong, dividers between.
    pub(crate) fn issues_body(&mut self, ui: &mut egui::Ui, max_h: f32) {
        let p = pal_ui(ui);
        if self.issues.is_empty() {
            egui::Frame::new().inner_margin(ISSUE_PAD).show(ui, |ui| {
                caption(ui, tr("No problems found."));
            });
            return;
        }
        let mut pick = None;
        let list = egui::ScrollArea::vertical()
            .id_salt("issues")
            .max_height(max_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (k, issue) in self.issues.iter().enumerate() {
                    if k > 0 {
                        divider(ui);
                    }
                    let (c, icon) = match issue.level {
                        Level::Error => (p.error, Icon::Warning),
                        Level::Warning => (p.warning, Icon::Warning),
                        Level::Info => (p.secondary, Icon::Info),
                    };
                    // The whole row selects its object: a wash under it
                    // when hovered (painted once its size is known).
                    let wash = ui.painter().add(egui::Shape::Noop);
                    let row = egui::Frame::new()
                        .inner_margin(ISSUE_PAD)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = theme::space::S;
                                let (r, _) = ui.allocate_exact_size(
                                    Vec2::splat(theme::STATUS_ICON),
                                    Sense::hover(),
                                );
                                icons::paint(ui.painter(), r, icon, c);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = theme::space::XS;
                                    if let Some(i) = issue.shape {
                                        let name = self.names.get(i).cloned().unwrap_or_default();
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(name).size(12.5).color(p.text),
                                            )
                                            .selectable(false),
                                        );
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&issue.message)
                                                .size(12.0)
                                                .color(p.secondary),
                                        )
                                        .wrap()
                                        .selectable(false),
                                    );
                                });
                            });
                        })
                        .response
                        .rect;
                    if let Some(i) = issue.shape {
                        let name = self.names.get(i).cloned().unwrap_or_default();
                        let r = ui
                            .interact(row, ui.make_persistent_id(("issue", k)), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                tr!("Issue: {name}", name = name),
                            )
                        });
                        if r.hovered() {
                            ui.painter()
                                .set(wash, egui::Shape::rect_filled(row, 0.0, p.hover));
                        }
                        if r.clicked() {
                            pick = Some(i);
                        }
                    }
                }
            });
        // (A list is as tall as its issues were the frame before: when they
        // change, or it's first shown, it's a frame short of them, the last
        // line cut off at the foot. Drawn again at once, at its size.)
        if list.content_size.y.min(max_h) > list.inner_rect.height() + 0.5 {
            ui.ctx().request_repaint();
        }
        if let Some(i) = pick {
            self.set_selection(&[i]);
        }
    }

    // ------------------------------------------------------------ right dock

    /// What the Stitch panel's header shows: the selection and its stitches.
    /// Whether what's selected has several stitch types (see
    /// `stitch_body`, which has no settings for those).
    fn several_kinds(&self) -> bool {
        if self.sel_indices().len() < 2 {
            return false;
        }
        let kind = |i: usize| self.doc.shapes[i].params.kind.unwrap_or(Kind::Fill);
        let of = self.subjects();
        of.iter().any(|&i| kind(i) != kind(of[0]))
    }

    fn stitch_header(&self) -> Option<(String, String)> {
        let i = self.sel_index()?;
        let mut sel = self.sel_indices();
        let count = sel.len();
        let what = if count > 1 {
            sel.sort_unstable();
            match self.doc.shapes[i]
                .groups
                .iter()
                // (The group, or the run of it that Layers lists as one.)
                .find(|g| self.group_members(g) == sel || self.group_run(g, i) == sel)
            {
                Some(g) => trn!(
                    "{group} · {n} object",
                    "{group} · {n} objects",
                    n = count,
                    group = self.group_label(g)
                ),
                None => trn!("{n} object", "{n} objects", n = count),
            }
        } else {
            self.names.get(i).cloned().unwrap_or_default()
        };
        // (A shape selected with its own outline is the shape.)
        let what = match self.subjects()[..] {
            [only] if count > 1 => self.names.get(only).cloned().unwrap_or_default(),
            _ => what,
        };
        let stitches: usize = sel
            .iter()
            .map(|&j| self.design.per_shape.get(j).copied().unwrap_or(0))
            .sum();
        // (The count as `fmt_int` writes it: "12,480".)
        Some((
            what,
            trn!("{count} stitch", "{count} stitches", n = stitches, count = fmt_int(stitches)),
        ))
    }

    fn stitch_body(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = theme::space::S;
        let p = pal_ui(ui);
        // (A shape selected with its own outline is the shape.)
        let subjects = self.subjects();
        let Some(&i) = subjects.first() else {
            let collapse = self.dock.stitch_types_collapse;
            stitch_type_guide(ui, collapse, &mut self.dock.stitch_order);
            return;
        };
        let count = subjects.len();
        let current = self.doc.shapes[i].params.kind.unwrap_or(Kind::Fill);
        // (All selected sewn the same way: then clicking it again turns them
        // off. Mixed, none is the one in use, and any of them makes all
        // those that can be sewn so this type.)
        let all_current = subjects
            .iter()
            .all(|&j| self.doc.shapes[j].params.kind.unwrap_or(Kind::Fill) == current);
        // The stitch type: the main decision for every object. For multi-
        // selection, count how many selected objects can take each kind.
        let n_fills = subjects
            .iter()
            .filter(|&&j| matches!(self.doc.shapes[j].geometry, Geometry::Fill { .. }))
            .count();
        let takes = |k: Kind| match k {
            Kind::Satin | Kind::Run | Kind::Blanket | Kind::Manual | Kind::Skip => count,
            _ => n_fills,
        };
        let filled = matches!(self.doc.shapes[i].geometry, Geometry::Fill { .. });
        let mut kind_clicked = None;
        let how = self.advanced_rows("stitch");
        let fewer_kinds = self.prefs.compact && how == (Advanced::Folded { open: false });
        // Tiles in four even columns that fill the width; three in a
        // narrow panel, so each name has room.
        let gap = theme::space::XS;
        let cols = if theme::narrow(ui) { 3 } else { 4 };
        let tile_w = ((ui.available_width() - (cols - 1) as f32 * gap) / cols as f32).floor();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            // (Every type, always in the same place: the ones this object
            // can't take are dimmed, and say why.)
            // (In the order the row has them, as dragged there. No tile for
            // Off: the stitch type in use, clicked again, turns it off.)
            let kinds: Vec<Kind> =
                crate::widgets::in_order(&crate::widgets::ALL_KINDS, &self.dock.stitch_order)
                    .into_iter()
                    .filter(|&k| k != Kind::Skip)
                    .collect();
            // (In the Compact layout, the first two rows of them until More's
            // clicked, the one in use in the last place if it's past it.)
            // (Mixed, the last place is for what says so.)
            let few = if fewer_kinds { 2 * cols } else { kinds.len() };
            let mut shown: Vec<Option<Kind>> = match kinds.iter().position(|&k| k == current) {
                _ if !all_current && fewer_kinds => kinds[..few - 1].iter().copied().map(Some).collect(),
                Some(at) if at >= few => {
                    kinds[..few - 1].iter().copied().chain([current]).map(Some).collect()
                }
                _ => kinds[..few.min(kinds.len())].iter().copied().map(Some).collect(),
            };
            if !all_current {
                shown.push(None);
            }
            for row in shown.chunks(cols) {
                ui.horizontal(|ui| {
                    for &k in row {
                        let Some(k) = k else {
                            crate::widgets::several_kinds_tile(ui, tile_w, 52.0).on_hover_text(tr(
                                "The selected objects have different stitch types. Pick one to use it for all of them.",
                            ));
                            continue;
                        };
                        let n = takes(k);
                        if n == 0 {
                            kind_tile(ui, k, false, false, tile_w, 52.0)
                                .on_hover_text(crate::widgets::kind_unavailable(k));
                        } else {
                            let on = all_current && k == current;
                            let r = kind_tile(ui, k, on, true, tile_w, 52.0);
                            let r = if on {
                                r.on_hover_text(format!(
                                    "{}\n{}",
                                    kind_help(k, filled),
                                    tr("Click again to turn its stitching off.")
                                ))
                            } else if n < count {
                                r.on_hover_text(format!(
                                    "{}\n{}",
                                    kind_help(k, filled),
                                    tr!(
                                        "{n} of the {count} selected can have this stitch type.",
                                        n = n,
                                        count = count
                                    )
                                ))
                            } else {
                                r.on_hover_text(kind_help(k, filled))
                            };
                            if r.clicked() {
                                kind_clicked = Some(if on { Kind::Skip } else { k });
                            }
                        }
                    }
                });
            }
        });
        if all_current && current == Kind::Skip {
            caption(ui, tr("Off: not stitched. Pick a stitch type to stitch it."));
        }
        // A satin that's sewn as a fill (too wide, say) says so here, under
        // the type it's set to, not down among the other notes: once,
        // however many of its parts are (each letter of a text, say). What's
        // said of each is there when it's opened.
        if all_current && current == Kind::Satin {
            let mut said: Vec<&str> = Vec::new();
            for issue in self.issues.iter().filter(|x| {
                x.shape == Some(i) && x.message.starts_with(zigzag::checks::SAID_FILLED)
            }) {
                if !said.contains(&issue.message.as_str()) {
                    said.push(&issue.message);
                }
            }
            if !said.is_empty() {
                let of = (self.doc.shapes[i].uid, zigzag::checks::SAID_FILLED);
                theme::callout_brief(ui, of, p.warning, Icon::Warning, &said.join("\n"));
            }
        }
        if let Some(k) = kind_clicked {
            self.set_kind_selected(k);
        }
        // Mixed, they've no settings in common: a fill's spacing is between
        // its rows, a blanket stitch's between its prongs. (There are more
        // types to pick from, in the Compact layout.)
        if !all_current {
            self.show_more(ui, "stitch", how, self.prefs.compact);
            return;
        }
        // The thread color is picked from the swatch in the tool strip.
        let f = self.doc.settings.fabric();
        theme::section_break(ui);

        let default_width = design::default_satin_width(&self.doc.shapes[i]);
        // Only a satin needs its width (worked out once, not every frame;
        // not at all while its text is being typed, when every keystroke
        // would mean finding the rails of every letter again; and not
        // before its stitches are planned: see `satin_info_shown`).
        let satin_width = if current == Kind::Satin && !self.typing_into(i) {
            self.satin_info_shown(i)
                .map_or(default_width, |info| info.mean_width)
        } else if current == Kind::Satin {
            default_width
        } else {
            0.0
        };
        // (What the settings are of, for where their rows are.)
        let uids: Vec<usize> = subjects.iter().map(|&j| self.doc.shapes[j].uid).collect();
        let of = (self.active_tab(), uids, current);
        let mut to_angle_tool = false;
        let color_now = self.doc.shapes[i].color;
        // (As it was, to tell what's changed for the rest of the selection.)
        let was = (count > 1).then(|| self.doc.shapes[i].params.clone());
        let mixed = {
            let shapes = &self.doc.shapes;
            let rest: Vec<_> = subjects[1..].iter().map(|&j| &shapes[j]).collect();
            Mixed::of(&shapes[i], &rest, &f)
        };
        let pr = &mut self.doc.shapes[i].params;
        let mut rows = |fm: &mut Form| match current {
            Kind::Fill => {
                if fm.basic() {
                    fm.row(tr("Angle"), |ui, lid| {
                        let shown = pr.angle.unwrap_or(defaults::FILL_ANGLE);
                        let mut v = shown;
                        // (As long as the others': the Angle tool's button
                        // is past the value.)
                        const TOOL: f32 = 22.0;
                        ui.spacing_mut().slider_width = theme::slider_w(ui, 100.0, 0.0);
                        let many = mixed.has(Setting::Angle);
                        let r = theme::slider_of(ui, &mut v, many, -90.0..=90.0, 1.0).labelled_by(lid);
                        let (d, typed) = theme::number_of(ui, &mut v, many, "°", |d| d.range(-90.0..=90.0));
                        // Only a user's change counts: the slider snaps to whole
                        // degrees, and a non-uniform scale leaves fractions.
                        let touched = r.dragged()
                            || r.clicked()
                            || r.has_focus()
                            || d.dragged()
                            || d.has_focus()
                            || d.lost_focus();
                        let set = many && (theme::slid(&r) || typed);
                        mixed.set(Setting::Angle, set);
                        if set || ((r.changed() || d.changed()) && touched && v != shown) {
                            pr.angle = Some(v);
                        }
                        let tip = tr("Drag across the shape to set the angle (G)");
                        let clicked = if theme::snug(ui) {
                            // (Beside the value, or in what's left at the
                            // panel's edge and a little of its margin,
                            // clear of the value at its widest, -90°; in a
                            // narrow panel always there,
                            // so as not to move with the value. It's given
                            // no room in the row, whose bar would be
                            // shorter for it.)
                            const SIDE: f32 = TOOL - 2.0;
                            let beside = d.rect.right() + ui.spacing().item_spacing.x + SIDE / 2.0;
                            let edge = ui.max_rect().right() - 2.0;
                            let x = if theme::narrow(ui) { edge } else { beside.min(edge) };
                            let at = Pos2::new(x, d.rect.center().y);
                            let place = Rect::from_center_size(at, Vec2::splat(SIDE));
                            let mut over = ui.new_child(egui::UiBuilder::new().max_rect(place));
                            icon_button(&mut over, Icon::Angle, tip, false, SIDE).clicked()
                        } else {
                            icon_button(ui, Icon::Angle, tip, false, TOOL).clicked()
                        };
                        if clicked {
                            to_angle_tool = true;
                        }
                    });
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Spacing"),
                        &mut pr.spacing,
                        f.fill_spacing,
                        0.15..=0.8,
                        " mm",
                        0.01,
                        tr("Row spacing: smaller is denser"),
                    );
                }
                if fm.rare(pr.fill_fade() != 0.0 || mixed.has(Setting::Fade)) {
                    fm.row(tr("Fade"), |ui, lid| {
                        // (Kept with its side: negative fades from the other.)
                        let shown = pr.fade.unwrap_or(0.0);
                        let mut v = shown.abs();
                        let many = mixed.has(Setting::Fade);
                        let flip = if shown != 0.0 && !many { theme::small_button_w(ui, tr("Flip")) } else { 0.0 };
                        ui.spacing_mut().slider_width = theme::slider_w(ui, 100.0, flip);
                        let r = theme::slider_of(ui, &mut v, many, 0.0..=100.0, 1.0)
                            .labelled_by(lid)
                            .on_hover_text(tr(
                                "Opens the rows up across the shape, down to bare cloth at 100%",
                            ));
                        let (d, typed) = theme::number_of(ui, &mut v, many, "%", |d| d.range(0.0..=100.0));
                        let set = many && (theme::slid(&r) || typed);
                        mixed.set(Setting::Fade, set);
                        if set || ((r.changed() || d.changed()) && v != shown.abs()) {
                            // (None said outright, `fade=0`: in a group that
                            // fades, it's how this one doesn't.)
                            pr.fade = Some(if v <= 0.0 {
                                0.0
                            } else if !many && shown < 0.0 {
                                -v
                            } else {
                                v
                            });
                        }
                        if shown != 0.0
                            && !many
                            && ui
                                .add(egui::Button::new(tr("Flip")).small())
                                .on_hover_text(tr("Fade from the other side"))
                                .clicked()
                        {
                            pr.fade = Some(-shown);
                        }
                    });
                }
                if fm.advanced(pr.len.is_some() || mixed.has(Setting::Len)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Len,
                        tr("Length"),
                        &mut pr.len,
                        f.fill_len,
                        1.5..=7.0,
                        " mm",
                        0.1,
                        tr("Longest stitch in a row"),
                    );
                }
                if fm.advanced(pr.pull.is_some() || mixed.has(Setting::Pull)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Pull,
                        tr("Pull comp."),
                        &mut pr.pull,
                        f.fill_pull,
                        0.0..=0.6,
                        " mm",
                        0.05,
                        tr("Extends rows at the edges to counter fabric pulling in"),
                    );
                }
                // (A fill that fades sews none: no box to say it does.)
                if (pr.fill_fade() == 0.0 || mixed.has(Setting::Fade))
                    && fm.advanced(
                        !pr.underlay_on()
                            || pr.fill_underlay.is_some()
                            || mixed.has(Setting::Underlay),
                    )
                {
                    let parts = [
                        (
                            fill_underlay::WALK,
                            tr("Edge walk"),
                            tr("A run just inside the edge: keeps the edges from curling"),
                        ),
                        (
                            fill_underlay::ROWS,
                            trc("underlay", "Rows"),
                            tr("Sparse rows across the fill's: hold the cloth flat under it"),
                        ),
                    ];
                    let now = pr.fill_underlay_asked(&f);
                    let auto = pr.fill_underlay.is_none() && pr.underlay_on();
                    let tip = if f.fill_edge_walk {
                        tr("What this fabric needs: an edge walk and rows")
                    } else {
                        tr("What this fabric needs: rows")
                    };
                    let many = mixed.has(Setting::Underlay);
                    if let Some(set) =
                        underlay_rows(fm, "fill-underlay", &parts, now, auto, tip, many)
                    {
                        pr.fill_underlay = set;
                        pr.underlay = None;
                        mixed.set(Setting::Underlay, true);
                    }
                }
                if fm.basic() {
                    motif_rows(fm, pr, true, &mixed);
                }
            }
            Kind::Motif => {
                if fm.basic() {
                    motif_rows(fm, pr, false, &mixed);
                }
                if fm.advanced(pr.len.is_some() || mixed.has(Setting::Len)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Len,
                        tr("Length"),
                        &mut pr.len,
                        f.run_len,
                        1.0..=5.0,
                        " mm",
                        0.1,
                        tr("Longest stitch along the motif"),
                    );
                }
            }
            Kind::Satin => {
                if fm.basic() {
                    if filled {
                        fm.row(tr("Shape"), |ui, _| {
                            let mut border = pr.is_border();
                            if mixed_choice(&mixed, Setting::Border, |many| theme::segmented_of(
                                ui,
                                "satin-shape",
                                &mut border,
                                &[(false, tr("Column")), (true, tr("Border"))], many)) {
                                pr.border = border.then_some(true);
                            }
                        });
                    }
                    // (Overlapping strokes aren't offered: they leave more letters
                    // with seams and satin piled three deep than columns do. An
                    // object that has them can be put back.)
                    if filled
                        && !pr.is_border()
                        && !mixed.has(Setting::Border)
                        && (pr.satin_overlap() || mixed.has(Setting::Overlap))
                    {
                        fm.row(trc("satin", "Columns"), |ui, _| {
                            let mut overlap = pr.satin_overlap();
                            let r = ui.scope(|ui| {
                                mixed_choice(&mixed, Setting::Overlap, |many| theme::segmented_of(
                                    ui,
                                    "satin-columns",
                                    &mut overlap,
                                    &[(false, tr("Strokes")), (true, tr("Overlapping"))], many))
                            });
                            r.response.on_hover_text(tr("This text is set to overlapping strokes, which are no longer offered: they leave more seams and piled satin than columns. Strokes puts it back."));
                            if r.inner {
                                pr.overlap = overlap.then_some(true);
                            }
                        });
                    }
                }
                // How a filled satin's strokes meet: cut, corners squared, one
                // stroke run on and the other ended against it (the default);
                // or mitred, each stroke a column (its chordal axis), where
                // that sews cleanly (Auto) or everywhere.
                if filled
                    && !pr.is_border()
                    && !pr.satin_overlap()
                    && !mixed.has(Setting::Border)
                    && !mixed.has(Setting::Overlap)
                    && fm.advanced(pr.cut.is_some() || pr.mitred.is_some() || mixed.has(Setting::Corners))
                {
                    fm.row(tr("Corners"), |ui, _| {
                        // (0 Auto, 1 Mitred, 2 Cut.)
                        let mut how: u8 = if pr.satin_cut() {
                            2
                        } else if pr.satin_mitred() {
                            1
                        } else {
                            0
                        };
                        let r = ui.scope(|ui| {
                            mixed_choice(&mixed, Setting::Corners, |many| theme::segmented_of(
                                ui,
                                "satin-corners",
                                &mut how,
                                &[
                                    (0, tr("Auto")),
                                    (1, trc("corners", "Mitred")),
                                    (2, trc("corners", "Cut")),
                                ], many))
                        });
                        r.response.on_hover_text(tr("Mitred: each stroke of a letter is its own column, and where two meet at a corner both end on the line between them. Cut: the shape is cut into columns where its strokes part, corners squared, one stroke running on and the other ending against it. Auto: mitred, unless a corner is too sharp for a mitre to sew cleanly (the point of a V) or a join can't be read clearly, when it's cut. Cut is the default."));
                        if r.inner {
                            // (Cut, the default, is nothing set.)
                            pr.cut = (how != 2).then_some(false);
                            pr.mitred = (how == 1).then_some(true);
                        }
                    });
                }
                if fm.rare(pr.style.is_some() || mixed.has(Setting::Style)) {
                    fm.row(tr("Stitch"), |ui, _| {
                        use zigzag::stitch::satin::SatinStyle;
                        let mut st = pr.satin_style();
                        if mixed_choice(&mixed, Setting::Style, |many| theme::segmented_of(
                            ui,
                            "satin-stitch",
                            &mut st,
                            &[
                                (SatinStyle::Plain, tr("Satin")),
                                (SatinStyle::SStitch, tr("S-stitch")),
                                (SatinStyle::Zigzag, tr("Zig-zag")),
                            ], many)) {
                            pr.style = (st != SatinStyle::Plain).then_some(st);
                        }
                    });
                }
                if fm.advanced(pr.colors.is_some() || mixed.has(Setting::Colors)) {
                    fm.row(tr("Threads"), |ui, _| {
                    // Multicolor satin: the threads across the column (up
                    // to four, smaller where there's less room).
                    if theme::narrow(ui) {
                        ui.spacing_mut().interact_size.x = 16.0;
                    }
                    // (Different ones: said so, to start them
                    // all again, or take them all off.)
                    let many = mixed.has(Setting::Colors);
                    let mut colors = pr.colors.clone().filter(|_| !many).unwrap_or_default();
                    let mut changed = false;
                    for c in colors.iter_mut() {
                        changed |= ui.color_edit_button_srgb(c).changed();
                    }
                    if colors.len() < 4
                        && ui
                            .add(egui::Button::new("+").small())
                            .on_hover_text(tr("Add a thread: the column is split across its width, one strip per thread"))
                            .clicked()
                    {
                        let last = colors.last().copied().unwrap_or(color_now);
                        if colors.is_empty() {
                            colors.push(color_now);
                        }
                        colors.push([255 - last[0], 255 - last[1], 255 - last[2]]);
                        changed = true;
                    }
                    if (many || !colors.is_empty())
                        && ui
                            .add(egui::Button::new("−").small())
                            .on_hover_text(tr("Remove the last thread"))
                            .clicked()
                    {
                        colors.pop();
                        if colors.len() < 2 {
                            colors.clear();
                        }
                        changed = true;
                    }
                    if colors.is_empty() {
                        caption(ui, if many { theme::MIXED } else { tr("one") });
                    }
                    mixed.set(Setting::Colors, changed);
                    if changed {
                        pr.colors = (colors.len() >= 2).then_some(colors);
                    }
                });
                }
                if fm.basic() {

                    if (!filled || pr.is_border()) && !mixed.has(Setting::Border) {
                        set_row(
                            fm,
                            &mixed,
                            Setting::Width,
                            tr("Width"),
                            &mut pr.width,
                            default_width,
                            0.6..=10.0,
                            " mm",
                            0.1,
                            "",
                        );
                    }
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Density"),
                        &mut pr.spacing,
                        f.satin_spacing,
                        0.2..=1.0,
                        " mm",
                        0.01,
                        tr("Distance between zigzags (auto-adjusted for width unless set)"),
                    );
                }
                if fm.advanced(pr.pull.is_some() || mixed.has(Setting::Pull)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Pull,
                        tr("Pull comp."),
                        &mut pr.pull,
                        f.satin_pull,
                        0.0..=0.6,
                        " mm",
                        0.05,
                        tr("Extra width per side; satins pull in narrower than drawn"),
                    );
                }
                if fm.advanced(
                    pr.satin_underlay.is_some() || !pr.underlay_on() || mixed.has(Setting::Underlay),
                ) {
                    let parts = [
                        (
                            underlay::CENTER,
                            trc("underlay", "Center"),
                            tr("A run down the middle: anchors narrow columns"),
                        ),
                        (
                            underlay::CONTOUR,
                            tr("Contour"),
                            tr("Runs just inside both edges: crisp edges on wide columns"),
                        ),
                        (
                            underlay::ZIGZAG,
                            tr("Zigzag"),
                            tr("Sparse zigzag: lifts and supports wide columns"),
                        ),
                    ];
                    let now = pr.satin_underlay_for(&f, satin_width);
                    let auto = pr.satin_underlay.is_none() && pr.underlay_on();
                    let tip = tr!(
                        "None under {width} mm on this fabric, center walk to 4 mm, contour + zigzag above",
                        width = zigzag::params::fmt_num(f.satin_underlay_from)
                    );
                    let many = mixed.has(Setting::Underlay);
                    if let Some(set) =
                        underlay_rows(fm, "satin-underlay", &parts, now, auto, &tip, many)
                    {
                        pr.satin_underlay = set;
                        pr.underlay = None;
                        mixed.set(Setting::Underlay, true);
                    }
                }
                if fm.advanced(pr.short_stitches.is_some() || mixed.has(Setting::ShortStitches)) {
                    fm.row(tr("Curves"), |ui, _| {
                        let mut short = pr.short_stitches_on();
                        let many = mixed.has(Setting::ShortStitches);
                        if theme::check_of(ui, &mut short, tr("Short stitches"), many)
                            .on_hover_text(
                                tr("Shortens every other stitch on the inside of tight curves"),
                            )
                            .changed()
                        {
                            mixed.set(Setting::ShortStitches, true);
                            pr.short_stitches = Some(short);
                        }
                    });
                }

                if fm.advanced(pr.even.is_some() || mixed.has(Setting::Even)) {
                    // (Not "Zigzag", as it's of the stitches on top, and
                    // that's an underlay.)
                    fm.row(tr("Stitches"), |ui, _| {
                    let mut even = pr.satin_even();
                    if theme::check_of(ui, &mut even, tr("Even"), mixed.has(Setting::Even))
                        .on_hover_text(tr("Each step along the column is shared between the stitch over and the stitch back, so both slant the same. Off: one stitch goes straight across and the next takes the whole step."))
                        .changed()
                    {
                        mixed.set(Setting::Even, true);
                        pr.even = (even != defaults::SATIN_EVEN).then_some(even);
                    }
                });
                }

                if fm.advanced(pr.lean.is_some() || mixed.has(Setting::Lean)) {
                    fm.row(tr("Lean"), |ui, lid| {
                    let mut v = pr.satin_lean();
                    let many = mixed.has(Setting::Lean);
                    let (r, typed) = theme::number_of(ui, &mut v, many, "°", |d| {
                        d.range(-zigzag::params::MAX_LEAN..=zigzag::params::MAX_LEAN)
                            .speed(0.5)
                            .fixed_decimals(0)
                    });
                    mixed.set(Setting::Lean, typed);
                    let r = r
                        .labelled_by(lid)
                        .on_hover_text(tr("How far the stitches lean from square across the column. A few degrees stops them sinking between a knit's rows; more shows a slant, like a leaf's veins."));
                    if r.changed() || (many && typed) {
                        pr.lean = (v != 0.0).then_some(v);
                    }
                });
                }

                if fm.advanced(pr.split.is_some() || mixed.has(Setting::Split)) {
                    fm.row(tr("Auto split"), |ui, lid| {
                        let mut on = pr.satin_split().is_some();
                        let many = mixed.has(Setting::Split);
                        if theme::check_of(ui, &mut on, "", many)
                            .labelled_by(lid)
                            .on_hover_text(
                                tr("Split stitches longer than this so wide columns don't snag"),
                            )
                            .changed()
                        {
                            mixed.set(Setting::Split, true);
                            pr.split = Some(if on { defaults::SATIN_SPLIT } else { 0.0 });
                        }
                        // (Mixed, there's a length to set for them all,
                        // whichever of them split.)
                        let split = pr.satin_split().or(many.then_some(defaults::SATIN_SPLIT));
                        if let Some(mut v) = split {
                            let mm = theme::unit(ui, " mm");
                            let (r, typed) = theme::number_of(ui, &mut v, many, mm, |d| {
                                d.range(3.0..=12.0).speed(0.1).fixed_decimals(1)
                            });
                            r.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Slider, true, tr("Split length"))
                            });
                            mixed.set(Setting::Split, typed);
                            if r.changed() || (many && typed) {
                                pr.split = Some(v);
                            }
                        }
                    });
                }
            }
            Kind::Contour => {
                if fm.basic() {
                    fm.row(tr("Style"), |ui, _| {
                        let mut spiral = pr.spiral == Some(true);
                        if mixed_choice(&mixed, Setting::Spiral, |many| theme::segmented_of(
                            ui,
                            "contour-style",
                            &mut spiral,
                            &[(false, tr("Rings")), (true, tr("Spiral"))], many)) {
                            pr.spiral = spiral.then_some(true);
                        }
                    });
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Spacing"),
                        &mut pr.spacing,
                        defaults::CONTOUR_SPACING,
                        0.25..=1.5,
                        " mm",
                        0.05,
                        tr("Distance between the outline-following rows"),
                    );
                }
                if fm.advanced(pr.len.is_some() || mixed.has(Setting::Len)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Len,
                        tr("Length"),
                        &mut pr.len,
                        f.run_len,
                        1.0..=5.0,
                        " mm",
                        0.1,
                        "",
                    );
                }
            }
            Kind::Blanket => {
                if fm.basic() {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Spacing"),
                        &mut pr.spacing,
                        defaults::BLANKET_SPACING,
                        1.0..=6.0,
                        " mm",
                        0.1,
                        tr("Distance between prongs"),
                    );
                    set_row(
                        fm,
                        &mixed,
                        Setting::Width,
                        tr("Prong"),
                        &mut pr.width,
                        defaults::BLANKET_WIDTH,
                        0.8..=6.0,
                        " mm",
                        0.1,
                        tr("Prong length"),
                    );
                }
            }
            Kind::Applique => {
                if fm.basic() {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Width,
                        tr("Cover"),
                        &mut pr.width,
                        defaults::APPLIQUE_WIDTH,
                        1.5..=6.0,
                        " mm",
                        0.1,
                        tr("Satin cover width"),
                    );
                }
                if fm.advanced(pr.spacing.is_some() || mixed.has(Setting::Spacing)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Density"),
                        &mut pr.spacing,
                        f.satin_spacing,
                        0.2..=1.0,
                        " mm",
                        0.01,
                        "",
                    );
                }
                if fm.advanced(!pr.underlay_on() || mixed.has(Setting::Underlay)) {
                    fm.row(tr("Underlay"), |ui, _| {
                        let many = mixed.has(Setting::Underlay);
                        let clicked = underlay_box(ui, pr, tr("Under the cover"), many);
                        mixed.set(Setting::Underlay, clicked);
                    });
                }
            }
            Kind::Manual => {}
            Kind::Meander => {
                if fm.basic() {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Spacing"),
                        &mut pr.spacing,
                        defaults::MEANDER_SPACING,
                        1.0..=8.0,
                        " mm",
                        0.1,
                        tr("How close the wandering line comes to itself"),
                    );
                }
                if fm.advanced(pr.len.is_some() || mixed.has(Setting::Len)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Len,
                        tr("Length"),
                        &mut pr.len,
                        f.run_len,
                        1.0..=5.0,
                        " mm",
                        0.1,
                        "",
                    );
                }
            }
            Kind::Ripple => {
                if fm.basic() {
                    fm.row(tr("Style"), |ui, _| {
                        let mut spiral = pr.spiral == Some(true);
                        if mixed_choice(&mixed, Setting::Spiral, |many| theme::segmented_of(
                            ui,
                            "ripple-style",
                            &mut spiral,
                            &[(false, tr("Rings")), (true, tr("Spiral"))], many)) {
                            pr.spiral = spiral.then_some(true);
                        }
                    });
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Spacing"),
                        &mut pr.spacing,
                        defaults::RIPPLE_SPACING,
                        0.5..=6.0,
                        " mm",
                        0.1,
                        tr("Distance between the rows"),
                    );
                }
                if fm.advanced(pr.len.is_some() || mixed.has(Setting::Len)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Len,
                        tr("Length"),
                        &mut pr.len,
                        f.run_len,
                        1.0..=5.0,
                        " mm",
                        0.1,
                        "",
                    );
                }
            }
            Kind::Cross => {
                if fm.basic() {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Cell,
                        tr("Cell"),
                        &mut pr.cell,
                        defaults::CROSS_CELL,
                        1.0..=8.0,
                        " mm",
                        0.1,
                        tr("Size of each X"),
                    );
                }
            }
            Kind::Tartan => {
                let sett_mixed = mixed.has(Setting::Sett);
                if sett_mixed && fm.basic() {
                    fm.row(tr("Stripes"), |ui, _| {
                        caption(ui, theme::MIXED)
                            .on_hover_text(tr("The selected objects have different stripes"));
                    });
                }
                if !sett_mixed && fm.basic() {
                    // The sett: a colour and width per stripe (mirrored into a
                    // symmetric pattern), one row each.
                    let mut sett = pr.tartan_sett(color_now);
                    let mut changed = false;
                    let mut remove = None;
                    let n = sett.len();
                    for (k, (c, w)) in sett.iter_mut().enumerate() {
                        fm.row(if k == 0 { tr("Stripes") } else { "" }, |ui, _| {
                            changed |= ui.color_edit_button_srgb(c).changed();
                            changed |= {
                            let field = crate::units::field_mm(ui, w, 0.5..=30.0, 0.1);
                            theme::number(ui, field)
                        }.changed();
                            if n > 1
                                && ui
                                    .add(egui::Button::new("−").small())
                                    .on_hover_text(tr("Remove this stripe"))
                                    .clicked()
                            {
                                remove = Some(k);
                            }
                        });
                    }
                    fm.row("", |ui, _| {
                        if sett.len() < 8
                            && ui
                                .add(egui::Button::new(tr("+ Stripe")).small())
                                .on_hover_text(tr("The stripes repeat mirrored: a b c b a b c…"))
                                .clicked()
                        {
                            let last = sett.last().map(|s| s.0).unwrap_or(color_now);
                            sett.push(([255 - last[0], 255 - last[1], 255 - last[2]], 2.0));
                            changed = true;
                        }
                    });
                    if let Some(k) = remove {
                        sett.remove(k);
                        changed = true;
                    }
                    if changed {
                        pr.sett = Some(sett);
                    }
                }
                if fm.rare(pr.angle.is_some() || mixed.has(Setting::Angle)) {
                    fm.row(tr("Angle"), |ui, lid| {
                        let mut v = pr.angle.unwrap_or(0.0);
                        let many = mixed.has(Setting::Angle);
                        let (r, typed) =
                            theme::number_of(ui, &mut v, many, "°", |d| d.range(-90.0..=90.0));
                        let r = r.labelled_by(lid);
                        mixed.set(Setting::Angle, typed);
                        if r.changed() || (many && typed) {
                            pr.angle = Some(v);
                        }
                    });
                }
                if fm.advanced(pr.spacing.is_some() || mixed.has(Setting::Spacing)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Spacing"),
                        &mut pr.spacing,
                        f.fill_spacing,
                        0.2..=0.8,
                        " mm",
                        0.01,
                        tr("Row spacing within each stripe"),
                    );
                }
            }
            Kind::Run => {
                if fm.basic() {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Len,
                        tr("Length"),
                        &mut pr.len,
                        f.run_len,
                        1.0..=5.0,
                        " mm",
                        0.1,
                        "",
                    );
                    fm.row(tr("Passes"), |ui, _| {
                        let mut r = pr.run_repeats();
                        if mixed_choice(&mixed, Setting::Repeats, |many| theme::segmented_of(ui, "passes", &mut r, &[(1, tr("Single")), (3, tr("Triple"))], many)) {
                            pr.repeats = Some(r);
                        }
                    });
                }
            }
            Kind::Skip => {
                if fm.basic() {
                    fm.wide(|ui| {
                        caption(ui, tr("This object won't be stitched."));
                    });
                }
            }
        };
        let left_out = theme::basic_form(ui, "stitch-form", &of, how, &mut rows);
        if how == (Advanced::Folded { open: true }) && left_out > 0 {
            theme::advanced_form(ui, "stitch-form", &mut rows);
        }
        if let Some(was) = was
            && (self.doc.shapes[i].params != was || mixed.was_set().is_some())
        {
            let now = self.doc.shapes[i].params.clone();
            for j in self.sewn_alike(i) {
                crate::app::share_changes_with(
                    &mut self.doc.shapes[j],
                    &was,
                    &now,
                    mixed.was_set(),
                    mixed.tile_axis(),
                );
            }
        }
        if to_angle_tool {
            self.tool = Tool::Angle;
        }
        // (Where one object starts and ends, and what its thread does after
        // it, are that object's: not shown for several.)
        let sewing = current != Kind::Skip && count == 1;
        let left_out = left_out
            + if sewing {
                self.sewing_rows(ui, i, how)
            } else {
                0
            };
        for issue in self.issues.iter().filter(|x| {
            // (Said already, under the stitch types.)
            x.shape == Some(i) && !x.message.starts_with(zigzag::checks::SAID_FILLED)
        }) {
            let (c, icon) = if issue.level >= Level::Warning {
                (p.warning, Icon::Warning)
            } else {
                (p.secondary, Icon::Info)
            };
            // (Open or not by what it's about, whatever its numbers come
            // to as the object's changed.)
            let about: String = zigzag::checks::brief(&issue.message)
                .chars()
                .filter(|c| !c.is_ascii_digit())
                .collect();
            let of = (self.doc.shapes[i].uid, about);
            theme::callout_brief(ui, of, c, icon, &issue.message);
        }
        // (In the controls' column, under the rows it resets, not out in
        // the labels'. Where all it says doesn't fit there, it's only
        // "Reset".)
        let indent = theme::control_indent(ui);
        let room = ui.available_width() - indent;
        let name = tr("Reset to Defaults");
        let label = if theme::small_button_w(ui, name) <= room { name } else { tr("Reset") };
        let reset = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(indent);
                let r = ui.add(egui::Button::new(label).small().truncate());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                r.on_hover_text(tr("Back to the fabric's defaults for this stitch type"))
                    .clicked()
            })
            .inner;
        // (Off, there's nothing more to set, but for the types themselves
        // in the Compact layout. One object of any other type has its
        // Sewing, which is open with the rest.)
        let more = self.prefs.compact
            || left_out > 0
            || (how == (Advanced::Folded { open: true }) && sewing);
        self.show_more(ui, "stitch", how, more);
        if reset {
            // What the panel shows goes back: how they're stitched, and for
            // one object, its Sewing.
            for j in self.sewn_alike(i) {
                crate::app::reset_settings(&mut self.doc.shapes[j]);
            }
            let shape = &mut self.doc.shapes[i];
            crate::app::reset_settings(shape);
            if count == 1 {
                let pr = &mut shape.params;
                pr.start = None;
                pr.end = None;
                pr.trim = None;
                pr.trim_before = None;
                pr.stop = None;
                pr.join = None;
                if pr.letters.is_none() {
                    pr.agent_set = None;
                }
                // (And the route it's gone on from by.)
                if let Some(j) = self.route_to_take_off(i) {
                    self.doc.shapes[j].params.via = None;
                }
            }
        }
    }

    /// Where object `i` starts and ends sewing, and what happens after it
    /// (Ink/Stitch's start, end, trim and stop commands).
    /// An advanced row: returns 1 when it's left out (Basic, nothing set).
    fn sewing_rows(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        how: Advanced,
    ) -> usize {
        use crate::view_tools::Marker;
        let advanced = matches!(how, Advanced::Shown | Advanced::Folded { open: true });
        // (What's said of the thread about it, as it is: to tell a change.)
        let said = |q: &Params| (q.trim, q.trim_before, q.stop, q.join);
        let was = self.doc.shapes[i].params.clone();
        let (routed, kept) = (self.routed_next(i).is_some(), self.route_to_take_off(i));
        // (A route's taken off with what it's changed for.)
        let mut unroute = None;
        let pr = &mut self.doc.shapes[i].params;
        let set = pr.start.is_some()
            || routed
            || pr.end.is_some()
            || pr.trim.is_some()
            || pr.join.is_some()
            || pr.trim_before.is_some()
            || pr.stop.is_some();
        if !advanced && !set {
            return 1;
        }
        theme::section_break(ui);
        let p = pal_ui(ui);
        let picking = self.view_tools.marker_pick;
        let mut trim_before = None;
        let mut pick: Option<Option<Marker>> = None;
        let mut clear: Option<Marker> = None;
        form_for(ui, "sewing-form", advanced, |fm| {
            fm.advanced(set);
            fm.row(tr("Sewing"), |ui, _| {
                if theme::narrow(ui) {
                    // (Both to fit beside the label, in longer words too.)
                    ui.spacing_mut().button_padding.x = 4.0;
                }
                for (m, label, set) in [
                    (Marker::Start, trc("marker", "Start"), pr.start.is_some()),
                    (Marker::End, tr("End"), pr.end.is_some()),
                ] {
                    let on = picking == Some(m);
                    let text = egui::RichText::new(label).color(if set && !on {
                        p.accent
                    } else {
                        p.text
                    });
                    let r = ui
                        .add(egui::Button::new(text).selected(on).small())
                        .on_hover_text(match m {
                            Marker::Start => {
                                tr("Click on the outline where this object should start sewing (drag the marker to move it)")
                            }
                            Marker::End => {
                                tr("Click on the outline where this object should finish (the thread goes on from there)")
                            }
                        });
                    if r.clicked() {
                        pick = Some(if on { None } else { Some(m) });
                    }
                    if set && r.secondary_clicked() {
                        clear = Some(m);
                    }
                }
                let clear_tip = tr("Let the planner choose where to start and end");
                if (pr.start.is_some() || pr.end.is_some())
                    && if theme::snug(ui) {
                        icon_button(ui, Icon::Close, clear_tip, false, 16.0).clicked()
                    } else {
                        ui.add(egui::Button::new(tr("Clear")).small())
                            .on_hover_text(clear_tip)
                            .clicked()
                    }
                {
                    pr.start = None;
                    pr.end = None;
                    pick = Some(None);
                }
            });
            // The thread cut before the object or after it, and the
            // machine stopped after it.
            fm.row(tr("Trim"), |ui, lid| {
                let now = listed(
                    [
                        (pr.trim_before == Some(true), tr("Before")),
                        (pr.trim == Some(true), tr("After")),
                        (pr.stop == Some(true), tr("Stop")),
                    ]
                    .into_iter()
                    .filter_map(|(on, name)| on.then_some(name)),
                );
                let names = [tr("Before"), tr("After"), tr("Stop")];
                theme::folded(ui, "trim-menu", lid, &now, &names, |ui| {
                let mut before = pr.trim_before == Some(true);
                if ui.checkbox(&mut before, tr("Before"))
                    .on_hover_text(tr("Cut before this object if a thread is running; turn off to let the planner decide"))
                    .changed()
                {
                    trim_before = Some(before);
                    pr.agent_set = None;
                    unroute = Some(i);
                }
                let mut trim = pr.trim == Some(true);
                if ui
                    .checkbox(&mut trim, tr("After"))
                    .on_hover_text(tr("Cut the thread after this object, even if the next one is close"))
                    .changed()
                {
                    pr.trim = trim.then_some(true);
                    pr.agent_set = None;
                    unroute = kept;
                    if trim {
                        pr.join = None;
                    }
                }
                let mut stop = pr.stop == Some(true);
                if ui
                    .checkbox(&mut stop, tr("Stop"))
                    .on_hover_text(tr("Pause the machine after this object (to lay foam, or trim appliqué fabric)"))
                    .changed()
                {
                    pr.stop = stop.then_some(true);
                    pr.agent_set = None;
                }
                });
            });
            // Or not cut after it: on to the next object by a jump or a
            // run, however far (Wilcom's connectors).
            fm.row(tr("Connect"), |ui, lid| {
                let was = if routed { Some(Join::Run) } else { pr.join };
                let mut now = was;
                egui::ComboBox::from_id_salt("join-next")
                    .selected_text(theme::value_text(ui, match was {
                        None => tr("As Planned"),
                        Some(Join::Jump) => tr("Jump"),
                        Some(Join::Run) => tr("Run"),
                    }))
                    .width(ui.available_width().min(ui.spacing().combo_width))
                    .truncate()
                    .show_value(ui, |ui| {
                        ui.selectable_value(&mut now, None, tr("As Planned")).on_hover_text(tr(
                            "ZigZag decides: sewn across a short gap or one that's hidden, cut otherwise",
                        ));
                        ui.selectable_value(&mut now, Some(Join::Jump), tr("Jump")).on_hover_text(tr(
                            "Never cut after this object: the needle is carried to the next one, leaving a loose thread (tied at both ends) to snip by hand",
                        ));
                        ui.selectable_value(&mut now, Some(Join::Run), tr("Run")).on_hover_text(tr(
                            "Never cut after this object: the thread is sewn straight to the next one. It shows unless something sewn later covers it",
                        ));
                    })
                    .response
                    .labelled_by(lid);
                if now != was {
                    pr.join = now;
                    pr.agent_set = None;
                    if now != Some(Join::Run) {
                        unroute = kept;
                    }
                    if pr.join.is_some() {
                        pr.trim = None;
                    }
                }
            });
        });
        if let Some(m) = clear {
            match m {
                Marker::Start => pr.start = None,
                Marker::End => pr.end = None,
            }
        }
        if let Some(on) = trim_before {
            let shape = &mut self.doc.shapes[i];
            shape.params.trim_before = shape.trim_before_setting(on);
        }
        // A cut, a stop or a join changed here: made as a row's bar makes
        // it, the object's block kept in the order listed (see
        // `Self::block_pin`), in one undo step.
        let unroute = unroute.filter(|&j| self.doc.shapes[j].params.via.is_some());
        if said(&self.doc.shapes[i].params) != said(&was) || unroute.is_some() {
            let new = std::mem::replace(&mut self.doc.shapes[i].params, was);
            let pin = self.block_pin(&self.sequence_order(), &[i]);
            let done = self.structural(|d| {
                d.shapes[i].params = new;
                if let Some(j) = unroute {
                    d.shapes[j].params.via = None;
                }
                pin.apply(d);
                Ok(())
            });
            if done.is_ok() {
                self.dock_ui.sequence_listed = pin.uids;
            }
        }
        if let Some(m) = pick {
            self.view_tools.marker_pick = m;
            if let Some(m) = m {
                self.status = match m {
                    Marker::Start => {
                        tr("Click on the object's outline where it should start sewing. Esc cancels.")
                    }
                    Marker::End => {
                        tr("Click on the object's outline where it should finish. Esc cancels.")
                    }
                }
                .into();
            }
        }
        0
    }

    fn document_body(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = theme::space::S;
        let fabric = self.doc.settings.fabric();
        let how = self.advanced_rows("document");
        let usual = zigzag::document::Settings::default();
        let of = self.active_tab();
        let mut rows = |fm: &mut Form| {
            if fm.basic() {
                self.machine_rows(fm);
                // (`FABRICS`' names and notes are the library's: translated here.)
                fm.row(tr("Fabric"), |ui, lid| {
                    egui::ComboBox::from_id_salt("fabric")
                        .selected_text(theme::value_text(ui, if theme::snug(ui) {
                            before_note(tr(fabric.name))
                        } else {
                            tr(fabric.name)
                        }))
                        .width(ui.available_width().min(170.0))
                        .truncate()
                        .show_value(ui, |ui| {
                            for f in FABRICS {
                                ui.selectable_value(
                                    &mut self.doc.settings.fabric,
                                    f.id.to_string(),
                                    tr(f.name),
                                )
                                .on_hover_text(tr(f.about));
                            }
                        })
                        .response
                        .labelled_by(lid)
                        .on_hover_text(tr(fabric.about));
                });
                // The hoops to choose from: the machine's, then the standard
                // ones. Any other size is a custom hoop.
                let hoops = self.hoop_menu();
                let here = self.doc.settings.hoop;
                let listed = hoops
                    .iter()
                    .position(|x| zigzag::machine::profile::same_hoop(x.0, here));
                let custom = self.hoop_custom || listed.is_none();
                fm.row(tr("Hoop"), |ui, lid| {
                    egui::ComboBox::from_id_salt("hoop")
                        .selected_text(theme::value_text(ui, match listed {
                            Some(k) if !self.hoop_custom && theme::snug(ui) => before_note(&hoops[k].1),
                            Some(k) if !self.hoop_custom => hoops[k].1.as_str(),
                            _ => trc("hoop", "Custom"),
                        }))
                        .width(ui.available_width().min(170.0))
                        .truncate()
                        .height(400.0)
                        .show_value(ui, |ui| {
                            for (k, (size, name, rule)) in hoops.iter().enumerate() {
                                if *rule {
                                    ui.separator();
                                }
                                let on = !custom && listed == Some(k);
                                if ui.selectable_label(on, name).clicked() {
                                    self.doc.settings.hoop = *size;
                                    self.hoop_custom = false;
                                }
                            }
                            ui.separator();
                            if ui
                                .selectable_label(custom, trc("hoop", "Custom"))
                                .on_hover_text(tr(
                                    "Any other frame: type its sewing field's width and height",
                                ))
                                .clicked()
                            {
                                self.hoop_custom = true;
                            }
                        })
                        .response
                        .labelled_by(lid);
                });
                if custom {
                    // The sewing field of any other frame, width by height.
                    fm.row(tr("Size"), |ui, lid| {
                        let (w, h) = &mut self.doc.settings.hoop;
                        let side = zigzag::document::HOOP_SIDE_MM;
                        {
                            let field = crate::units::field_mm(ui, w, side.clone(), 1.0);
                            theme::number(ui, field)
                        }
                            .labelled_by(lid)
                            .on_hover_text(tr("Width of the hoop's sewing field"));
                        ui.label("×");
                        {
                            let field = crate::units::field_mm(ui, h, side, 1.0);
                            theme::number(ui, field)
                        }
                            .on_hover_text(tr("Height of the hoop's sewing field"))
                            .widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tr("Hoop height"))
                            });
                    });
                }
            }
            fm.group(tr("Sewing"), |fm| {
                if fm.advanced(self.doc.settings.remove_overlaps != usual.remove_overlaps) {
                    fm.item(tr("Layers"), |ui| {
                        ui.checkbox(&mut self.doc.settings.remove_overlaps, tr("Remove overlaps"))
                            .on_hover_text(tr(
                                "Don't fill areas that objects on top will cover (keeps 0.5 mm of overlap)",
                            ));
                    });
                }
                if fm.rare(self.doc.settings.hat_order) {
                    fm.item(tr("Order"), |ui| {
                        ui.checkbox(&mut self.doc.settings.hat_order, tr("Cap order"))
                            .on_hover_text(tr("Sew from the center out and the bottom up, grouping colors, so puckering is pushed away"));
                    });
                }
                if fm.advanced(self.doc.settings.over_sewn != usual.over_sewn) {
                    fm.item(tr("Travel"), |ui| {
                        ui.checkbox(&mut self.doc.settings.over_sewn, tr("Sew over fill"))
                            .on_hover_text(tr(
                                "Where the thread can't get from one part of an object to the next out of sight (under stitches still to come, or under what's sewn on top): off, it's cut; on, it's sewn over the fill already there. On saves cuts, and the running stitch shows on top of the fill.",
                            ));
                    });
                }
            });
            if fm.basic() {
                // (Connect and Blend, which trade cuts for thread that shows,
                // are in Object › Simplify Design…, with what they save.)
                fm.row(tr("Preview on"), |ui, lid| {
                    ui.color_edit_button_srgb(&mut self.doc.settings.cloth)
                        .labelled_by(lid)
                        .on_hover_text(tr("Your hat's color, for the preview (saved with the design; doesn't change the stitches)"));
                    if crate::cloth_view::picker(ui, &mut self.doc.settings, &mut self.prefs.fabric_list) {
                        self.prefs.save();
                    }
                });
            }
            if fm.advanced(self.doc.settings.narrow_satin_mm != usual.narrow_satin_mm) {
                self.narrow_satin_row(fm);
            }
        };
        let left_out = theme::basic_form(ui, "doc-form", of, how, &mut rows);
        if how == (Advanced::Folded { open: true }) && left_out > 0 {
            theme::advanced_form(ui, "doc-form", &mut rows);
        }
        self.show_more(ui, "document", how, left_out > 0);
    }

    /// What becomes of `panel`'s advanced rows: below the others, where
    /// the panel's More opens them (each panel's as it was left), or
    /// with Settings › General's Show advanced settings, among them. (In
    /// the Compact layout, always the first: it's for less on screen.)
    pub(crate) fn advanced_rows(&self, panel: &str) -> Advanced {
        if self.prefs.advanced && !self.prefs.compact {
            return Advanced::Shown;
        }
        let open = self.prefs.fold_open(&format!("more-{panel}"), false);
        Advanced::Folded { open }
    }

    /// Which of the Stitch panel's heights it has: 0 with its advanced
    /// rows put away, 1 with them showing.
    fn stitch_rows_shown(&self) -> usize {
        usize::from(self.advanced_rows("stitch") != Advanced::Folded { open: false })
    }

    /// At the bottom of `panel`, when it has `more` rows than it shows (or
    /// would, shut): the button that opens them or puts them away. Where
    /// the panel scrolls, it's under that instead (see `panel_with`).
    pub(crate) fn show_more(
        &mut self,
        ui: &mut egui::Ui,
        panel: &'static str,
        how: Advanced,
        more: bool,
    ) {
        let Advanced::Folded { open } = how else { return };
        if !more {
            return;
        }
        if self.dock_ui.body_max.is_some() {
            self.dock_ui.foot_more = Some((panel, open));
            return;
        }
        // (As far under the last row, however close together they are.)
        ui.add_space((theme::space::M - ui.spacing().item_spacing.y).max(0.0));
        let clicked = ui.scope(|ui| theme::more_button(ui, open)).inner;
        if clicked {
            self.prefs.set_fold(&format!("more-{panel}"), !open);
        }
    }

    // ------------------------------------------------------------ transform

    fn transform_body(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = theme::space::S;
        if !self.has_selection() {
            caption(ui, tr("Nothing selected."));
            return;
        }
        let how = self.advanced_rows("transform");
        let more = self.layout_panel(ui, how);
        self.show_more(ui, "transform", how, more);
    }
}

/// Under the Connect bar (Simplify Design's): the cuts there are, and how
/// many it saved.
pub(crate) fn connect_note(connect_mm: f64, cuts: usize, bridged: usize) -> String {
    if bridged > 0 {
        // (In words: the app's font has no arrow.)
        trn!("{n} cut down to {cuts}", "{n} cuts down to {cuts}", n = cuts + bridged, cuts = cuts)
    } else if connect_mm > 0.0 && cuts > 0 {
        trn!("{n} cut: none this short", "{n} cuts: none this short", n = cuts)
    } else if cuts > 0 {
        trn!(
            "{n} cut: drag to sew across the short ones",
            "{n} cuts: drag to sew across the short ones",
            n = cuts
        )
    } else {
        tr("No cuts").to_string()
    }
}

/// Where layers dragged in the Layers list would go.
#[derive(Clone, Debug)]
struct LayerDrop {
    /// Sewn before the object numbered so (past the last: at the end).
    before: usize,
    /// The line that shows it: its height and its left end.
    y: f32,
    x: f32,
    /// The group they'd be in there (none: at the top, in no group).
    group: Option<String>,
    /// Dropped on a group's row, to go into it: the row, lit instead of
    /// a line.
    onto: Option<Rect>,
}

/// A Layers row's picture of its object, square.
const THUMB: f32 = 18.0;
/// How far a group's layers are set in from it: their pictures clear of
/// its own, their arrows under it (as Illustrator lists them).
const NEST: f32 = THUMB + 10.0;
/// What a Sequence row's menus set on its object.
#[derive(Clone, Copy)]
enum RowCommand {
    /// Cut before it (or leave that to the planner).
    Before(bool),
    /// Cut after it (or leave that to the planner).
    Trim(bool),
    /// Not cut after it: on to the next by a jump or a run (or as planned).
    Join(Option<Join>),
    /// The machine stops after it (or not).
    Stop(bool),
}

/// One choice of a letter's bar: its mark, lit while it's the one set,
/// named when pointed at. True when clicked.
fn mark_button(ui: &mut egui::Ui, p: &theme::Pal, mark: Mark, label: &str, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    if on {
        ui.painter().rect_filled(r, 6.0, p.pressed);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 6.0, p.hover);
    }
    let ink = if on {
        p.accent
    } else if resp.hovered() {
        p.text
    } else {
        p.secondary
    };
    paint_mark(ui.painter(), r, mark, ink);
    resp.on_hover_text(label).clicked()
}

/// A mark in a Sequence row's two command places.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mark {
    /// A cut: scissors.
    Trim,
    /// The machine stops: a square.
    Stop,
    /// On to the next object uncut, the needle carried: an arc.
    Jump,
    /// On to the next object uncut, sewn there: a line of stitches.
    Run,
    /// The last object sewn: the thread's end.
    End,
    /// Nothing set before it: the object's start.
    Before,
    /// Nothing set after it: the object's end.
    After,
}

/// Paint `mark` in the middle of `r`.
pub(crate) fn paint_mark(painter: &egui::Painter, r: Rect, mark: Mark, c: Color32) {
    let b = Rect::from_center_size(r.center(), Vec2::splat(12.0));
    let at = |x: f32, y: f32| Pos2::new(b.left() + x * b.width(), b.top() + y * b.height());
    let s = Stroke::new(1.2, c);
    match mark {
        Mark::Trim => {
            painter.line_segment([at(0.3, 0.62), at(0.82, 0.08)], s);
            painter.line_segment([at(0.7, 0.62), at(0.18, 0.08)], s);
            painter.circle_stroke(at(0.22, 0.8), 2.0, s);
            painter.circle_stroke(at(0.78, 0.8), 2.0, s);
        }
        Mark::Stop => {
            painter.rect_filled(Rect::from_center_size(b.center(), Vec2::splat(7.0)), 1.5, c);
        }
        Mark::Jump => {
            // From one point over to another.
            let arc: Vec<Pos2> = (0..=10)
                .map(|k| {
                    let u = k as f32 / 10.0;
                    at(0.12 + 0.76 * u, 0.72 - 1.9 * u * (1.0 - u))
                })
                .collect();
            painter.add(egui::Shape::line(arc, s));
            painter.circle_filled(at(0.12, 0.72), 1.4, c);
            painter.circle_filled(at(0.88, 0.72), 1.4, c);
        }
        Mark::Run => {
            // Stitches from one point to another.
            for x in [0.1, 0.42, 0.74] {
                painter.line_segment([at(x, 0.5), at(x + 0.18, 0.5)], s);
            }
            painter.circle_filled(at(0.05, 0.5), 1.4, c);
            painter.circle_filled(at(0.95, 0.5), 1.4, c);
        }
        Mark::End => {
            painter.line_segment([at(0.15, 0.5), at(0.7, 0.5)], s);
            painter.line_segment([at(0.82, 0.2), at(0.82, 0.8)], Stroke::new(2.0, c));
        }
        Mark::Before | Mark::After => {
            // The object's start, or its end (as the keys that go to a
            // line's are marked): a bar at that side and an arrow to it.
            let (bar, from, to, wing) = if mark == Mark::Before {
                (0.1, 0.92, 0.32, 0.22)
            } else {
                (0.9, 0.08, 0.68, -0.22)
            };
            painter.line_segment([at(bar, 0.2), at(bar, 0.8)], s);
            painter.line_segment([at(from, 0.5), at(to, 0.5)], s);
            painter.line_segment([at(to + wing, 0.28), at(to, 0.5)], s);
            painter.line_segment([at(to + wing, 0.72), at(to, 0.5)], s);
        }
    }
}

/// The Layers list's eye and lock columns, at the left of every row (as
/// in Illustrator's Layers, and VectorCraft's): how wide each is, and
/// the two together.
const FLAG_COL: f32 = 18.0;
const GUTTER: f32 = 2.0 * FLAG_COL + 2.0;

/// Where things are along a Layers or Sequence row: the first part's
/// width, and the rest measured from where the row's own start (its
/// indent).
#[derive(Clone, Copy)]
struct RowCols {
    /// In the Compact layout, or a narrow panel in either: no eye and lock
    /// (they're in the row's menu), no stitch type's icon and no stitch
    /// count.
    compact: bool,
    /// The eye's and the lock's columns.
    gutter: f32,
    /// How far what's in a group is set in from it.
    nest: f32,
    /// The middles of the arrow, the picture and the stitch type's icon.
    arrow: f32,
    picture: f32,
    kind: Option<f32>,
    /// Where the name starts: a group's, an object's and a letter's.
    group_name: f32,
    name: f32,
    letter: f32,
}

impl RowCols {
    fn of(compact: bool) -> RowCols {
        if compact {
            RowCols {
                compact,
                gutter: 0.0,
                nest: 12.0,
                arrow: 8.0,
                picture: 25.0,
                kind: None,
                group_name: 39.0,
                name: 39.0,
                letter: 18.0,
            }
        } else {
            RowCols {
                compact,
                gutter: GUTTER,
                nest: NEST,
                arrow: 10.0,
                picture: 29.0,
                kind: Some(50.0),
                group_name: 44.0,
                name: 62.0,
                letter: 30.0,
            }
        }
    }

    /// The part of a row to the right of its eye and lock.
    fn body(&self, row: Rect) -> Rect {
        Rect::from_min_max(Pos2::new(row.left() + self.gutter, row.top()), row.max)
    }

    /// Whether the pointer at `at` is on a row's eye or lock.
    fn flag(&self, row: Rect, at: Option<Pos2>) -> Option<Flag> {
        if self.compact { None } else { gutter_flag(row, at) }
    }

    /// What a click at `at` takes off in a Compact row: the mark over its
    /// `picture` (see [`paint_flags`]), if it's on that.
    fn badge(&self, picture: Rect, at: Option<Pos2>, hidden: bool, locked: bool) -> Option<Flag> {
        if !self.compact || !at.is_some_and(|q| picture.contains(q)) {
            None
        } else if hidden {
            Some(Flag::Hide)
        } else {
            locked.then_some(Flag::Lock)
        }
    }
}

/// The arrow of the group whose row (a top one, not in a narrow panel)
/// is at `row`.
#[cfg(test)]
pub(crate) fn group_arrow(ctx: &egui::Context, row: Rect) -> Pos2 {
    let cols = RowCols::of(theme::compact(ctx));
    Pos2::new(row.left() + cols.gutter + cols.arrow, row.center().y)
}

/// A row at one end of the connection lit on the canvas: a yellow bar
/// down its left edge.
fn paint_route_end(painter: &egui::Painter, body: Rect, yellow: Color32) {
    let bar = Rect::from_min_size(body.min, Vec2::new(3.0, body.height()));
    painter.rect_filled(bar.shrink2(Vec2::new(0.0, 3.0)), 1.5, yellow);
}

/// The room a Compact row's ⋮ takes.
const ROW_MENU_W: f32 = 18.0;

/// A Compact row's ⋮, at its right end while a mouse is over the row (or
/// its menu is open). Not for a finger: holding one on the row opens the
/// same menu, as a right-click does.
fn row_menu_button(ui: &egui::Ui, row: Rect, id: egui::Id, ink: Color32) -> Option<egui::Response> {
    let open = egui::Popup::is_id_open(ui.ctx(), id.with("popup"));
    let over = ui.rect_contains_pointer(row) && !ui.input(|i| i.any_touches() || i.pointer.is_decidedly_dragging());
    if !open && !over {
        return None;
    }
    let r = Rect::from_center_size(
        Pos2::new(row.right() - 4.0 - ROW_MENU_W / 2.0, row.center().y),
        Vec2::new(ROW_MENU_W, 22.0),
    );
    let resp = ui.interact(r, id, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Layer Options")));
    if resp.hovered() || open {
        ui.painter().rect_filled(r, 5.0, ink.gamma_multiply(0.16));
    }
    for k in [-1.0, 0.0, 1.0] {
        ui.painter().circle_filled(r.center() + Vec2::new(0.0, 4.5 * k), 1.4, ink);
    }
    Some(resp)
}

/// The layers a row's menu is for: the row's, or the whole selection when
/// they're in it.
fn menu_of(row: &[usize], selected: &std::collections::HashSet<usize>) -> Vec<usize> {
    if !row.is_empty() && row.iter().all(|i| selected.contains(i)) {
        selected.iter().copied().collect()
    } else {
        row.to_vec()
    }
}

/// A menu that scrolls where it's taller than the window (a tablet's).
fn scrolled(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let most = ui.ctx().content_rect().height() - 4.0 * theme::space::M;
    // (As tall as it needs, up to that: left to itself it opens a few rows
    // high the first time, before it knows what's in it, with a scroll bar.)
    egui::ScrollArea::vertical()
        .max_height(most)
        .min_scrolled_height(most)
        .show(ui, add);
}

/// The room kept clear of the name at a Compact row's right end, with a
/// gap before it: for its word ("off", `text` wide) or its ⋮, whichever's
/// there. Neither: the name has it all.
fn compact_end(text: f32, menu: bool) -> f32 {
    let w = text.max(if menu { ROW_MENU_W - 4.0 } else { 0.0 });
    if w > 0.0 { w + 6.0 } else { 0.0 }
}

/// Over a Compact row's picture (or its thread), dimmed under it to show
/// on any color: a crossed-out eye where it's hidden, or else a padlock
/// where it's locked. (There's room for one: both, it's the eye, which
/// says why it isn't on the canvas. Its menu has both.) A click on it takes it
/// off (see [`RowCols::badge`]), so it's darker under the pointer (at
/// `hover`), and the eye's open, as it would be.
fn paint_flags(
    painter: &egui::Painter,
    picture: Rect,
    hidden: bool,
    locked: bool,
    hover: Option<Pos2>,
) {
    let hot = hover.is_some_and(|q| picture.contains(q));
    let (icon, size) = match (hidden, locked) {
        (true, _) if hot => (Icon::Eye, 14.0),
        (true, _) => (Icon::EyeOff, 14.0),
        (_, true) => (Icon::Lock, 12.0),
        _ => return,
    };
    if hot {
        painter.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    painter.rect_filled(picture, 3.0, Color32::from_black_alpha(if hot { 210 } else { 150 }));
    let at = Rect::from_center_size(picture.center(), Vec2::splat(size));
    icons::paint(painter, at, icon, Color32::WHITE);
}

/// Why an object can't be joined to the next.
fn nothing_after() -> &'static str {
    tr("The last object in this thread: the thread ends here anyway")
}

/// What an object's choices of what the thread does after it are made
/// from.
#[derive(Clone, Copy)]
struct AfterBar {
    i: usize,
    /// The object sewn next, when the cut is its Trim Before.
    next_cut: Option<usize>,
    /// The thread goes on by a route that's been drawn for it.
    routed: bool,
    /// It's the last of its thread: nothing to go on to.
    block_end: bool,
    /// It's the last sewn in its thread (not only before its own stop).
    thread_end: bool,
    /// An agent set what's set.
    by_agent: bool,
}

/// Which column of a row the pointer at `at` is in, if either.
fn gutter_flag(row: Rect, at: Option<Pos2>) -> Option<Flag> {
    let x = at?.x - row.left();
    if !(0.0..2.0 * FLAG_COL).contains(&x) {
        None
    } else if x < FLAG_COL {
        Some(Flag::Hide)
    } else {
        Some(Flag::Lock)
    }
}

/// A row's eye (there while it's shown) and lock (there while it's
/// locked; faint under the pointer otherwise, to say it can be).
fn eye_and_lock(
    painter: &egui::Painter,
    row: Rect,
    pointer: Option<Pos2>,
    hidden: bool,
    locked: bool,
    p: &theme::Pal,
) {
    let cell = |k: f32, size: f32| {
        Rect::from_center_size(
            Pos2::new(row.left() + (k + 0.5) * FLAG_COL, row.center().y),
            Vec2::splat(size),
        )
    };
    // (The eye is a wide shape and the padlock a narrow one: drawn in
    // boxes of these sizes they come out about the same height and
    // weight, and neither looks the bigger.)
    const EYE: f32 = 11.0;
    const LOCK: f32 = 13.0;
    let over = gutter_flag(row, pointer);
    if !hidden {
        icons::paint(painter, cell(0.0, EYE), Icon::Eye, p.secondary);
    } else if over == Some(Flag::Hide) {
        icons::paint(painter, cell(0.0, EYE), Icon::Eye, p.tertiary);
    }
    if locked {
        icons::paint(painter, cell(1.0, LOCK), Icon::Lock, p.text);
    } else if over == Some(Flag::Lock) {
        icons::paint(painter, cell(1.0, LOCK), Icon::Lock, p.tertiary);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn dirs_with(os: Os, vars: &[(&str, &str)]) -> Option<(PathBuf, Vec<PathBuf>)> {
        let vars: Vec<(String, String)> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        config_dirs(os, |k| {
            vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.into())
        })
    }

    use std::path::PathBuf;

    /// Started from Explorer, Windows sets no HOME: the settings (and the
    /// open tabs with them) are still kept, in AppData.
    #[test]
    fn windows_keeps_settings_in_appdata_without_home() {
        let appdata = r"C:\Users\ana\AppData\Roaming";
        let (dir, old) = dirs_with(
            Os::Windows,
            &[("APPDATA", appdata), ("USERPROFILE", r"C:\Users\ana")],
        )
        .expect("a folder, HOME or not");
        assert_eq!(dir, PathBuf::from(appdata).join("ZigZag"));
        // Where a launch from Git Bash kept them is moved over.
        assert_eq!(
            old[0],
            PathBuf::from(r"C:\Users\ana")
                .join(".config")
                .join("zigzag")
        );
        // A shell's HOME doesn't move it: the same folder either way.
        let (with_home, _) = dirs_with(
            Os::Windows,
            &[("APPDATA", appdata), ("HOME", r"D:\home\ana")],
        )
        .unwrap();
        assert_eq!(with_home, dir);
        // Without APPDATA, the user's profile says where AppData is.
        let (from_profile, _) =
            dirs_with(Os::Windows, &[("USERPROFILE", r"C:\Users\ana")]).unwrap();
        // (Joined the same way, so the separator is this platform's.)
        assert_eq!(
            from_profile,
            PathBuf::from(r"C:\Users\ana")
                .join("AppData")
                .join("Roaming")
                .join("ZigZag")
        );
        // XDG_CONFIG_HOME, where set, wins (as for a test run's own folder).
        let (xdg, _) = dirs_with(
            Os::Windows,
            &[("APPDATA", appdata), ("XDG_CONFIG_HOME", r"D:\run\config")],
        )
        .unwrap();
        assert_eq!(xdg, PathBuf::from(r"D:\run\config").join("zigzag"));
    }

    #[test]
    fn mac_and_linux_keep_their_folders() {
        let (mac, _) = dirs_with(Os::Mac, &[("HOME", "/Users/ana")]).unwrap();
        assert_eq!(
            mac,
            PathBuf::from("/Users/ana/Library/Application Support/ZigZag")
        );
        let (linux, old) = dirs_with(Os::Other, &[("HOME", "/home/ana")]).unwrap();
        assert_eq!(linux, PathBuf::from("/home/ana/.config/zigzag"));
        assert_eq!(old, [PathBuf::from("/home/ana/.config/threadline")]);
        let (xdg, _) = dirs_with(
            Os::Other,
            &[("HOME", "/home/ana"), ("XDG_CONFIG_HOME", "/tmp/cfg")],
        )
        .unwrap();
        assert_eq!(xdg, PathBuf::from("/tmp/cfg/zigzag"));
        assert!(dirs_with(Os::Other, &[]).is_none());
    }

    #[test]
    fn overlapping_strokes_are_offered_only_to_be_put_back() {
        let svg = |id: &str| {
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
              <path id="{id}" fill="#123456" d="M10 10 L13 10 L13 19 L27 19 L27 10 L30 10 L30 30 L27 30 L27 21 L13 21 L13 30 L10 30 Z"/>
            </svg>"##
            )
        };
        let open = |id: &str| {
            let doc = zigzag::document::Document::from_svg(&svg(id), "t", None).unwrap();
            let mut h = Harness::builder()
                .with_size(Vec2::new(1400.0, 1000.0))
                .build_ui_state(
                    |ui, s: &mut Studio| s.frame(ui),
                    Studio::with_file(None, None),
                );
            h.state_mut().set_document(doc);
            h.run_steps(3);
            h.state_mut().set_selection(&[0]);
            h.run_steps(3);
            h
        };
        let h = open("H_satin");
        assert!(h.query_by_label("Overlapping").is_none(), "not offered");
        // A file's text that has them: Strokes puts it back, and the row
        // goes.
        let mut h = open("H_satin_overlap");
        assert_eq!(h.state().doc.shapes[0].params.overlap, Some(true));
        h.get_by_label("Strokes").click();
        h.run_steps(3);
        assert_eq!(h.state().doc.shapes[0].params.overlap, None);
        assert!(h.query_by_label("Overlapping").is_none());
    }

    #[test]
    fn a_motif_shows_in_the_stitch_panel_and_comes_off_again() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
              <rect id="tile_fill_motif=0:2+2:0+4:2+2:4+0:2" x="10" y="10" width="30" height="30" fill="#2a6ab0"/>
            </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.state_mut().set_document(doc);
        h.run_steps(3);
        h.state_mut().set_selection(&[0]);
        h.run_steps(3);
        for row in ["Pattern", "Tile", "Layout"] {
            assert!(h.query_by_label(row).is_some(), "{row}");
        }
        h.get_by_label("Remove").click();
        h.run_steps(3);
        assert!(h.state().doc.shapes[0].params.motif.is_none());
        assert!(h.query_by_label("Layout").is_none());
        // A plain fill has no Pattern row, with every setting shown too:
        // there'd be nothing in it.
        h.state_mut().prefs.advanced = true;
        h.run_steps(3);
        assert!(h.query_by_label("Pattern").is_none());
        assert!(h.query_by_label_contains("Use as Motif.").is_none());
    }

    #[test]
    fn a_filled_satins_corners_are_auto_mitred_or_cut() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
              <path id="H_satin" fill="#123456" d="M10 10 L13 10 L13 19 L27 19 L27 10 L30 10 L30 30 L27 30 L27 21 L13 21 L13 30 L10 30 Z"/>
            </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.state_mut().prefs.advanced = true;
        h.state_mut().set_document(doc);
        h.run_steps(3);
        h.state_mut().set_selection(&[0]);
        h.run_steps(3);
        // Cut unless it's asked to be mitred where that's clean (Auto) or
        // everywhere; and back.
        let p = |h: &Harness<Studio>| {
            let p = &h.state().doc.shapes[0].params;
            (p.cut, p.mitred)
        };
        assert_eq!(p(&h), (None, None));
        h.get_by_label("Auto").click();
        h.run_steps(3);
        assert_eq!(p(&h), (Some(false), None));
        h.get_by_label("Mitred").click();
        h.run_steps(3);
        assert_eq!(p(&h), (Some(false), Some(true)));
        h.get_by_label("Cut").click();
        h.run_steps(3);
        assert_eq!(p(&h), (None, None));
    }

    #[test]
    fn layers_are_dragged_to_another_place_in_the_sewing_order() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="two" x="25" y="5" width="15" height="15" fill="#00a000"/>
            <rect id="three" x="45" y="5" width="15" height="15" fill="#0000c0"/>
            <rect id="four" x="65" y="5" width="15" height="15" fill="#c0a000"/>
        </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        // (Layers in front, as this is about its list.)
        h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
        h.state_mut().set_document(doc);
        h.run_steps(4);
        let order = |h: &Harness<'_, Studio>| h.state().names.clone();
        let row = |h: &Harness<'_, Studio>, name: &str| {
            h.query_all_by_label(name)
                .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ListItem)
                .unwrap()
                .rect()
        };
        use egui_kittest::kittest::NodeT;
        let drag = |h: &mut Harness<'_, Studio>, from: Pos2, to: Pos2| {
            h.hover_at(from);
            h.run_steps(1);
            h.drag_at(from);
            h.run_steps(1);
            for k in 1..=4 {
                h.hover_at(from + (to - from) * (k as f32 / 4.0));
                h.run_steps(1);
            }
            h.drop_at(to);
            h.run_steps(3);
        };
        assert_eq!(order(&h), ["one", "two", "three", "four"]);
        // What's on top is listed first, the background last.
        assert!(row(&h, "four").top() < row(&h, "three").top());
        assert!(row(&h, "two").top() < row(&h, "one").top());

        // "four" onto the top half of "two": it goes just above it, sewn
        // right after it.
        let (from, onto) = (row(&h, "four"), row(&h, "two"));
        h.hover_at(from.center());
        h.run_steps(1);
        h.drag_at(from.center());
        h.run_steps(1);
        h.hover_at(onto.center() - Vec2::new(0.0, 6.0));
        h.run_steps(2);
        // Under way: nothing moved yet, a copy of the row at the pointer.
        assert!(h.state().dock_ui.layer_drag.is_some());
        assert_eq!(order(&h), ["one", "two", "three", "four"]);
        h.drop_at(onto.center() - Vec2::new(0.0, 6.0));
        h.run_steps(3);
        assert!(h.state().dock_ui.layer_drag.is_none());
        assert_eq!(order(&h), ["one", "two", "four", "three"]);
        assert_eq!(h.state().undo.len(), 1, "one undo step");
        // The order is the file's: it comes back from it.
        let saved = h.state().doc.to_svg().unwrap();
        let again = zigzag::document::Document::from_svg(&saved, "t", None).unwrap();
        assert_eq!(
            zigzag::svg::display_names(&again.shapes),
            ["one", "two", "four", "three"]
        );

        // Onto the bottom half of a row: under it, sewn before it. Below
        // them all: sewn first.
        let (from, onto) = (row(&h, "three"), row(&h, "two"));
        drag(&mut h, from.center(), onto.center() + Vec2::new(0.0, 6.0));
        assert_eq!(order(&h), ["one", "three", "two", "four"]);
        let (from, last) = (row(&h, "four"), row(&h, "one"));
        drag(&mut h, from.center(), last.center() + Vec2::new(0.0, 40.0));
        assert_eq!(order(&h), ["four", "one", "three", "two"]);
        assert_eq!(h.state().undo.len(), 3);

        // Dropped where it is already, or outside the list: nothing, and
        // nothing to undo. A click still just selects.
        let at = row(&h, "one");
        drag(&mut h, at.center(), at.center() + Vec2::new(0.0, 6.0));
        drag(&mut h, at.center(), at.center() - Vec2::new(400.0, 0.0));
        assert_eq!(order(&h), ["four", "one", "three", "two"]);
        assert_eq!(h.state().undo.len(), 3);
        h.get_by_label("three").click();
        h.run_steps(2);
        assert_eq!(h.state().sel_index(), Some(2));

        // Several selected, one of them dragged: they all go, in their
        // own order, and stay selected.
        h.state_mut().set_selection(&[0, 2]);
        h.run_steps(2);
        let (from, onto) = (row(&h, "three"), row(&h, "two"));
        drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
        assert_eq!(order(&h), ["one", "two", "four", "three"]);
        let mut sel = h.state().sel_indices();
        sel.sort_unstable();
        assert_eq!(sel, [2, 3]);
        // Undo puts them back.
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(3);
        assert_eq!(order(&h), ["four", "one", "three", "two"]);

        // Escape while dragging calls it off.
        let (from, onto) = (row(&h, "four"), row(&h, "two"));
        h.hover_at(from.center());
        h.run_steps(1);
        h.drag_at(from.center());
        h.run_steps(1);
        h.hover_at(onto.center());
        h.run_steps(2);
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        h.drop_at(onto.center());
        h.run_steps(3);
        assert_eq!(order(&h), ["four", "one", "three", "two"]);
    }

    #[test]
    fn a_group_is_dragged_whole_and_dropped_on_as_one() {
        use egui_kittest::kittest::NodeT;
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <g id="pair">
              <rect id="left" x="5" y="5" width="15" height="15" fill="#c00000"/>
              <rect id="right" x="25" y="5" width="15" height="15" fill="#00a000"/>
            </g>
            <rect id="solo" x="45" y="5" width="15" height="15" fill="#0000c0"/>
            <rect id="other" x="65" y="5" width="15" height="15" fill="#c0a000"/>
        </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        // (Layers in front, as this is about its list.)
        h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
        h.state_mut().set_document(doc);
        h.run_steps(4);
        let order = |h: &Harness<'_, Studio>| h.state().names.clone();
        let row = |h: &Harness<'_, Studio>, name: &str| {
            h.query_all_by_label(name)
                .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ListItem)
                .unwrap()
                .rect()
        };
        let drag = |h: &mut Harness<'_, Studio>, from: Pos2, to: Pos2| {
            h.hover_at(from);
            h.run_steps(1);
            h.drag_at(from);
            h.run_steps(1);
            for k in 1..=4 {
                h.hover_at(from + (to - from) * (k as f32 / 4.0));
                h.run_steps(1);
            }
            h.drop_at(to);
            h.run_steps(3);
        };
        assert_eq!(order(&h), ["left", "right", "solo", "other"]);
        // (The document's only group starts open; closed, for its row.)
        assert!(h.state().layout.expanded.contains("pair"));
        h.state_mut().layout.expanded.clear();
        h.run_steps(2);
        // The group's row (closed) dragged above "solo": both its layers go.
        let (from, onto) = (row(&h, "pair"), row(&h, "solo"));
        drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
        assert_eq!(order(&h), ["solo", "left", "right", "other"]);
        // A layer dropped on the group's top half goes above all of it
        // (sewn after it); on its bottom half, under all of it.
        let (from, onto) = (row(&h, "solo"), row(&h, "pair"));
        drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
        assert_eq!(order(&h), ["left", "right", "solo", "other"]);
        let (from, onto) = (row(&h, "other"), row(&h, "pair"));
        drag(&mut h, from.center(), onto.center() + Vec2::new(0.0, 6.0));
        assert_eq!(order(&h), ["other", "left", "right", "solo"]);
        assert_eq!(h.state().undo.len(), 3);
    }

    #[test]
    fn the_sequence_view_lists_color_blocks_and_drags_them() {
        use egui_kittest::kittest::NodeT;
        // Two reds one after another (one block), a green and a blue.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="left" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="right" x="25" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="solo" x="45" y="5" width="15" height="15" fill="#00a000"/>
            <rect id="other" x="65" y="5" width="15" height="15" fill="#0000c0"/>
        </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.state_mut().set_document(doc);
        h.run_steps(4);
        let order = |h: &Harness<'_, Studio>| h.state().names.clone();
        let row = |h: &Harness<'_, Studio>, name: &str| {
            h.query_all_by_label(name)
                .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ListItem)
                .unwrap()
                .rect()
        };
        // A block's bar: its number, and its thread's name.
        let bar = |h: &Harness<'_, Studio>, k: usize, c: [u8; 3]| {
            let (_, name, number) = crate::threads::nearest(h.state().view_tools.brand, c);
            format!("{k}  {}", crate::threads::label(name, number))
        };
        let (red, green, blue) = ([0xc0, 0, 0], [0, 0xa0, 0], [0, 0, 0xc0]);
        let drag = |h: &mut Harness<'_, Studio>, from: Pos2, to: Pos2| {
            h.hover_at(from);
            h.run_steps(1);
            h.drag_at(from);
            h.run_steps(1);
            for k in 1..=4 {
                h.hover_at(from + (to - from) * (k as f32 / 4.0));
                h.run_steps(1);
            }
            h.drop_at(to);
            h.run_steps(3);
        };
        let click_at = |h: &mut Harness<'_, Studio>, at: Pos2| {
            h.hover_at(at);
            h.run_steps(1);
            h.drag_at(at);
            h.run_steps(1);
            h.drop_at(at);
            h.run_steps(2);
        };
        // A tab beside Layers.
        h.get_by_label("Sequence tab").click();
        h.run_steps(3);
        assert_eq!(
            h.state().dock.active[PanelId::Objects.index()],
            Some(PanelId::Sequence)
        );
        // Three blocks in the order sewn, each with what it sews under it.
        let blocks = h.state().sequence_blocks();
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0].0, Some(red));
        assert_eq!(blocks[0].1.len(), 2);
        let (b1, b2, b3) = (bar(&h, 1, red), bar(&h, 2, green), bar(&h, 3, blue));
        assert!(row(&h, &b1).top() < row(&h, "left").top());
        assert!(row(&h, "left").top() < row(&h, &b2).top());
        assert!(row(&h, "right").top() < row(&h, &b2).top());
        assert!(row(&h, &b2).top() < row(&h, "solo").top());
        assert!(row(&h, "solo").top() < row(&h, &b3).top());
        assert!(row(&h, &b3).top() < row(&h, "other").top());

        // A click on a bar selects what its thread sews there.
        let at = row(&h, &b1).center();
        click_at(&mut h, at);
        assert_eq!(h.state().sel_indices().len(), 2);

        // An object dragged above the first bar is sewn first: a block of
        // its own, and the others are numbered after it.
        let (from, onto) = (row(&h, "other"), row(&h, &b1));
        drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
        assert_eq!(order(&h)[0], "other");
        assert_eq!(h.state().sequence_blocks()[0].0, Some(blue));
        // A bar dragged takes everything it sews: the reds to the end.
        let (from, last) = (row(&h, &bar(&h, 2, red)), row(&h, "solo"));
        drag(&mut h, from.center(), last.center() + Vec2::new(0.0, 6.0));
        assert_eq!(order(&h)[..2], ["other", "solo"]);
        let colors: Vec<_> = h.state().sequence_blocks().iter().map(|b| b.0).collect();
        assert_eq!(colors, [Some(blue), Some(green), Some(red)]);

        // The arrows: up is earlier, and takes the object past its
        // neighbour (here into a block of its own between the others).
        h.state_mut().set_selection(&[1]);
        h.run_steps(2);
        h.get_by_label("Sew earlier").click();
        h.run_steps(3);
        assert_eq!(order(&h)[..2], ["solo", "other"]);

        // A bar closes over its objects.
        let reds = bar(&h, 3, red);
        let at = row(&h, &reds).left_center() + Vec2::new(GUTTER + 10.0, 0.0);
        click_at(&mut h, at);
        assert!(h.query_by_label("left").is_none());
        assert!(h.query_by_label(&reds).is_some());

        // In cap order the plan decides: nothing moves.
        h.state_mut().doc.settings.hat_order = true;
        h.run_steps(3);
        let was = order(&h);
        let (from, onto) = (row(&h, "other"), row(&h, "solo"));
        drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
        assert_eq!(order(&h), was);

        // Back to the stack: the same objects, the top one first.
        h.state_mut().doc.settings.hat_order = false;
        h.get_by_label("Layers tab").click();
        h.run_steps(3);
        assert!(h.query_by_label(&reds).is_none());
    }

    #[test]
    fn a_sequence_put_in_order_by_hand_stays_so() {
        use egui_kittest::kittest::NodeT;
        // Four of one thread, listed zigzag across the hoop: the plan
        // sews them the shortest way round (a, b, c, d by where they are).
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="a" x="5" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="c" x="55" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="b" x="30" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="d" x="80" y="5" width="12" height="12" fill="#c00000"/>
        </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        // (Layers in front, as this is about its list.)
        h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
        h.state_mut().set_document(doc);
        h.run_steps(4);
        let sewn = |h: &Harness<'_, Studio>| -> Vec<String> {
            let s = h.state();
            s.design.sew_order.iter().map(|&i| s.names[i].clone()).collect()
        };
        let row = |h: &Harness<'_, Studio>, name: &str| {
            h.query_all_by_label(name)
                .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ListItem)
                .unwrap()
                .rect()
        };
        let drag = |h: &mut Harness<'_, Studio>, from: Pos2, to: Pos2| {
            h.hover_at(from);
            h.run_steps(1);
            h.drag_at(from);
            h.run_steps(1);
            for k in 1..=4 {
                h.hover_at(from + (to - from) * (k as f32 / 4.0));
                h.run_steps(1);
            }
            h.drop_at(to);
            h.run_steps(4);
        };
        assert_eq!(sewn(&h), ["a", "b", "c", "d"]);
        // (The Threads panel stays as it is: it lists each thread once.)
        h.get_by_label("Sequence tab").click();
        h.run_steps(3);
        assert!(!h.state().dock.collapsed(PanelId::Threads));
        // The list is the order sewn, not the document's.
        assert!(row(&h, "b").top() < row(&h, "c").top());

        // d dragged above b is sewn there, and the block keeps the order
        // listed: the document's now, and every object's to keep.
        let (from, onto) = (row(&h, "d"), row(&h, "b"));
        drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
        assert_eq!(h.state().names, ["a", "d", "b", "c"]);
        assert_eq!(sewn(&h), ["a", "d", "b", "c"]);
        assert!(h.state().doc.shapes.iter().all(|s| s.params.keep == Some(true)));
        assert!(row(&h, "d").top() < row(&h, "b").top());
        // The arrows too.
        h.state_mut().set_selection(&[3]);
        h.run_steps(2);
        h.get_by_label("Sew earlier").click();
        h.run_steps(4);
        assert_eq!(sewn(&h), ["a", "d", "c", "b"]);
        // It's saved with the design.
        let saved = h.state().doc.to_svg().unwrap();
        let again = zigzag::document::Document::from_svg(&saved, "t", None).unwrap();
        assert!(again.shapes.iter().all(|s| s.params.keep == Some(true)));

        // The panel's menu puts it back: the shortest way round again.
        h.get_by_label("Sequence menu").click();
        h.run_steps(2);
        h.get_by_label("Reset Sequence Order").click();
        h.run_steps(4);
        assert!(h.state().doc.shapes.iter().all(|s| s.params.keep.is_none()));
        assert_eq!(sewn(&h), ["a", "b", "c", "d"]);

        // An object that stops the machine ends its block: what's sewn
        // after it, in the same thread, is a block of its own, marked.
        assert_eq!(h.state().sequence_blocks().len(), 1);
        assert!(h.query_by_label_contains("stop").is_none());
        h.state_mut().doc.shapes[1].params.stop = Some(true);
        h.state_mut().replan();
        h.run_steps(3);
        assert_eq!(h.state().sequence_blocks().len(), 2);
        assert!(h.query_by_label_contains("· stop").is_some());
        // Under the list: the blocks and the trims.
        assert!(h.query_by_label_contains("2 color blocks ·").is_some());
    }

    #[test]
    fn the_sequence_holds_its_order_while_the_plan_is_behind() {
        // Four of one thread, sewn the shortest way round: a, b, c, d.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="a" x="5" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="c" x="55" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="b" x="30" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="d" x="80" y="5" width="12" height="12" fill="#c00000"/>
        </svg>"##;
        let mut s = Studio::with_file(None, None);
        s.set_document(zigzag::document::Document::from_svg(svg, "t", None).unwrap());
        s.replan();
        let listed = |s: &Studio| -> Vec<String> {
            let names = s.doc.object_names();
            s.sequence_blocks()
                .iter()
                .flat_map(|b| b.1.iter().map(|&i| names[i].clone()))
                .collect()
        };
        let at = |s: &Studio, name: &str| {
            s.doc.object_names().iter().position(|n| n == name).unwrap()
        };
        assert_eq!(listed(&s), ["a", "b", "c", "d"]);
        // d is put before b. A big design's plan comes later, off this
        // thread: until it does, the one shown is of the document as it
        // was, and the list is as it was put, not that plan's places read
        // off the objects now there.
        assert!(s.sequence_move(&[at(&s, "d")], at(&s, "b")));
        assert!(!s.plan_is_current());
        assert_eq!(listed(&s), ["a", "d", "b", "c"]);
        // Another move before the plan's here moves what's listed.
        assert!(s.sequence_move(&[at(&s, "c")], at(&s, "d")));
        assert_eq!(s.doc.object_names(), ["a", "c", "d", "b"]);
        assert_eq!(listed(&s), ["a", "c", "d", "b"]);
        assert!(s.doc.shapes.iter().all(|x| x.params.keep == Some(true)));
        s.replan();
        assert_eq!(listed(&s), ["a", "c", "d", "b"]);
    }

    #[test]
    fn layers_rows_have_a_place_for_what_the_thread_does_next() {
        use egui_kittest::kittest::Queryable;
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="16" height="16" fill="#c00000"/>
            <rect id="two" x="30" y="5" width="16" height="16" fill="#c00000"/>
        </svg>"##;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        h.state_mut().set_document(doc);
        h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Objects);
        h.run_steps(4);
        // Layers rows have the place too, to point at and set (what's
        // shown at rest is the panel menu's to say).
        assert!(!h.state().dock.layers_commands);
        assert_eq!(h.query_all_by_label("After this object").count(), 2);
        assert_eq!(h.query_all_by_label("Before this object").count(), 0, "one place a row");
    }

    #[test]
    fn a_sequence_row_shows_a_command_only_when_ones_set_and_offers_both_when_pointed_at() {
        use egui_kittest::kittest::Queryable;
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="16" height="16" fill="#c00000"/>
            <rect id="two" x="30" y="5" width="16" height="16" fill="#c00000"/>
        </svg>"##;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        h.state_mut().set_document(doc);
        h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
        h.run_steps(4);
        let one = h.state().doc.object_names().iter().position(|n| n == "one").unwrap();
        // Each row has its two places (for a pointer, or a screen reader),
        // with nothing set in either.
        assert_eq!(h.query_all_by_label("After this object").count(), 2);
        assert_eq!(h.query_all_by_label("Before this object").count(), 0, "one place a row");
        let p = &h.state().doc.shapes[one].params;
        assert_eq!((p.trim_before, p.trim, p.stop), (None, None, None));
        let blocks = h.state().design.blocks.len();
        // After the first: its menu, and Stop from it. A stop in the same
        // thread is a block more at the machine, and a step to undo.
        let after = h.query_all_by_label("After this object").next().unwrap().rect();
        let row_one = h
            .query_all_by_label("one")
            .map(|n| n.rect())
            .find(|r| (r.center().y - after.center().y).abs() < 2.0);
        assert!(row_one.is_some(), "the first row's place is on its row");
        h.hover_at(after.center());
        h.run_steps(2);
        h.query_all_by_label("After this object").next().unwrap().click();
        h.run_steps(4);
        h.get_by_label("Stop").click();
        h.run_steps(4);
        h.state_mut().plan_now();
        h.run_steps(2);
        let p = &h.state().doc.shapes[one].params;
        assert_eq!((p.trim, p.stop), (None, Some(true)));
        assert_eq!(h.state().design.blocks.len(), blocks + 1);
        assert_eq!(h.state().undo.len(), 1);
        // A cut too (each its own); then both off: ZigZag decides.
        h.query_all_by_label("After this object").next().unwrap().click();
        h.run_steps(4);
        // (The bar's marks are named when pointed at.)
        let trim = h.get_by_label("Trim After").rect();
        h.hover_at(trim.center());
        h.run_steps(60);
        assert_eq!(h.query_all_by_label("Trim After").count(), 2, "its name, in a tip");
        h.query_all_by_label("Trim After").next().unwrap().click();
        h.run_steps(4);
        let p = &h.state().doc.shapes[one].params;
        assert_eq!((p.trim, p.stop), (Some(true), Some(true)));
        // The ones set, clicked again: off.
        for set in ["Trim After", "Stop"] {
            h.query_all_by_label("After this object").next().unwrap().click();
            h.run_steps(4);
            h.get_by_label(set).click();
            h.run_steps(4);
        }
        let p = &h.state().doc.shapes[one].params;
        assert_eq!((p.trim, p.stop), (None, None));
        // The count of trims under the list: a click keeps every row's
        // showing (the panel menu's Always Show Trims), another lets
        // them go.
        assert!(!h.state().dock.sequence_commands, "pointed at or selected, to begin with");
        let trims = h.state().design.trim_count();
        let label = if trims == 1 { "1 trim".to_string() } else { format!("{trims} trims") };
        h.get_by_label(&label).click();
        h.run_steps(3);
        assert!(h.state().dock.sequence_commands);
        h.get_by_label(&label).click();
        h.run_steps(3);
        assert!(!h.state().dock.sequence_commands);
    }

    #[test]
    fn the_sequence_numbers_its_bars_as_the_machine_numbers_its_blocks() {
        // A red square wholly under a blue one (it sews nothing), a band,
        // and a red square again.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="under" x="8" y="8" width="10" height="10" fill="#c00000"/>
            <rect id="over" x="5" y="5" width="16" height="16" fill="#0000c0"/>
            <rect id="band" x="30" y="5" width="30" height="4" fill="#00a000"/>
            <rect id="last" x="70" y="5" width="15" height="15" fill="#c00000"/>
        </svg>"##;
        let mut s = Studio::with_file(None, None);
        s.set_document(zigzag::document::Document::from_svg(svg, "t", None).unwrap());
        s.replan();
        let names = s.doc.object_names();
        let under = names.iter().position(|n| n == "under").unwrap();
        let band = names.iter().position(|n| n == "band").unwrap();
        assert_eq!(s.design.per_shape[under], 0, "covered: nothing to sew");
        // No bar of its own for what the machine never sews: the bars are
        // the machine's blocks, numbered as it numbers them.
        let runs = s.sequence_runs();
        assert_eq!(s.design.blocks.len(), 3);
        assert_eq!(runs.len(), 3);
        assert!(runs[0].members.contains(&under));
        let at: Vec<_> = runs.iter().map(|r| r.at).collect();
        assert_eq!(at, [Some((1, 1)), Some((2, 2)), Some((3, 3))]);
        // The band as a satin in two threads: two blocks at the machine,
        // one bar here, numbered for both, and what's after it numbered
        // as the machine has it.
        s.doc.shapes[band].params.kind = Some(Kind::Satin);
        s.doc.shapes[band].params.colors = Some(vec![[0, 0xa0, 0], [0xe0, 0xc0, 0]]);
        s.replan();
        let runs = s.sequence_runs();
        let blocks = s.design.blocks.len();
        assert_eq!(blocks, 4, "{:?}", s.design.block_shapes);
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[1].members, [band]);
        assert_eq!(runs[1].at, Some((2, 3)));
        assert_eq!(runs[2].at, Some((4, 4)));
    }

    #[test]
    fn the_rows_show_where_zigzag_cuts_of_its_own_accord() {
        use egui_kittest::kittest::Queryable;
        // Two squares of one thread, far apart: a cut between them that
        // nobody asked for.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="two" x="80" y="5" width="12" height="12" fill="#c00000"/>
        </svg>"##;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        h.state_mut().set_document(doc);
        h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
        h.state_mut().replan();
        h.run_steps(4);
        let s = h.state();
        assert_eq!(s.design.trim_count(), 1);
        let first = s.design.sew_order[0];
        let cuts = s.planned_cuts();
        assert_eq!(cuts.iter().filter(|&&c| c).count(), 1);
        assert!(cuts[first], "after the one sewn first");
        // Said on its row (the mark is dim; nothing's set on the object).
        let end = h.query_all_by_label("After this object").next().unwrap().rect();
        h.hover_at(end.center());
        h.run_steps(40);
        assert!(h.query_by_label("ZigZag cuts the thread after this object").is_some());
        assert_eq!(h.state().doc.shapes[first].params.trim, None);
        // Set on the object: it's the object's now, not ZigZag's.
        h.state_mut().doc.shapes[first].params.trim = Some(true);
        h.state_mut().replan();
        assert!(h.state().planned_cuts().iter().all(|&c| !c));
    }

    #[test]
    fn a_trim_or_stop_set_on_a_row_is_in_the_plan_and_the_counts_and_undone_in_a_step() {
        use egui_kittest::kittest::Queryable;
        // Two squares of one thread, well apart: a cut of ZigZag's own.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="two" x="70" y="5" width="12" height="12" fill="#c00000"/>
        </svg>"##;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        h.state_mut().set_document(doc);
        h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
        h.state_mut().replan();
        h.run_steps(4);
        // (What ZigZag cuts by itself here, if anything: the measure.)
        let (own, shown) = (h.state().design.trim_count(), h.state().planned_cuts());
        assert_eq!(shown.iter().filter(|&&c| c).count(), own);
        assert_eq!(h.state().design.blocks.len(), 1);
        let first = h.state().design.sew_order[0];
        let second = h.state().design.sew_order[1];
        // ZigZag's own cut, pointed at on either row: where it is (for
        // the canvas's red point).
        let cut = h.state().link_at(first, true);
        assert!(matches!(cut, Some(Link::Cut(_))), "{cut:?}");
        assert_eq!(h.state().link_at(second, false), cut);
        assert_eq!(h.state().link_at(second, true), None, "the block's end");
        // The Stitch panel is of the object selected: what a row sets
        // shows there (they're the same settings).
        h.state_mut().set_selection(&[first]);
        h.run_steps(3);
        fn boxed(h: &Harness<'_, Studio>, label: &str) -> Option<bool> {
            use egui::accesskit::Toggled;
            use egui_kittest::kittest::NodeT;
            h.query_all_by_label(label)
                .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::CheckBox)
                .filter_map(|n| n.accesskit_node().toggled())
                .map(|t| t == Toggled::True)
                .next()
        }
        fn pick(h: &mut Harness<'_, Studio>, place: &str, what: &str) {
            use egui_kittest::kittest::NodeT;
            h.query_all_by_label(place).next().unwrap().click();
            h.run_steps(4);
            // (The bar's, not the Stitch panel's box of the same name.)
            h.query_all_by_label(what)
                .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
                .unwrap()
                .click();
            h.run_steps(4);
            h.state_mut().plan_now();
            h.run_steps(3);
        }
        // Trim After, on the first row: a cut in the plan (and so in the
        // count under the list and along the bottom), the object's own
        // (what the Stitch panel's box shows), and none of ZigZag's.
        // (An agent's before, say: set by hand now, and so the person's.)
        h.state_mut().doc.shapes[first].params.agent_set = Some(true);
        pick(&mut h, "After this object", "Trim After");
        assert_eq!(h.state().doc.shapes[first].params.agent_set, None);
        assert_eq!(boxed(&h, "After"), Some(true), "in the Stitch panel too");
        assert_eq!(boxed(&h, "Stop"), Some(false));
        let s = h.state();
        assert_eq!(s.doc.shapes[first].params.trim, Some(true));
        assert_eq!(s.design.trim_count(), 1);
        assert!(s.planned_cuts().iter().all(|&c| !c), "the object's now, not ZigZag's");
        assert_eq!(s.undo.len(), 1);
        // A stop as well: each its own (as the Stitch panel has them); a
        // block more at the machine and in the list.
        pick(&mut h, "After this object", "Stop");
        let s = h.state();
        let p = &s.doc.shapes[first].params;
        assert_eq!((p.trim, p.stop), (Some(true), Some(true)));
        assert_eq!(s.design.blocks.len(), 2);
        assert_eq!(s.sequence_runs().len(), 2);
        assert_eq!(s.undo.len(), 2);
        // The stop off again (the lit one clicked): the cut stays.
        pick(&mut h, "After this object", "Stop");
        let s = h.state();
        let p = &s.doc.shapes[first].params;
        assert_eq!((p.trim, p.stop), (Some(true), None));
        assert_eq!((s.design.blocks.len(), s.design.trim_count()), (1, 1));
        // And the cut: nothing set, and sewn through again.
        pick(&mut h, "After this object", "Trim After");
        let s = h.state();
        assert_eq!(s.doc.shapes[first].params.trim, None);
        assert_eq!((s.design.trim_count(), s.planned_cuts()), (own, shown.clone()));
        // Not cut after it, far as the next may be: by a jump (a run of
        // its own, uncut), or by a run (sewn there, one piece of thread).
        // One or the other, and not with a cut.
        pick(&mut h, "After this object", "Jump to Next");
        assert_eq!(boxed(&h, "After"), Some(false));
        {
            use egui_kittest::kittest::NodeT;
            let shown: Vec<String> = h
                .query_all_by_role(egui::accesskit::Role::ComboBox)
                .filter_map(|n| n.accesskit_node().value())
                .collect();
            assert!(shown.iter().any(|v| v == "Jump"), "the Stitch panel's Connect: {shown:?}");
        }
        let s = h.state();
        assert_eq!(s.doc.shapes[first].params.join, Some(Join::Jump));
        assert_eq!(s.design.trim_count(), 0);
        // (Nothing lit on the canvas for a jump: there's nothing of it
        // to take in hand.)
        assert_eq!((s.link_at(first, true), s.link_at(second, false)), (None, None));
        assert!(s.planned_cuts().iter().all(|&c| !c));
        pick(&mut h, "After this object", "Run to Next");
        let s = h.state();
        assert_eq!(s.doc.shapes[first].params.join, Some(Join::Run));
        assert_eq!((s.design.trim_count(), s.design.blocks[0].runs.len()), (0, 1));
        let way = s.link_at(first, true);
        assert!(matches!(&way, Some(Link::Way(w)) if w.len() >= 2), "{way:?}");
        pick(&mut h, "After this object", "Trim After");
        let p = &h.state().doc.shapes[first].params;
        assert_eq!((p.trim, p.join), (Some(true), None));
        pick(&mut h, "After this object", "Jump to Next");
        let p = &h.state().doc.shapes[first].params;
        assert_eq!((p.trim, p.join), (None, Some(Join::Jump)));
        pick(&mut h, "After this object", "Jump to Next");
        let s = h.state();
        assert_eq!(s.doc.shapes[first].params.join, None);
        assert_eq!((s.design.trim_count(), s.planned_cuts()), (own, shown.clone()));
        // A cut asked for before the second object (the Stitch panel's
        // Trim Before) is the same cut: it's on the first's row, where
        // the thread is cut, as set; and taken off from there.
        h.state_mut().set_selection(&[second]);
        h.run_steps(3);
        h.get_by_label("Before").click();
        h.run_steps(3);
        h.state_mut().plan_now();
        h.run_steps(3);
        let s = h.state();
        assert_eq!(s.doc.shapes[second].params.trim_before, Some(true));
        assert_eq!(s.design.trim_count(), 1);
        assert!(s.planned_cuts().iter().all(|&c| !c), "its own, not ZigZag's too");
        let steps = s.undo.len();
        let end = h.query_all_by_label("After this object").next().unwrap().rect();
        h.hover_at(end.center());
        h.run_steps(40);
        assert!(h.query_by_label("The thread is cut after this object").is_some());
        pick(&mut h, "After this object", "Trim After");
        let s = h.state();
        assert_eq!(s.doc.shapes[second].params.trim_before, None);
        assert_eq!(s.doc.shapes[first].params.trim, None);
        assert_eq!((s.design.trim_count(), s.planned_cuts()), (own, shown.clone()));
        assert_eq!(s.undo.len(), steps + 1, "one step");
        // Undone: the cut's asked for again.
        h.state_mut().pending_history = Some(crate::app::History::Undo);
        h.run_steps(3);
        assert_eq!(h.state().doc.shapes[second].params.trim_before, Some(true));
    }

    #[test]
    fn the_rows_show_where_zigzag_sews_on_of_its_own_accord() {
        use egui_kittest::kittest::Queryable;
        // Two squares of one thread near each other, in a document that sews
        // across gaps that short: a connection nobody set (the canvas
        // shows it, to take in hand).
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="two" x="23" y="5" width="12" height="12" fill="#c00000"/>
        </svg>"##;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        let mut doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        doc.settings.connect_mm = 40.0;
        h.state_mut().set_document(doc);
        h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
        h.state_mut().replan();
        h.run_steps(4);
        let (first, second) = {
            let o = &h.state().design.sew_order;
            (o[0], o[1])
        };
        let (a, b) = (h.state().doc.shapes[first].uid, h.state().doc.shapes[second].uid);
        assert_eq!(h.state().design.trim_count(), 0);
        let ways = h.state().connections();
        assert_eq!(ways.iter().map(|c| c.uid).collect::<Vec<_>>(), [b], "to the second");
        // On the first's row: sewn on from there (and no cut).
        let made = h.state_mut().planned_after();
        assert!(made.sewn.contains(&a) && !made.sewn.contains(&b));
        assert!(made.cut.is_empty());
        // Every object that sews has something said of its end: the
        // second is the last sewn.
        assert_eq!((made.end, made.change.len()), (Some(b), 0));
        let end = h.query_all_by_label("After this object").next().unwrap().rect();
        h.hover_at(end.center());
        h.run_steps(40);
        assert!(h.query_by_label("ZigZag sews the thread on to the next object").is_some());
        // And the way it goes, for the canvas, from either row.
        let way = h.state().link_at(first, true);
        assert!(matches!(&way, Some(Link::Way(w)) if w.len() >= 2), "{way:?}");
        assert_eq!(h.state().link_at(second, false), way);
        // A cut set there: the object's, and no connection of ZigZag's.
        h.state_mut().doc.shapes[first].params.trim = Some(true);
        h.state_mut().replan();
        h.run_steps(3);
        let made = h.state_mut().planned_after();
        assert!(made.sewn.is_empty() && made.cut.contains(&a), "cut there now (its own: shown as set)");
    }

    #[test]
    fn a_command_set_on_a_row_leaves_the_list_as_it_is() {
        use egui_kittest::kittest::Queryable;
        // Four squares of one thread, drawn in an order that isn't the
        // shortest way round them: ZigZag sews a, c, then the far two.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="a" x="2" y="5" width="8" height="8" fill="#c00000"/>
            <rect id="b" x="80" y="5" width="8" height="8" fill="#c00000"/>
            <rect id="c" x="14" y="5" width="8" height="8" fill="#c00000"/>
            <rect id="d" x="66" y="5" width="8" height="8" fill="#c00000"/>
        </svg>"##;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        h.state_mut().set_document(doc);
        h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
        h.state_mut().replan();
        h.run_steps(4);
        let sewn = |s: &Studio| -> Vec<String> {
            let names = s.doc.object_names();
            s.design.sew_order.iter().map(|&i| names[i].clone()).collect()
        };
        let was = sewn(h.state());
        assert_eq!(was, ["a", "c", "d", "b"], "the shortest way, not as drawn");
        // Run to Next on the second row (c): it's d it runs to, as
        // listed, and the list is as it was. (An object with a command
        // isn't moved about to shorten the way; left to that, its block
        // would be sewn as drawn, and c followed by something else.)
        h.query_all_by_label("After this object").nth(1).unwrap().click();
        h.run_steps(4);
        h.get_by_label("Run to Next").click();
        h.run_steps(4);
        h.state_mut().plan_now();
        h.run_steps(3);
        let s = h.state();
        assert_eq!(sewn(s), was);
        let c = s.doc.object_names().iter().position(|n| n == "c").unwrap();
        assert_eq!(s.doc.shapes[c].params.join, Some(Join::Run));
        assert_eq!(s.undo.len(), 1, "one step");
        // The connection's there, from c to d, for the canvas to show.
        let d = s.doc.object_names().iter().position(|n| n == "d").unwrap();
        let way = s.link_at(c, true);
        assert!(matches!(&way, Some(Link::Way(_))), "{way:?}");
        assert_eq!(s.link_at(d, false), way);
        // The same from the Stitch panel: d cut after, and the list as
        // it was. (An object with a cut isn't moved about either.)
        h.state_mut().set_selection(&[d]);
        h.run_steps(3);
        h.get_by_label("After").click();
        h.run_steps(3);
        h.state_mut().plan_now();
        h.run_steps(3);
        let s = h.state();
        assert_eq!(sewn(s), was);
        let d = s.doc.object_names().iter().position(|n| n == "d").unwrap();
        assert_eq!(s.doc.shapes[d].params.trim, Some(true));
        assert_eq!(s.undo.len(), 2, "one step more");
        h.state_mut().pending_history = Some(crate::app::History::Undo);
        h.run_steps(3);
        // Undone: the order drawn, and sewn the shortest way again.
        h.state_mut().pending_history = Some(crate::app::History::Undo);
        h.run_steps(3);
        h.state_mut().plan_now();
        h.run_steps(3);
        assert_eq!(sewn(h.state()), was);
        assert!(h.state().doc.shapes.iter().all(|s| s.params.keep.is_none() && s.params.join.is_none()));
    }

    #[test]
    fn a_texts_letters_say_what_the_thread_does_after_them() {
        use zigzag::params::Link;
        let mut s = Studio::with_file(None, None);
        let r = s.run_mcp_call("add_text", &serde_json::json!({ "text": "CAMP", "size_mm": 15.0 }));
        assert!(!r.is_error);
        s.replan();
        let text = 0;
        let cuts = s.design.trim_count();
        assert_eq!(cuts, 3, "a cut between each letter and the next, left to itself");
        assert_eq!(s.doc.glyph_boxes(text).len(), 4);
        let set = |s: &mut Studio, said: Vec<(usize, Link)>| {
            s.doc.shapes[text].params.letters = (!said.is_empty()).then_some(said);
            s.replan();
            (s.design.trim_count(), s.design.blocks[0].runs.len())
        };
        let runs = s.design.blocks[0].runs.len();
        // After the C, run on: one cut the fewer, and a run the fewer.
        assert_eq!(set(&mut s, vec![(0, Link::Run)]), (cuts - 1, runs - 1));
        // Jump: uncut, the pieces as they were.
        assert_eq!(set(&mut s, vec![(0, Link::Jump)]), (cuts - 1, runs));
        // Every letter run on: one piece of thread.
        let all = (0..4).map(|k| (k, Link::Run)).collect();
        assert_eq!(set(&mut s, all).0, 0);
        // None said: as it was.
        assert_eq!(set(&mut s, Vec::new()), (cuts, runs));
        // Kept in the file.
        s.doc.shapes[text].params.letters = Some(vec![(0, Link::Run), (2, Link::Trim)]);
        let again = zigzag::document::Document::from_svg(&s.doc.to_svg().unwrap(), "t", None).unwrap();
        assert_eq!(again.shapes[text].params.letters, Some(vec![(0, Link::Run), (2, Link::Trim)]));
    }

    #[test]
    fn text_in_separate_layers_and_sequence_has_no_widget_id_clashes() {
        let mut s = Studio::with_file(None, None);
        assert!(
            !s.run_mcp_call(
                "add_text",
                &serde_json::json!({"text":"CAMP","size_mm":15.0})
            )
            .is_error
        );
        s.replan();
        s.dock.separate(PanelId::Sequence);
        s.dock
            .move_panel(PanelId::Sequence, Place::Right, Some(PanelId::Objects));
        s.dock.reveal(PanelId::Sequence);
        s.dock.reveal(PanelId::Objects);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1800., 1100.))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        fn clashes(shape: &egui::Shape) -> Vec<String> {
            match shape {
                egui::Shape::Text(t) if t.galley.text().contains("use of widget ID") => {
                    vec![t.galley.text().to_owned()]
                }
                egui::Shape::Vec(v) => v.iter().flat_map(clashes).collect(),
                _ => Vec::new(),
            }
        }
        h.ctx
            .set_missing_glyph_policy(egui::epaint::text::MissingGlyphPolicy::Tofu);
        h.ctx.options_mut(|o| o.warn_on_id_clash = true);
        h.run_steps(8);
        assert_eq!(h.query_all_by_label("Letters").count(), 2);
        let assert_no_clashes = |h: &Harness<Studio>| {
            let errors: Vec<_> = h
                .output()
                .shapes
                .iter()
                .flat_map(|s| clashes(&s.shape))
                .collect();
            assert!(errors.is_empty(), "{errors:?}");
        };
        assert_no_clashes(&h);
        // Both lists share the text's expanded state, but not widget IDs.
        h.query_all_by_label("Letters").next().unwrap().click();
        h.run_steps(4);
        assert_eq!(h.query_all_by_label("After this letter").count(), 6);
        assert_no_clashes(&h);
    }

    #[test]
    fn a_texts_row_opens_to_its_letters_each_with_a_place_for_the_thread_after_it() {
        use egui_kittest::kittest::Queryable;
        use zigzag::params::Link;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
        let r = h.state_mut().run_mcp_call("add_text", &serde_json::json!({ "text": "CAMP", "size_mm": 15.0 }));
        assert!(!r.is_error);
        h.state_mut().replan();
        h.run_steps(4);
        if let Ok(to) = std::env::var("ZIGZAG_WRITE_TEXT_SVG") {
            std::fs::write(to, h.state().doc.to_svg().unwrap()).unwrap();
        }
        let cuts = h.state().design.trim_count();
        assert_eq!(cuts, 3);
        // Shut: the text's one row, and no letters.
        assert_eq!(h.query_all_by_label("After this letter").count(), 0);
        let rows = h.state().object_rows().len();
        h.get_by_label("Letters").click();
        h.run_steps(4);
        // Open: a row for each letter, in the order sewn, each saying the
        // thread's cut after it; but the last, which the text's own row
        // speaks for.
        let visits = h.state().letter_visits(0);
        let mut names: Vec<String> = visits.iter().map(|v| v.label.clone()).collect();
        assert_eq!(visits.len(), 4, "{visits:?}");
        assert!(visits[..3].iter().all(|v| v.after == LetterAfter::Cut), "{visits:?}");
        assert_eq!(visits[3].after, LetterAfter::End);
        names.sort();
        assert_eq!(names, ["A", "C", "M", "P"]);
        assert_eq!(h.state().object_rows().len(), rows + 4);
        assert_eq!(h.query_all_by_label("After this letter").count(), 3);
        // Run to Next on the first letter sewn: kept on the text, by the
        // letter's place in it; a cut the fewer; one undo step.
        let first = visits[0].glyph;
        h.query_all_by_label("After this letter").next().unwrap().click();
        h.run_steps(4);
        h.get_by_label("Run to Next").click();
        h.run_steps(4);
        h.state_mut().plan_now();
        h.run_steps(3);
        let s = h.state();
        assert_eq!(s.doc.shapes[0].params.letters, Some(vec![(first, Link::Run)]));
        assert_eq!(s.design.trim_count(), cuts - 1);
        assert_eq!(s.letter_visits(0)[0].after, LetterAfter::Sewn);
        // The one set, clicked again: off, and cut as before.
        h.query_all_by_label("After this letter").next().unwrap().click();
        h.run_steps(4);
        h.get_by_label("Run to Next").click();
        h.run_steps(4);
        h.state_mut().plan_now();
        h.run_steps(3);
        assert_eq!(h.state().doc.shapes[0].params.letters, None);
        assert_eq!(h.state().design.trim_count(), cuts);
        // The text is a text still.
        assert!(h.state().doc.lettering(0).is_some_and(|t| t.text == "CAMP"));
    }

    #[test]
    fn a_block_hidden_whole_keeps_its_bar_in_the_sequence() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="a" x="5" y="5" width="10" height="10" fill="#c00000"/>
            <rect id="b" x="25" y="5" width="10" height="10" fill="#0000c0"/>
            <rect id="b2" x="25" y="20" width="10" height="10" fill="#0000c0"/>
            <rect id="c" x="45" y="5" width="10" height="10" fill="#00a000"/>
        </svg>"##;
        let mut s = Studio::with_file(None, None);
        s.set_document(zigzag::document::Document::from_svg(svg, "t", None).unwrap());
        s.replan();
        let at = |s: &Studio, n: &str| s.doc.object_names().iter().position(|m| m == n).unwrap();
        let (a, b, b2, c) = (at(&s, "a"), at(&s, "b"), at(&s, "b2"), at(&s, "c"));
        let runs = s.sequence_runs();
        assert_eq!(runs.len(), 3);
        // (Each row's end: the last of a block says the thread it changes
        // to; the last of all, that it's the end.)
        let made = s.planned_after();
        let uid = |i: usize| s.doc.shapes[i].uid;
        assert_eq!(made.change.get(&uid(a)), Some(&[0, 0, 0xc0]));
        assert_eq!(made.change.len(), 2);
        assert_eq!(made.end, Some(uid(c)));
        let mut blue = runs[1].members.clone();
        blue.sort();
        assert_eq!(blue, [b.min(b2), b.max(b2)]);
        s.dock_ui.sequence_listed =
            runs.iter().flat_map(|r| &r.members).map(|&i| s.doc.shapes[i].uid).collect();
        // The blue block hidden (its bar's eye): still a bar, where it was,
        // in its thread, with both under it; not sewn, so not numbered.
        // The blocks either side are the machine's first and second.
        for i in [b, b2] {
            s.doc.shapes[i].params.hide = Some(true);
        }
        s.replan();
        let runs = s.sequence_runs();
        assert_eq!(runs.len(), 3, "{:?}", runs.iter().map(|r| &r.members).collect::<Vec<_>>());
        assert_eq!(runs[0].members, [a]);
        assert_eq!(runs[1].members.len(), 2);
        assert_eq!((runs[1].at, runs[1].color), (None, None));
        assert_eq!(runs[1].hid, Some([0, 0, 0xc0]));
        // Not a thread to load, nor a block at the machine (the bar along
        // the bottom is of those).
        assert_eq!(s.design_threads().len(), 2);
        assert_eq!(s.design.blocks.len(), 2);
        // The same list while the plan of it is still on its way.
        let listed: Vec<usize> = runs.iter().flat_map(|r| r.members.clone()).collect();
        let unplanned = s.color_runs_hid(&listed);
        assert_eq!(unplanned.len(), 3);
        assert_eq!(unplanned[1].2, Some([0, 0, 0xc0]));
        assert_eq!((runs[2].members.clone(), runs[2].at), (vec![c], Some((2, 2))));
        // One of a block hidden: listed in its block still, no bar more.
        s.doc.shapes[b].params.hide = None;
        s.replan();
        let runs = s.sequence_runs();
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[1].members.len(), 2);
        assert_eq!(runs[1].at, Some((2, 2)));
    }

    #[test]
    fn the_sequence_menu_moves_by_color_and_by_selection() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="left" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="right" x="25" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="solo" x="45" y="5" width="15" height="15" fill="#00a000"/>
            <rect id="other" x="65" y="5" width="15" height="15" fill="#0000c0"/>
        </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.state_mut().set_document(doc);
        h.run_steps(4);
        h.get_by_label("Sequence tab").click();
        h.run_steps(3);
        let order = |h: &Harness<'_, Studio>| h.state().names.clone();
        let at = |h: &Harness<'_, Studio>, name: &str| {
            h.state().names.iter().position(|n| n == name).unwrap()
        };
        let menu = |h: &mut Harness<'_, Studio>, item: &str| {
            h.get_by_label("Sequence menu").click();
            h.run_steps(2);
            h.get_by_label(item).click();
            h.run_steps(4);
        };
        // Back 1 Color: before the block before it.
        let i = at(&h, "other");
        h.state_mut().set_selection(&[i]);
        h.run_steps(2);
        menu(&mut h, "Back 1 Color");
        assert_eq!(order(&h), ["left", "right", "other", "solo"]);
        // Forward 1 Color: after the block after it.
        let i = at(&h, "left");
        h.state_mut().set_selection(&[i]);
        h.run_steps(2);
        menu(&mut h, "Forward 1 Color");
        assert_eq!(order(&h), ["right", "other", "left", "solo"]);
        // Sequence by Selection: one after another as selected, where the
        // first of them sewn was.
        let (a, b) = (at(&h, "solo"), at(&h, "right"));
        h.state_mut().set_selection(&[a, b]);
        h.run_steps(2);
        menu(&mut h, "Sequence by Selection");
        assert_eq!(order(&h), ["solo", "right", "other", "left"]);

        // Collapse All: the color blocks alone; Expand All: their objects.
        menu(&mut h, "Collapse All");
        assert!(h.query_by_label("solo").is_none());
        menu(&mut h, "Expand All");
        assert!(h.query_by_label("solo").is_some());

        // A bar's swatch: the thread picker, for everything it sews.
        h.state_mut().set_selection(&[]);
        h.run_steps(2);
        assert!(h.state().picker.is_none());
        h.get_by_label("Thread of block 2").click();
        h.run_steps(3);
        assert!(h.state().picker.is_some());
        assert_eq!(h.state().sel_indices(), vec![at(&h, "right")]);
    }

    #[test]
    fn layers_in_sewing_order_list_and_drop_the_other_way_up() {
        use egui_kittest::kittest::NodeT;
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <g id="pair">
              <rect id="left" x="5" y="5" width="15" height="15" fill="#c00000"/>
              <rect id="right" x="25" y="5" width="15" height="15" fill="#00a000"/>
            </g>
            <rect id="solo" x="45" y="5" width="15" height="15" fill="#0000c0"/>
            <rect id="other" x="65" y="5" width="15" height="15" fill="#c0a000"/>
        </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        // (Layers in front, as this is about its list.)
        h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
        h.state_mut().set_document(doc);
        h.run_steps(4);
        let order = |h: &Harness<'_, Studio>| h.state().names.clone();
        let row = |h: &Harness<'_, Studio>, name: &str| {
            h.query_all_by_label(name)
                .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ListItem)
                .unwrap()
                .rect()
        };
        let drag = |h: &mut Harness<'_, Studio>, from: Pos2, to: Pos2| {
            h.hover_at(from);
            h.run_steps(1);
            h.drag_at(from);
            h.run_steps(1);
            for k in 1..=4 {
                h.hover_at(from + (to - from) * (k as f32 / 4.0));
                h.run_steps(1);
            }
            h.drop_at(to);
            h.run_steps(3);
        };
        // What's on top is at the top, until the panel's menu says
        // otherwise: then what's sewn first is.
        assert!(row(&h, "other").top() < row(&h, "solo").top());
        assert!(row(&h, "solo").top() < row(&h, "pair").top());
        h.get_by_label("Layers menu").click();
        h.run_steps(2);
        h.get_by_label("List in Sewing Order").click();
        h.run_steps(3);
        assert!(h.state().dock.layers_sewing_order);
        assert!(row(&h, "pair").top() < row(&h, "left").top());
        assert!(row(&h, "left").top() < row(&h, "right").top());
        assert!(row(&h, "right").top() < row(&h, "solo").top());
        assert!(row(&h, "solo").top() < row(&h, "other").top());
        assert_eq!(order(&h), ["left", "right", "solo", "other"]);

        // The top half of a row is before it now, the bottom half after,
        // and below them all is last.
        let (from, onto) = (row(&h, "other"), row(&h, "solo"));
        drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
        assert_eq!(order(&h), ["left", "right", "other", "solo"]);
        let (from, onto) = (row(&h, "other"), row(&h, "solo"));
        drag(&mut h, from.center(), onto.center() + Vec2::new(0.0, 6.0));
        assert_eq!(order(&h), ["left", "right", "solo", "other"]);
        let (from, last) = (row(&h, "solo"), row(&h, "other"));
        drag(&mut h, from.center(), last.center() + Vec2::new(0.0, 40.0));
        assert_eq!(order(&h), ["left", "right", "other", "solo"]);
        // A closed group: its top half is before all of it, its bottom
        // half after all of it.
        h.state_mut().layout.expanded.clear();
        h.run_steps(2);
        let (from, onto) = (row(&h, "solo"), row(&h, "pair"));
        drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
        assert_eq!(order(&h), ["solo", "left", "right", "other"]);
        let (from, onto) = (row(&h, "solo"), row(&h, "pair"));
        drag(&mut h, from.center(), onto.center() + Vec2::new(0.0, 6.0));
        assert_eq!(order(&h), ["left", "right", "solo", "other"]);

        // The arrows under the list move the row the way they point.
        h.state_mut().set_selection(&[2]);
        h.run_steps(2);
        h.get_by_label("Sew earlier").click();
        h.run_steps(3);
        assert_eq!(order(&h), ["left", "solo", "right", "other"]);
        let (up, down) = (
            h.get_by_label("Sew earlier").rect(),
            h.get_by_label("Sew later").rect(),
        );
        assert!(up.left() < down.left(), "up arrow first: earlier");
        h.state_mut().dock.layers_sewing_order = false;
        h.run_steps(2);
        let (up, down) = (
            h.get_by_label("Sew later").rect(),
            h.get_by_label("Sew earlier").rect(),
        );
        assert!(up.left() < down.left(), "up arrow first: later");
        h.get_by_label("Sew later").click();
        h.run_steps(3);
        assert_eq!(order(&h), ["left", "right", "solo", "other"]);
    }

    #[test]
    fn a_group_with_other_layers_between_its_own_is_listed_in_runs_each_its_own_part() {
        let rect = |id: &str, x: u32| {
            format!(r##"<rect id="{id}" x="{x}" y="5" width="10" height="10" fill="#c00000"/>"##)
        };
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40"><g id="set">{}{}{}{}</g>{}</svg>"##,
            rect("a", 5),
            rect("b", 20),
            rect("c", 35),
            rect("d", 50),
            rect("e", 65),
        );
        let mut s = Studio::with_file(None, None);
        s.set_document(zigzag::document::Document::from_svg(&svg, "t", None).unwrap());
        s.layout.expanded.clear();
        let rows = |s: &Studio| -> Vec<(usize, usize)> {
            s.object_rows()
                .iter()
                .map(|r| match r {
                    ObjRow::Group { members, part, .. } => (part.len(), members.len()),
                    ObjRow::Item { .. } | ObjRow::Letter { .. } => (0, 0),
                })
                .collect()
        };
        // Together: one row, all of it. (The layer beside it is on top.)
        assert_eq!(rows(&s), [(0, 0), (4, 4)]);
        // The other layer sewn between its second and third: a row for
        // each run, saying how much of the group it is.
        s.doc.shapes[2..].rotate_right(1);
        assert_eq!(rows(&s), [(2, 4), (0, 0), (2, 4)]);
        let listed: Vec<Vec<usize>> = s
            .object_rows()
            .into_iter()
            .filter_map(|r| match r {
                ObjRow::Group { part, .. } => Some(part),
                ObjRow::Item { .. } | ObjRow::Letter { .. } => None,
            })
            .collect();
        assert_eq!(listed, [vec![4, 3], vec![1, 0]]);
        // A click on the canvas selects the run its object is in, as the
        // list shows it (⌘-click, the one object).
        let mut clicked = |i: usize, direct: bool| {
            s.click_select(i, false, direct);
            let mut sel = s.sel_indices();
            sel.sort();
            sel
        };
        assert_eq!(clicked(0, false), [0, 1]);
        assert_eq!(clicked(4, false), [3, 4]);
        assert_eq!(clicked(4, true), [4]);
        assert_eq!(clicked(2, false), [2], "the layer between, alone");
        s.set_selection(&[]);
        // And the rows say so.
        let mut h = Harness::builder()
            .with_size(Vec2::new(300.0, 400.0))
            .build_ui_state(|ui, s: &mut Studio| s.objects_body(ui, false), s);
        h.run_steps(3);
        assert_eq!(h.state().dock_ui.thumbs.len(), 3, "a picture for each row");
        // A click on a run's row selects that run, not the rest of the
        // group listed elsewhere.
        h.query_all_by_label("set").next().unwrap().click();
        h.run_steps(3);
        let mut picked = h.state().sel_indices();
        picked.sort();
        assert_eq!(picked, [3, 4]);
        // And a run opens and shuts on its own: the other stays as it was.
        let open = |h: &Harness<'_, Studio>| -> Vec<bool> {
            h.state()
                .object_rows()
                .iter()
                .filter_map(|r| match r {
                    ObjRow::Group { open, .. } => Some(*open),
                    ObjRow::Item { .. } | ObjRow::Letter { .. } => None,
                })
                .collect()
        };
        assert_eq!(open(&h), [false, false]);
        h.state_mut().toggle_run("set", 4);
        assert_eq!(open(&h), [true, false]);
        assert_eq!(h.state().object_rows().len(), 5, "two rows more");
        // And stays open as its layers are sewn in another order (it's the
        // run that's open, whichever of them is first).
        h.state_mut().doc.shapes.swap(3, 4);
        assert_eq!(open(&h), [true, false]);
        h.state_mut().doc.shapes.swap(3, 4);
        // (Open as a whole, as an entered group is: shutting one run
        // leaves the other open.)
        h.state_mut().layout.expanded.clear();
        h.state_mut().layout.expanded.insert("set".into());
        assert_eq!(open(&h), [true, true]);
        h.state_mut().toggle_run("set", 0);
        assert_eq!(open(&h), [true, false]);
    }

    #[test]
    fn layers_go_into_groups_and_out_of_them_and_groups_are_made_and_merged() {
        use crate::commands::Action;
        let rect = |id: &str, x: u32| {
            format!(r##"<rect id="{id}" x="{x}" y="5" width="10" height="10" fill="#c00000"/>"##)
        };
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40"><g id="set">{}{}</g><g id="pair" transform="translate(0 12)">{}{}</g>{}</svg>"##,
            rect("a", 5),
            rect("b", 20),
            rect("c", 35),
            rect("d", 50),
            rect("e", 65),
        );
        let mut s = Studio::with_file(None, None);
        s.set_document(zigzag::document::Document::from_svg(&svg, "t", None).unwrap());
        // (By the first word of its id: the rest is its place in the order.)
        let word = |x: &zigzag::svg::Shape| x.id.split('_').next().unwrap_or("").to_string();
        let at = |s: &Studio, id: &str| s.doc.shapes.iter().position(|x| word(x) == id).unwrap();
        let group = |s: &Studio, id: &str| s.shown_group(at(s, id));
        let order = |s: &Studio| -> String { s.doc.shapes.iter().map(word).collect() };
        let place = |s: &Studio, id: &str| {
            let b = crate::app::shape_bounds(&s.doc.shapes[at(s, id)]);
            ((b.min.x * 10.0).round(), (b.min.y * 10.0).round())
        };
        let places = |s: &Studio| ["a", "b", "c", "d", "e"].map(|id| place(s, id));
        let was = places(&s);
        assert_eq!(order(&s), "abcde");
        // A layer dropped among a group's: in the group, sewn there.
        let undo = s.undo.len();
        assert!(s.drop_layers(&[at(&s, "e")], at(&s, "b"), Some("set")));
        assert_eq!(group(&s, "e").as_deref(), Some("set"));
        assert_eq!((order(&s).as_str(), s.undo.len()), ("aebcd", undo + 1));
        assert_eq!(places(&s), was, "where it was on the cloth");
        // And dropped out at the end: in no group.
        assert!(s.drop_layers(&[at(&s, "e")], 5, None));
        assert_eq!((group(&s, "e"), order(&s).as_str()), (None, "abcde"));
        // A group's layers dropped into another: the two are one, and the
        // one they left is gone (they were turned in it: here as before).
        let pair = [at(&s, "c"), at(&s, "d")];
        assert!(s.drop_layers(&pair, at(&s, "b") + 1, Some("set")));
        for id in ["a", "b", "c", "d"] {
            assert_eq!(group(&s, id).as_deref(), Some("set"), "{id}");
        }
        assert!(!s.doc.to_svg().unwrap().contains("id=\"pair\""));
        assert_eq!(places(&s), was);
        // Ungroup: the selected ones, out.
        s.set_selection(&[at(&s, "c"), at(&s, "d")]);
        assert!(s.action_enabled(Action::Ungroup));
        s.run_action(Action::Ungroup);
        assert_eq!((group(&s, "c"), group(&s, "d")), (None, None));
        assert_eq!(group(&s, "a").as_deref(), Some("set"));
        assert!(!s.action_enabled(Action::Ungroup), "they're in none now");
        // Group: a new one of the selection, sewn together where the last is.
        s.set_selection(&[at(&s, "a"), at(&s, "d")]);
        assert!(s.action_enabled(Action::Group));
        s.run_action(Action::Group);
        let made = group(&s, "d").expect("a group");
        // (At the top, as one of them was: the other leaves its group.)
        assert_eq!(s.doc.shapes[at(&s, "a")].groups, [made.clone()]);
        assert_eq!(order(&s), "bcade");
        assert_eq!(places(&s), was);
        let mut picked = s.sel_indices();
        picked.sort();
        assert_eq!(picked, [at(&s, "a"), at(&s, "d")], "the group, selected");
        // Each of those was one step, undone one at a time.
        s.apply_history(crate::app::History::Undo);
        assert_eq!(group(&s, "d"), None);
        s.apply_history(crate::app::History::Undo);
        assert_eq!(group(&s, "d").as_deref(), Some("set"));
        // And it comes back from the file as it is.
        let again =
            zigzag::document::Document::from_svg(&s.doc.to_svg().unwrap(), "t", None).unwrap();
        assert_eq!(
            again.shapes.iter().map(|x| x.groups.clone()).collect::<Vec<_>>(),
            s.doc.shapes.iter().map(|x| x.groups.clone()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_layer_dragged_onto_a_groups_row_goes_into_it_and_beside_one_in_no_group_comes_out() {
        let rect = |id: &str, x: u32| {
            format!(r##"<rect id="{id}" x="{x}" y="5" width="10" height="10" fill="#c00000"/>"##)
        };
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40"><g id="set">{}{}</g>{}{}</svg>"##,
            rect("a", 5),
            rect("b", 20),
            rect("e", 65),
            rect("f", 80),
        );
        let mut s = Studio::with_file(None, None);
        s.set_document(zigzag::document::Document::from_svg(&svg, "t", None).unwrap());
        s.layout.expanded.clear();
        // (The rows' names, kept as the frame would keep them.)
        let mut h = Harness::builder()
            .with_size(Vec2::new(300.0, 400.0))
            .build_ui_state(
                |ui, s: &mut Studio| {
                    s.names = s.doc.object_names();
                    s.objects_body(ui, false)
                },
                s,
            );
        h.run_steps(3);
        let at = |h: &Harness<'_, Studio>, id: &str| {
            h.state()
                .doc
                .shapes
                .iter()
                .position(|x| x.id.split('_').next() == Some(id))
                .unwrap()
        };
        // Onto the middle of the shut group's row: into it.
        let (from, onto) = (h.get_by_label("e").rect(), h.get_by_label("set").rect());
        drag(&mut h, from.center(), onto.center());
        assert_eq!(h.state().shown_group(at(&h, "e")).as_deref(), Some("set"));
        assert_eq!(h.state().group_members("set").len(), 3);
        assert!(h.query_by_label("e").is_none(), "in the group, which is shut");
        // Open, and one of its layers dragged up beside the layer above
        // it, which is in no group: out of it.
        h.state_mut().toggle_run("set", 0);
        h.run_steps(3);
        let (from, beside) = (h.get_by_label("b").rect(), h.get_by_label("f").rect());
        drag(&mut h, from.center(), beside.center() - Vec2::new(0.0, 8.0));
        assert_eq!(h.state().shown_group(at(&h, "b")), None);
        assert_eq!(h.state().group_members("set").len(), 2);
    }

    #[test]
    fn a_documents_only_group_starts_open() {
        let open = |body: &str| {
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">{body}</svg>"##
            );
            let mut s = Studio::with_file(None, None);
            s.set_document(zigzag::document::Document::from_svg(&svg, "t", None).unwrap());
            let mut open: Vec<String> = s.layout.expanded.iter().cloned().collect();
            open.sort();
            open
        };
        let rect = |id: &str, x: u32| {
            format!(r##"<rect id="{id}" x="{x}" y="5" width="10" height="10" fill="#c00000"/>"##)
        };
        let (a, b, c, d) = (rect("a", 5), rect("b", 20), rect("c", 35), rect("d", 50));
        // The whole design in one group, or one group with layers beside it.
        assert_eq!(open(&format!(r#"<g id="all">{a}{b}{c}</g>"#)), ["all"]);
        assert_eq!(open(&format!(r#"<g id="pair">{a}{b}</g>{c}"#)), ["pair"]);
        // Nothing in it but another group: that one too, and no further
        // once there's a choice.
        assert_eq!(
            open(&format!(
                r#"<g id="outer"><g id="inner"><g id="p">{a}{b}</g><g id="q">{c}{d}</g></g></g>"#
            )),
            ["inner", "outer"]
        );
        // Two groups, or none: as they were, closed.
        assert!(open(&format!(r#"<g id="one">{a}{b}</g><g id="two">{c}{d}</g>"#)).is_empty());
        assert!(open(&format!("{a}{b}")).is_empty());
        // The next document doesn't keep the last one's open groups.
        let mut s = Studio::with_file(None, None);
        s.layout.expanded.insert("stale".into());
        s.set_document(zigzag::document::Document::empty());
        assert!(s.layout.expanded.is_empty());
    }

    #[test]
    fn moving_layers_keeps_their_own_order() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="a" x="5" y="5" width="10" height="10" fill="#c00000"/>
            <rect id="b" x="20" y="5" width="10" height="10" fill="#00a000"/>
            <rect id="c" x="35" y="5" width="10" height="10" fill="#0000c0"/>
            <rect id="d" x="50" y="5" width="10" height="10" fill="#c0a000"/>
            <rect id="e" x="65" y="5" width="10" height="10" fill="#00a0c0"/>
        </svg>"##;
        let mut s = Studio::with_file(None, None);
        s.set_document(zigzag::document::Document::from_svg(svg, "t", None).unwrap());
        s.replan();
        let order = |s: &Studio| {
            s.doc
                .shapes
                .iter()
                .map(|x| x.id.clone())
                .collect::<Vec<_>>()
        };
        assert!(s.move_layers(&[3, 1], 0));
        assert_eq!(order(&s), ["b", "d", "a", "c", "e"]);
        assert!(s.move_layers(&[0, 1], 5));
        assert_eq!(order(&s), ["a", "c", "e", "b", "d"]);
        assert!(s.move_layers(&[0, 4], 2));
        assert_eq!(order(&s), ["c", "a", "d", "e", "b"]);
        // Where they are already (before themselves, or just after).
        assert!(!s.move_layers(&[1, 2], 1));
        assert!(!s.move_layers(&[1, 2], 3));
        assert!(!s.move_layers(&[], 0));
        assert!(!s.move_layers(&[9], 0));
        assert_eq!(s.undo.len(), 3);
    }

    #[test]
    fn a_line_shows_every_stitch_type_with_the_ones_for_areas_dimmed() {
        use crate::widgets::{ALL_KINDS, allowed_kinds, kind_name};
        use egui_kittest::kittest::NodeT;
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="30mm" viewBox="0 0 60 30">
            <path id="edge" d="M5 25 L55 25" fill="none" stroke="#203040" stroke-width="2"/>
            <rect id="patch" x="5" y="5" width="20" height="12" fill="#c00000"/>
        </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.state_mut().set_document(doc);
        h.run_steps(4);
        let line = (0..2)
            .find(|&i| allowed_kinds(&h.state().doc.shapes[i]).len() < ALL_KINDS.len())
            .unwrap();
        let tiles = |h: &Harness<'_, Studio>| -> Vec<(&'static str, bool)> {
            ALL_KINDS
                .iter()
                .map(|&k| {
                    let name = kind_name(k);
                    let on = h
                        .query_all_by_label(name)
                        .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
                        .any(|n| !n.accesskit_node().is_disabled());
                    (name, on)
                })
                .collect()
        };
        // The line: all of them are there, and those that cover an area
        // can't be chosen.
        h.state_mut().select_index(Some(line));
        h.run_steps(4);
        let on: Vec<&str> = tiles(&h).iter().filter(|t| t.1).map(|t| t.0).collect();
        assert_eq!(on, ["Satin", "Run", "Blanket", "Manual"]);
        // (Off has no tile: see the next test.)
        for k in ALL_KINDS.into_iter().filter(|&k| k != Kind::Skip) {
            assert!(
                h.query_all_by_label(kind_name(k))
                    .any(|n| n.accesskit_node().role() == egui::accesskit::Role::Button),
                "{} has a tile",
                kind_name(k)
            );
        }
        let was = h.state().doc.shapes[line].params.kind;
        let fill = h
            .query_all_by_label("Fill")
            .find(|n| n.accesskit_node().is_disabled())
            .unwrap()
            .rect()
            .center();
        h.hover_at(fill);
        h.run_steps(1);
        h.drag_at(fill);
        h.run_steps(1);
        h.drop_at(fill);
        h.run_steps(3);
        assert_eq!(h.state().doc.shapes[line].params.kind, was);
        // The filled shape: every one can be.
        h.state_mut().select_index(Some(1 - line));
        h.run_steps(4);
        assert!(tiles(&h).iter().filter(|t| t.0 != "Off").all(|t| t.1));
    }

    /// The stitch type in use, clicked again, turns its stitching off (there's
    /// no Off tile); another turns it on again.
    #[test]
    fn clicking_the_stitch_type_in_use_turns_it_off() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="30mm" viewBox="0 0 60 30">
            <rect id="patch" x="5" y="5" width="20" height="12" fill="#c00000"/>
        </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
        h.state_mut().set_document(doc);
        h.state_mut().select_index(Some(0));
        h.run_steps(4);
        let kind = |h: &Harness<'_, Studio>| h.state().doc.shapes[0].params.kind.unwrap_or(Kind::Fill);
        assert_eq!(kind(&h), Kind::Fill);
        let click = |h: &Harness<'_, Studio>, l: &str| {
            use egui_kittest::kittest::NodeT;
            h.query_all_by_label(l)
                .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
                .unwrap()
                .click();
        };
        click(&h, "Fill");
        h.run_steps(3);
        assert_eq!(kind(&h), Kind::Skip, "off");
        assert!(h.query_by_label_contains("Off: not stitched").is_some());
        click(&h, "Satin");
        h.run_steps(3);
        assert_eq!(kind(&h), Kind::Satin, "on again");
    }

    #[test]
    fn a_double_click_on_a_layers_name_renames_it_and_nothing_less_does() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="30mm" viewBox="0 0 60 30">
            <rect id="patch" x="5" y="5" width="20" height="20" fill="#203040"/>
            <rect id="stripe_satin" x="30" y="5" width="20" height="3" fill="#c00000"/>
        </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        // (Frames a sixtieth of a second apart, so two clicks can be a
        // double-click or not by how many frames lie between them.)
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 900.0))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        // (Layers in front, as this is about its list.)
        h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
        h.state_mut().set_document(doc);
        h.run_steps(4);
        // Longer than a double-click takes.
        const A_WHILE: usize = 45;
        // Where a row's name is, and where its thread dot is.
        let row = |h: &Harness<'_, Studio>, name: &str| h.get_by_label(name).rect();
        // (Past the eye and lock columns at the row's left.)
        let on_name = |r: Rect| Pos2::new(r.left() + GUTTER + 70.0, r.center().y);
        let on_dot = |r: Rect| Pos2::new(r.left() + GUTTER + 29.0, r.center().y);
        let click = |h: &mut Harness<'_, Studio>, at: Pos2, times: usize| {
            h.hover_at(at);
            h.run_steps(1);
            for _ in 0..times {
                h.drag_at(at);
                h.run_steps(1);
                h.drop_at(at);
                h.run_steps(1);
            }
            h.run_steps(3);
        };
        let patch = on_name(row(&h, "patch"));
        // One click selects. So does another, a while later: clicking a
        // selected layer again is not asking to rename it.
        click(&mut h, patch, 1);
        assert_eq!(h.state().sel_index(), Some(0));
        assert!(h.state().renaming.is_none());
        h.run_steps(A_WHILE);
        click(&mut h, patch, 1);
        assert!(h.state().renaming.is_none(), "a slow second click");
        h.run_steps(A_WHILE);
        // Nor is a double-click off the name (on the thread dot).
        let dot = on_dot(row(&h, "patch"));
        click(&mut h, dot, 2);
        assert!(h.state().renaming.is_none(), "a double-click on the dot");
        h.run_steps(A_WHILE);
        assert!(h.query_by_label("Layer name").is_none());
        // A double-click on the name: a field, with the name in it.
        click(&mut h, patch, 2);
        assert_eq!(
            h.state().renaming.as_ref().map(|r| (r.0, r.1.as_str())),
            Some((h.state().doc.shapes[0].uid, "patch"))
        );
        assert!(h.query_by_label("Layer name").is_some());
        // Typing replaces it (it was selected); Enter keeps the new name.
        h.get_by_label("Layer name").type_text("Front Patch");
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert!(h.state().renaming.is_none());
        assert_eq!(h.state().names[0], "Front Patch");
        assert!(h.state().modified);
        assert!(h.query_by_label("Front Patch").is_some());
        assert!(h.state().doc.to_svg().unwrap().contains("id=\"Front_Patch"));
        // One undo step.
        assert!(h.state_mut().apply_history(crate::app::History::Undo));
        h.state_mut().replan();
        h.run_steps(3);
        assert_eq!(h.state().names[0], "patch");
        // Escape leaves the name alone; so does a name that's a stitch
        // setting, with a word about why.
        h.run_steps(A_WHILE);
        let stripe = on_name(row(&h, "stripe"));
        click(&mut h, stripe, 2);
        assert!(h.state().renaming.is_some());
        h.get_by_label("Layer name").type_text("Never Mind");
        h.run_steps(2);
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        assert!(h.state().renaming.is_none());
        assert_eq!(h.state().names[1], "stripe");
        h.run_steps(A_WHILE);
        click(&mut h, stripe, 2);
        h.get_by_label("Layer name").type_text("fill");
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert_eq!(h.state().names[1], "stripe");
        assert_eq!(h.state().doc.shapes[1].params.kind, Some(Kind::Satin));
        assert!(
            h.state().status.contains("stitch setting"),
            "{}",
            h.state().status
        );
    }

    /// A fill's Angle bar is as long as the others under it, its tool's
    /// button past the value, in the panel and to be clicked: as narrow as
    /// it goes, at its widest value, and with the panel no wider for it.
    #[test]
    fn the_angle_bar_is_as_long_as_the_others() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::{NodeT, Queryable};
        for narrower in [0.0, 25.0, 35.0, 60.0, 90.0, 150.0] {
            let mut h = compact_harness(PanelId::Stitch, three_squares());
            h.state_mut().prefs.compact = false;
            h.state_mut().doc.shapes[0].params.angle = Some(-90.0);
            h.state_mut().set_selection(&[0]);
            h.run_steps(10);
            if narrower > 0.0 {
                let edge = Pos2::new(h.state().canvas_rect.max.x + 1.0, 400.0);
                drag(&mut h, edge, edge + Vec2::new(narrower, 0.0));
                h.run_steps(10);
            }
            let dock = h.state().canvas_rect.max.x;
            let bar = |h: &Harness<'_, Studio>, name: &str| {
                h.query_all_by_label(name)
                    .filter(|n| n.accesskit_node().role() == Role::Slider)
                    .map(|n| n.rect())
                    .find(|r| r.left() > dock)
                    .unwrap_or_else(|| panic!("no {name}"))
            };
            let (angle, spacing) = (bar(&h, "Angle"), bar(&h, "Spacing"));
            assert!((angle.width() - spacing.width()).abs() < 1.0, "{angle:?} {spacing:?}");
            assert!((angle.left() - spacing.left()).abs() < 1.0);
            let value = h
                .query_all_by_role(Role::SpinButton)
                .map(|n| n.rect())
                .find(|r| (r.center().y - angle.center().y).abs() < 3.0 && r.left() > angle.right())
                .expect("its value");
            let button = h
                .get_by_role_and_label(Role::Button, "Drag across the shape to set the angle (G)")
                .rect();
            // (Its icon is its middle; round it, it's only to click.)
            let icon = button.shrink(button.width() * 0.22);
            assert!(icon.left() > value.right() + 4.0, "{narrower}: {value:?} {icon:?}");
            assert!(icon.left() - value.right() < 16.0, "by it: {narrower}: {value:?} {icon:?}");
            // (No more than a little into the panel's margin, 12 wide.)
            assert!(icon.right() <= 952.0, "{narrower}: {icon:?}");
            assert_eq!(h.state().canvas_rect.max.x, dock);
            let c = icon.center();
            h.hover_at(c);
            h.run_steps(2);
            h.drag_at(c);
            h.run_steps(1);
            h.drop_at(c);
            h.run_steps(4);
            assert_eq!(h.state().tool, Tool::Angle, "{narrower}");
        }
    }

    /// What a check says, where it's long, is what it's about till it's
    /// clicked for the rest; what's short is all there.
    #[test]
    fn a_long_issue_is_brief_till_its_clicked() {
        let long = "Needle holes bunched in 1 spot: 8 or more fall within 0.2 mm of each other (up to 8, at -0.7, -16.3 mm). That many in one place can cut the cloth or break the thread. Short stitches (on a satin's tight curves) and a wider tip spread them.";
        let name = "Needle holes bunched in 1 spot";
        for w in [170.0, 300.0] {
            let mut h = Harness::builder()
                .with_size(Vec2::new(w, 400.0))
                .build_ui_state(
                    |ui, message: &mut String| {
                        let c = pal_ui(ui).secondary;
                        theme::callout_brief(ui, "issue", c, Icon::Info, message);
                    },
                    long.to_string(),
                );
            h.run_steps(3);
            let brief = h.get_by_label(name).rect();
            assert!(brief.height() < 50.0, "{w}: {brief:?}");
            h.get_by_label(name).click();
            h.run_steps(3);
            let all = h.get_by_label(long).rect();
            assert!(all.height() > brief.height() + 30.0, "{w}: {brief:?} {all:?}");
            assert!(all.max.x <= w && all.max.y <= 400.0, "{w}: {all:?}");
            assert!(h.query_by_label(name).is_none());
            h.get_by_label(long).click();
            h.run_steps(3);
            assert_eq!(h.get_by_label(name).rect(), brief);
            // Short: nothing to click.
            *h.state_mut() = "Too small to fill.".into();
            h.run_steps(3);
            assert!(h.query_by_role(egui::accesskit::Role::Button).is_none());
        }
    }

    /// Opening More moves nothing: a changed setting that's above it stays
    /// there, the others are below, and one that's changed there stays
    /// there till it's shut. Another object's are placed afresh.
    #[test]
    fn more_leaves_changed_rows_where_they_are() {
        use egui_kittest::kittest::NodeT;
        struct Form {
            open: bool,
            of: usize,
            early: bool,
            values: [bool; 3],
        }
        let mut h = Harness::builder()
            .with_size(Vec2::new(400.0, 400.0))
            .build_ui_state(
                |ui, s: &mut Form| {
                    let how = Advanced::Folded { open: s.open };
                    let (early, values) = (s.early, s.values);
                    let mut rows = |fm: &mut theme::Form| {
                        if fm.basic() {
                            fm.row("Always", |_, _| {});
                        }
                        // (One that comes and goes before the others.)
                        if early && fm.advanced(false) {
                            fm.row("Early", |_, _| {});
                        }
                        if fm.advanced(values[0]) {
                            fm.row("One", |_, _| {});
                        }
                        if fm.advanced(values[1]) {
                            fm.row("Two", |_, _| {});
                        }
                        if fm.advanced(values[2]) {
                            fm.row("Three", |_, _| {});
                        }
                    };
                    let left_out = theme::basic_form(ui, "t", s.of, how, &mut rows);
                    ui.label("between");
                    if s.open && left_out > 0 {
                        theme::advanced_form(ui, "t", &mut rows);
                    }
                },
                Form { open: false, of: 1, early: false, values: [false, true, false] },
            );
        // Those above the line between them, and those below.
        let placed = |h: &mut Harness<'_, Form>| {
            h.run_steps(3);
            let y = |name: &str| {
                let all: Vec<f32> = h
                    .query_all_by_role(egui::accesskit::Role::Label)
                    .filter(|n| n.accesskit_node().value().as_deref() == Some(name))
                    .map(|n| n.rect().center().y)
                    .collect();
                assert!(all.len() <= 1, "{name} is there twice");
                all.first().copied()
            };
            let line = y("between").unwrap();
            let side = |above: bool| {
                ["One", "Two", "Three"]
                    .into_iter()
                    .filter(|n| y(n).is_some_and(|at| (at < line) == above))
                    .collect::<Vec<_>>()
            };
            (side(true), side(false))
        };
        assert_eq!(placed(&mut h), (vec!["Two"], vec![]));
        h.state_mut().open = true;
        let opened = (vec!["Two"], vec!["One", "Three"]);
        assert_eq!(placed(&mut h), opened, "it stays above");
        // Changed, put back, and with another row come before them all.
        h.state_mut().values = [true, false, false];
        assert_eq!(placed(&mut h), opened);
        h.state_mut().early = true;
        assert_eq!(placed(&mut h), opened);
        h.state_mut().open = false;
        assert_eq!(placed(&mut h), (vec!["One"], vec![]), "shut, what's changed");
        h.state_mut().open = true;
        assert_eq!(placed(&mut h), (vec!["One"], vec!["Two", "Three"]));
        // Another object, with More open still: its own.
        h.state_mut().of = 2;
        h.state_mut().values = [false, true, true];
        assert_eq!(placed(&mut h), (vec!["Two", "Three"], vec!["One"]));
        h.state_mut().values = [true, true, true];
        assert_eq!(placed(&mut h), (vec!["Two", "Three"], vec!["One"]));
    }

    /// As above, in the Lettering panel: the tracking that's been changed
    /// stays where it is as More's clicked.
    #[test]
    fn changed_tracking_stays_put_as_more_opens() {
        use egui_kittest::kittest::NodeT;
        let mut h = compact_harness(PanelId::Lettering, zigzag::document::Document::empty());
        let spec = zigzag::document::TextSpec {
            text: "HI".into(),
            spacing_mm: 0.6,
            ..Default::default()
        };
        let i = h.state_mut().add_lettering(&spec, (0.0, 0.0)).unwrap();
        h.state_mut().set_selection(&[i]);
        h.run_steps(10);
        let y = |h: &Harness<'_, Studio>, name: &str| {
            h.query_all_by_role(egui::accesskit::Role::Label)
                .filter(|n| n.accesskit_node().value().as_deref() == Some(name))
                .map(|n| n.rect().center().y)
                .collect::<Vec<_>>()
        };
        let was = y(&h, "Tracking");
        assert_eq!((was.len(), y(&h, "Kern").len()), (1, 0));
        h.get_by_label("More").click();
        h.run_steps(8);
        assert_eq!(y(&h, "Tracking"), was);
        assert!(y(&h, "Kern")[0] > was[0] && y(&h, "Align")[0] > was[0]);
        let kern = y(&h, "Kern");
        // Kern stays put too, as its pair's there to set and not.
        h.state_mut().edit_text_at(i, zigzag::geom::P::default());
        h.run_steps(6);
        assert_eq!((y(&h, "Tracking"), y(&h, "Kern")), (was.clone(), kern));
        h.state_mut().finish_typing();
        h.run_steps(6);
        h.get_by_label("Less").click();
        h.run_steps(8);
        assert_eq!((y(&h, "Tracking"), y(&h, "Kern").len()), (was, 0));
    }

    #[test]
    fn a_changed_row_stays_while_its_dragged_back_to_what_it_was() {
        // Basic, a setting that's been changed: its row shows. Dragged to
        // the value it had (a lean back to 0), the row stays under the
        // pointer until it's let go, and then goes.
        let mut h = Harness::builder()
            .with_size(Vec2::new(400.0, 200.0))
            .build_ui_state(
                |ui, v: &mut f64| {
                    theme::form_for(ui, "t", false, |fm| {
                        if fm.advanced(*v != 0.0) {
                            fm.row("Lean", |ui, lid| {
                                ui.add(egui::DragValue::new(v)).labelled_by(lid);
                            });
                        }
                    });
                },
                4.0,
            );
        h.run_steps(2);
        assert!(h.query_by_label("Lean").is_some());
        let at = h
            .query_all_by_role(egui::accesskit::Role::SpinButton)
            .next()
            .expect("its value")
            .rect()
            .center();
        h.hover_at(at);
        h.run_steps(1);
        h.drag_at(at);
        h.run_steps(2);
        *h.state_mut() = 0.0;
        h.run_steps(3);
        assert!(h.query_by_label("Lean").is_some(), "still in hand");
        h.drop_at(at);
        h.run_steps(3);
        assert!(h.query_by_label("Lean").is_none(), "let go: back to Basic");
    }

    #[test]
    fn basic_shows_what_most_designs_need_and_whatever_was_changed() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
              <path id="H_satin" fill="#123456" d="M10 10 L13 10 L13 19 L27 19 L27 10 L30 10 L30 30 L27 30 L27 21 L13 21 L13 30 L10 30 Z"/>
            </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        assert!(h.state().prefs.advanced, "every setting to begin with");
        h.state_mut().prefs.advanced = false;
        h.state_mut().set_document(doc);
        h.run_steps(3);
        h.state_mut().set_selection(&[0]);
        h.run_steps(3);
        let advanced = [
            "Pull comp.",
            "Lean",
            "Corners",
            "Short stitches",
            "Auto split",
            "Before",
            "After",
            "Remove overlaps",
        ];
        assert!(h.query_by_label("Density").is_some());
        for name in advanced {
            assert!(h.query_by_label(name).is_none(), "{name} is advanced");
        }
        // Changed out of sight (by an agent, say): it shows, though Basic.
        h.state_mut().doc.shapes[0].params.lean = Some(4.0);
        h.run_steps(3);
        assert!(h.query_by_label("Lean").is_some());
        assert!(h.query_by_label("Pull comp.").is_none());
        // Each panel's More has its own: the Stitch and the Document
        // panels', here.
        assert_eq!(h.query_all_by_label("More").count(), 2);
        h.state_mut().prefs.set_fold("more-stitch", true);
        h.run_steps(3);
        assert!(h.query_by_label("Pull comp.").is_some() && h.query_by_label("Before").is_some());
        assert_eq!(h.query_all_by_label("Lean").count(), 1, "once, with the rest");
        assert!(h.query_by_label("Remove overlaps").is_none(), "the Document panel's own");
        assert!(h.query_by_label("Less").is_some() && h.query_by_label("More").is_some());
        h.state_mut().prefs.set_fold("more-stitch", false);
        // Advanced: everything, with nothing more to show.
        h.state_mut().prefs.advanced = true;
        h.run_steps(3);
        assert!(h.query_by_label("More").is_none());
        for name in advanced {
            assert!(h.query_by_label(name).is_some(), "{name} shows in Advanced");
        }
    }

    #[test]
    fn the_unit_is_remembered() {
        let f = std::env::temp_dir().join(format!("tl-units-{}.json", std::process::id()));
        let mut d = DockState::load_from(Some(f.clone()));
        assert_eq!(d.units, crate::units::Unit::Mm, "millimetres to start");
        d.units = crate::units::Unit::In;
        d.save();
        assert_eq!(
            DockState::load_from(Some(f.clone())).units,
            crate::units::Unit::In
        );
        d.reset_layout();
        assert_eq!(d.units, crate::units::Unit::In, "Reset Panels keeps it");
        let _ = std::fs::remove_file(f);
    }

    #[test]
    fn stitch_types_show_as_icons() {
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1500.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.run_steps(2);
        let blurb = kind_blurb(Kind::Satin);
        assert!(h.query_by_label(blurb).is_none(), "icons only");
        h.get_by_label("Satin"); // the icon, named for screen readers
        assert!(h.query_by_label_contains("Tip: name layers").is_none());
        assert!(h.query_by_label_contains("Select an object").is_none());
        // Panel menus no longer offer descriptions.
        h.get_by_label("Transform menu").click();
        h.run_steps(2);
        assert!(h.query_by_label("Show Descriptions").is_none());
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        // The menu also hides the panel.
        h.get_by_label("Threads menu").click();
        h.run_steps(2);
        h.get_by_label("Hide Panel").click();
        h.run_steps(2);
        assert!(!h.state().dock.visible(PanelId::Threads));
    }

    /// A small window in the Compact layout, with only `panel` showing.
    fn compact_harness(panel: PanelId, doc: zigzag::document::Document) -> Harness<'static, Studio> {
        let mut s = Studio::with_file(None, None);
        s.prefs.compact = true;
        s.prefs.advanced = true;
        for p in ALL {
            s.dock.hidden[p.index()] = p != panel;
            s.dock.tab_of[p.index()] = None;
        }
        let mut h = Harness::builder()
            .with_size(Vec2::new(968.0, 900.0))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.state_mut().set_document(doc);
        h.run_steps(20);
        h
    }

    fn three_squares() -> zigzag::document::Document {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="two" x="25" y="5" width="15" height="15" fill="#00a000"/>
            <rect id="three" x="45" y="5" width="15" height="15" fill="#0000c0"/>
        </svg>"##;
        zigzag::document::Document::from_svg(svg, "t", None).unwrap()
    }

    /// [`three_squares`], all in one thread.
    fn three_red_squares() -> zigzag::document::Document {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="two" x="25" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="three" x="45" y="5" width="15" height="15" fill="#c00000"/>
        </svg>"##;
        zigzag::document::Document::from_svg(svg, "t", None).unwrap()
    }

    /// Where a thread ends, at a change of thread or the design's end, a
    /// cut or a stop comes to nothing, so none is offered; one that's set
    /// can be taken off. An object's own stop doesn't end its thread.
    #[test]
    fn nothing_is_offered_after_the_last_object_in_a_thread() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let mut h = compact_harness(PanelId::Objects, three_squares());
        let menu = |h: &mut Harness<'_, Studio>, name: &str| {
            let r = layer_row(h, name);
            h.hover_at(r.center());
            h.run_steps(3);
            h.get_by_label("Layer Options").click();
            h.run_steps(6);
            let on = h.query_by_label("Trim After").map(|n| !n.accesskit_node().is_disabled());
            h.key_press(egui::Key::Escape);
            h.run_steps(4);
            on
        };
        // Its place only says what's there: a click opens nothing.
        let two = layer_row(&h, "two");
        h.hover_at(two.center());
        h.run_steps(3);
        let place = h.get_by_label("After this object").rect().center();
        h.hover_at(place);
        h.run_steps(2);
        h.drag_at(place);
        h.run_steps(1);
        h.drop_at(place);
        h.run_steps(6);
        assert!(h.query_by_label("Stop").is_none(), "no bar");
        for name in ["one", "two", "three"] {
            assert_eq!(menu(&mut h, name), None, "{name}");
        }
        // Set before (or since moved there): it can be taken off.
        h.state_mut().doc.shapes[1].params.trim = Some(true);
        h.state_mut().plan_now();
        h.run_steps(6);
        assert_eq!(menu(&mut h, "two"), Some(true));
        // Stopped partway through a thread, there's still a cut to set.
        let mut h = compact_harness(PanelId::Objects, three_red_squares());
        h.state_mut().plan_now();
        let first = h.state().design.block_shapes[0][0];
        let name = h.state().names[first].clone();
        h.state_mut().doc.shapes[first].params.stop = Some(true);
        h.state_mut().dirty = true;
        h.run_steps(2);
        h.state_mut().plan_now();
        h.run_steps(6);
        assert_eq!(h.state().design.blocks.len(), 2);
        assert_eq!(menu(&mut h, &name), Some(true));
    }

    /// A row's stitch type, clicked, is a bar of a few to pick from, the
    /// one in use among them, and "…" for the rest: for its object, or all
    /// those selected with it.
    #[test]
    fn a_rows_stitch_type_is_picked_from_a_bar() {
        use egui_kittest::kittest::Queryable;
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
            <rect id="one" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="two" x="25" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="three" x="45" y="5" width="15" height="15" fill="#c00000"/>
            <path id="line" d="M5 40 L60 40" fill="none" stroke="#c00000" stroke-width="0.5"/>
        </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = compact_harness(PanelId::Objects, doc);
        h.state_mut().prefs.compact = false;
        h.run_steps(10);
        let at = |h: &Harness<'_, Studio>, name: &str| {
            h.state().names.iter().position(|n| n == name).unwrap()
        };
        let kinds = |h: &Harness<'_, Studio>| {
            ["one", "two", "three", "line"].map(|n| h.state().doc.shapes[at(h, n)].params.kind)
        };
        let press = |h: &mut Harness<'_, Studio>, c: Pos2| {
            h.hover_at(c);
            h.run_steps(2);
            h.drag_at(c);
            h.run_steps(1);
            h.drop_at(c);
            h.run_steps(8);
        };
        let open = |h: &mut Harness<'_, Studio>, name: &str| {
            let row = layer_row(h, name);
            let icon = h
                .query_all_by_label("Stitch Type")
                .map(|n| n.rect())
                .find(|r| (r.center().y - row.center().y).abs() < 2.0)
                .unwrap_or_else(|| panic!("no icon on {name}"));
            press(h, icon.center());
        };
        let has = |h: &Harness<'_, Studio>, k: &str| h.query_by_label(k).is_some();
        let pick = |h: &mut Harness<'_, Studio>, k: &str| {
            let c = h.get_by_label(k).rect().center();
            press(h, c);
        };
        let was = kinds(&h);
        open(&mut h, "one");
        assert_eq!(kinds(&h), was);
        assert!(h.state().sel_indices().is_empty(), "it isn't selected for that");
        for k in ["Fill", "Satin", "Run", "Contour"] {
            assert!(has(&h, k), "{k}");
        }
        assert!(!has(&h, "Blanket") && !has(&h, "Tartan"));
        // The rest, in the same bar; then one of them, in one step.
        pick(&mut h, "More Stitch Types");
        assert!(has(&h, "Tartan") && has(&h, "Fewer Stitch Types"));
        let undo = h.state().undo.len();
        pick(&mut h, "Ripple");
        assert_eq!(kinds(&h)[0], Some(Kind::Ripple));
        assert_eq!(kinds(&h)[1..], was[1..], "only its own");
        assert_eq!(h.state().undo.len(), undo + 1);
        assert!(!has(&h, "Tartan"), "and it's closed");
        // Its own is among the few, the next time; not the rest.
        open(&mut h, "one");
        assert!(has(&h, "Ripple") && has(&h, "Fill") && !has(&h, "Contour"));
        // Clicked again, it's off.
        pick(&mut h, "Ripple");
        assert_eq!(kinds(&h)[0], Some(Kind::Skip));
        // One of those selected: all of them, and no others.
        let sel = [at(&h, "one"), at(&h, "two")];
        h.state_mut().set_selection(&sel);
        h.run_steps(4);
        open(&mut h, "two");
        pick(&mut h, "Contour");
        let now = kinds(&h);
        assert_eq!((now[0], now[1]), (Some(Kind::Contour), Some(Kind::Contour)));
        assert_eq!(now[2..], was[2..]);
        // (A row that isn't selected: just that.)
        open(&mut h, "three");
        pick(&mut h, "Satin");
        assert_eq!(kinds(&h)[2], Some(Kind::Satin));
        assert_eq!(kinds(&h)[0], Some(Kind::Contour));
        // A line's few are all it can have.
        open(&mut h, "line");
        assert!(has(&h, "Manual") && has(&h, "Blanket") && !has(&h, "Fill"));
        assert!(!has(&h, "More Stitch Types"));
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        // What's locked can't be selected, nor this changed.
        let icons = h.query_all_by_label("Stitch Type").count();
        let i = at(&h, "three");
        h.state_mut().doc.shapes[i].params.lock = Some(true);
        h.run_steps(4);
        assert_eq!(h.query_all_by_label("Stitch Type").count(), icons - 1);
    }

    fn layer_row(h: &Harness<'_, Studio>, name: &str) -> Rect {
        use egui_kittest::kittest::{NodeT, Queryable};
        h.query_all_by_label(name)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ListItem)
            .unwrap()
            .rect()
    }

    /// A Compact row has no eye or lock to hit by mistake: they're in the
    /// menu its ⋮ opens, which is there under the pointer. What's hidden
    /// or locked can't be selected, and its own menu still brings it back,
    /// leaving what is selected alone.
    #[test]
    fn a_compact_rows_menu_hides_and_locks() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let mut h = compact_harness(PanelId::Objects, three_squares());
        h.state_mut().set_selection(&[0]);
        h.run_steps(3);
        let two = layer_row(&h, "two");
        assert!(h.query_by_label("Layer Options").is_none(), "only when pointed at");
        // Where the eye is in the Standard layout: a click selects.
        let at = two.left_center() + Vec2::new(9.0, 0.0);
        h.hover_at(at);
        h.run_steps(2);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(3);
        assert!(!h.state().doc.shapes[1].params.hidden());
        assert_eq!(h.state().sel_indices(), [1]);
        for (set, unset, flag) in [("Hide", "Show", Flag::Hide), ("Lock", "Unlock", Flag::Lock)] {
            for (label, on) in [(set, true), (unset, false)] {
                h.state_mut().set_selection(&[0]);
                h.hover_at(two.center());
                h.run_steps(3);
                let more = h.get_by_label("Layer Options").rect();
                assert!(two.contains_rect(more) && two.right() - more.right() < 6.0, "{more:?}");
                h.get_by_label("Layer Options").click();
                h.run_steps(6);
                // (The row's own, whatever else is selected.)
                assert_eq!(h.state().sel_indices(), if on { [1] } else { [0] }, "{label}");
                let more = h
                    .query_all_by_label("Duplicate")
                    .any(|n| n.accesskit_node().role() == egui::accesskit::Role::MenuItem);
                assert_eq!(more, on, "{label}");
                h.get_by_label(label).click();
                h.run_steps(6);
                assert_eq!(h.state().flagged(&[1], flag), on, "{label}");
                assert!(!h.state().flagged(&[0], flag) && !h.state().flagged(&[2], flag));
                assert!(h.query_by_label(label).is_none(), "the menu's closed");
            }
        }
    }

    /// Press, let go, at `at`.
    fn press_at(h: &mut Harness<'_, Studio>, at: Pos2) {
        h.hover_at(at);
        h.run_steps(2);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        // (Not so soon that the next is a double-click.)
        h.run_steps(40);
    }

    /// A click on the eye or padlock over a Compact row's picture shows or
    /// unlocks what's in the row.
    #[test]
    fn a_compact_rows_marks_come_off_with_a_click() {
        use egui_kittest::kittest::Queryable;
        let cols = RowCols::of(true);
        let picture = |row: Rect| Pos2::new(row.left() + cols.picture, row.center().y);
        let mut h = compact_harness(PanelId::Objects, three_squares());
        let at = picture(layer_row(&h, "two"));
        // With no mark there, it's the row: a click selects.
        press_at(&mut h, at);
        assert_eq!(h.state().sel_indices(), [1]);
        h.state_mut().set_flag(&[1], Flag::Lock, true);
        h.state_mut().set_flag(&[1], Flag::Hide, true);
        h.run_steps(3);
        let flags = |h: &Harness<'_, Studio>| {
            let p = &h.state().doc.shapes[1].params;
            (p.hidden(), p.locked())
        };
        // Beside it, a click does nothing, as before; a right-click on it
        // still opens the menu.
        let row = layer_row(&h, "two");
        press_at(&mut h, Pos2::new(row.left() + cols.name + 60.0, row.center().y));
        assert_eq!(flags(&h), (true, true));
        h.hover_at(at);
        h.run_steps(2);
        h.get_all_by_label("two")
            .find(|n| n.rect() == row)
            .unwrap()
            .click_secondary();
        h.run_steps(6);
        h.get_by_label("Unlock");
        h.key_press(egui::Key::Escape);
        h.run_steps(6);
        // Hidden and locked: the eye's shown first, then the padlock.
        press_at(&mut h, at);
        assert_eq!(flags(&h), (false, true));
        press_at(&mut h, at);
        assert_eq!(flags(&h), (false, false));
        assert!(!h.state().doc.shapes[0].params.locked());

        // A group's, for all of it.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">
            <rect id="solo" x="40" y="5" width="10" height="10" fill="#00a000"/>
            <g id="pair"><rect id="a" x="0" y="5" width="10" height="10" fill="#c00000"/>
            <rect id="b" x="15" y="5" width="10" height="10" fill="#c00000"/></g></svg>"##;
        let doc = || zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        for flag in [Flag::Hide, Flag::Lock] {
            let mut h = compact_harness(PanelId::Objects, doc());
            let pair = h.state().group_members("pair");
            assert_eq!(pair.len(), 2);
            h.state_mut().set_flag(&pair, flag, true);
            h.run_steps(3);
            let at = picture(layer_row(&h, "pair"));
            press_at(&mut h, at);
            assert!(pair.iter().all(|&i| !h.state().flagged(&[i], flag)));
        }

        // A color block's is over its thread, which a click otherwise
        // changes.
        let mut h = compact_harness(PanelId::Sequence, doc());
        h.state_mut().set_flag(&[0], Flag::Lock, true);
        h.run_steps(3);
        let locked = |h: &Harness<'_, Studio>| h.state().flagged(&[0], Flag::Lock);
        assert!(locked(&h));
        let solo = layer_row(&h, "solo");
        // (Its bar is the row above it.)
        let bar = picture(solo.translate(Vec2::new(0.0, -solo.height())));
        press_at(&mut h, bar);
        assert!(!locked(&h));
        assert!(h.state().picker.is_none(), "not the thread picker");
        press_at(&mut h, bar);
        assert!(h.state().picker.is_some(), "unmarked, it is");
    }

    /// A design with a reference image, locked as one that's added is.
    fn with_a_reference() -> (zigzag::document::Document, String) {
        let mut doc = three_squares();
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let source = std::sync::Arc::from(format!("data:image/png;base64,{png}"));
        let id = doc.add_reference(source, 400.0, 400.0).unwrap();
        doc.image_flag(&[id.clone()], true, true).unwrap();
        (doc, id)
    }

    /// Drag the opacity slider that's showing to its right end: what the
    /// image is drawn at part way, and the undo steps it took.
    fn drag_opacity(h: &mut Harness<'_, Studio>) -> (u32, usize) {
        use egui_kittest::kittest::Queryable;
        let steps = h.state().undo.len();
        let bar = h
            .get_by_role_and_label(egui::accesskit::Role::Slider, "Opacity")
            .rect();
        let at = |t: f32| Pos2::new(bar.left() + bar.width() * t, bar.center().y);
        h.hover_at(at(0.4));
        h.run_steps(2);
        h.drag_at(at(0.4));
        h.run_steps(2);
        h.hover_at(at(0.7));
        h.run_steps(2);
        let image = h.state().image_placements()[0].clone();
        assert_eq!(image.shown, None, "the document's as it was");
        assert_eq!(h.state().undo.len(), steps);
        let part_way = h.state().image_percent(&image);
        h.hover_at(Pos2::new(bar.right() + 30.0, bar.center().y));
        h.run_steps(2);
        h.drop_at(Pos2::new(bar.right() + 30.0, bar.center().y));
        h.run_steps(10);
        (part_way, h.state().undo.len() - steps)
    }

    /// A reference image's row has a layer's menu in a Compact row, and its
    /// opacity there though it's locked; the marks over it come off too.
    #[test]
    fn a_compact_reference_rows_menu_is_as_a_layers() {
        use egui_kittest::kittest::Queryable;
        let (doc, id) = with_a_reference();
        let mut h = compact_harness(PanelId::Objects, doc);
        let image = |h: &Harness<'_, Studio>| h.state().image_placements()[0].clone();
        let row = layer_row(&h, "Image");
        assert!(h.query_by_label("Layer Options").is_none(), "only when pointed at");
        let open = |h: &mut Harness<'_, Studio>| {
            h.hover_at(row.center());
            h.run_steps(3);
            let more = h.get_by_label("Layer Options").rect();
            assert!(row.contains_rect(more), "{more:?}");
            h.get_by_label("Layer Options").click();
            h.run_steps(6);
        };
        open(&mut h);
        h.get_by_label("Hide");
        assert!(h.query_by_label("Flip Horizontal").is_none(), "locked");
        let (part_way, steps) = drag_opacity(&mut h);
        assert!((50..100).contains(&part_way), "{part_way}");
        assert_eq!(steps, 1);
        assert_eq!(image(&h).strength(), 1.0);
        assert!(image(&h).locked);
        // A click on the slider sets it too, and the menu's still open.
        let bar = h
            .get_by_role_and_label(egui::accesskit::Role::Slider, "Opacity")
            .rect();
        press_at(&mut h, bar.center());
        assert!((0.4..0.6).contains(&image(&h).strength()), "{}", image(&h).strength());
        h.get_by_label("Unlock").click();
        h.run_steps(6);
        assert!(!image(&h).locked);
        assert!(h.query_by_label("Hide").is_none(), "the menu's closed");
        // Unlocked, it's selected with its menu, and can be deleted there.
        open(&mut h);
        assert_eq!(h.state().selected_images(), [id]);
        h.get_by_label("Flip Horizontal");
        h.get_by_label("Hide").click();
        h.run_steps(6);
        assert!(image(&h).hidden);
        assert!(h.state().selected_images().is_empty());
        // Its marks, as a layer's.
        let cols = RowCols::of(true);
        let mark = Pos2::new(row.left() + cols.picture, row.center().y);
        press_at(&mut h, mark);
        assert!(!image(&h).hidden);
        let ids = [image(&h).id];
        h.state_mut().flag_images(&ids, true, true);
        h.run_steps(3);
        press_at(&mut h, mark);
        assert!(!image(&h).locked);
        h.run_steps(3);
        h.state_mut().apply_history(crate::app::History::Undo);
        h.run_steps(3);
        assert!(image(&h).locked, "a step like any other");
    }

    /// Where a layer's stitches are counted, a reference image's row has
    /// its opacity, to click, though the image is locked; a right-click has
    /// its menu.
    #[test]
    fn a_reference_rows_opacity_is_set_from_the_row() {
        use egui_kittest::kittest::Queryable;
        let (doc, _) = with_a_reference();
        let mut h = compact_harness(PanelId::Objects, doc);
        h.state_mut().prefs.compact = false;
        h.run_steps(20);
        let row = layer_row(&h, "Image");
        let chip = h.get_by_label("Image opacity").rect();
        assert!(row.contains_rect(chip) && row.right() - chip.right() < 6.0, "{chip:?}");
        h.get_by_label("Image opacity").click();
        h.run_steps(6);
        let (_, steps) = drag_opacity(&mut h);
        assert_eq!(steps, 1);
        let image = h.state().image_placements()[0].clone();
        assert!(image.strength() == 1.0 && image.locked);
        h.key_press(egui::Key::Escape);
        h.run_steps(6);
        h.state_mut().apply_history(crate::app::History::Undo);
        h.run_steps(3);
        assert_eq!(h.state().image_percent(&h.state().image_placements()[0]), 35);
        h.get_all_by_label("Image")
            .find(|n| n.rect() == row)
            .unwrap()
            .click_secondary();
        h.run_steps(6);
        h.get_by_label("Unlock").click();
        h.run_steps(6);
        assert!(!h.state().image_placements()[0].locked);
        // Hidden: it says so there, as before.
        let ids = [h.state().image_placements()[0].id.clone()];
        h.state_mut().flag_images(&ids, false, true);
        h.run_steps(3);
        assert!(h.query_by_label("Image opacity").is_none());
    }

    /// A row's menu opens as tall as what's in it, the first time too: it
    /// opened three rows high, the rest to be scrolled to.
    #[test]
    fn a_rows_menu_opens_at_its_full_height() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let mut h = compact_harness(PanelId::Objects, three_squares());
        let two = layer_row(&h, "two");
        h.hover_at(two.center());
        h.run_steps(3);
        h.get_by_label("Layer Options").click();
        // Each frame from the one it's first there in.
        let mut seen = 0;
        for _ in 0..6 {
            h.run_steps(1);
            let items: Vec<egui::Rect> = h
                .query_all(egui_kittest::kittest::By::new())
                .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::MenuItem)
                .map(|n| n.rect())
                .collect();
            let (Some(first), Some(last)) = (
                items.iter().copied().min_by(|a, b| a.top().total_cmp(&b.top())),
                items.iter().copied().max_by(|a, b| a.top().total_cmp(&b.top())),
            ) else {
                continue;
            };
            assert!(items.len() > 5, "{}", items.len());
            let layer = |at: egui::Pos2| h.ctx.layer_id_at(at);
            assert_eq!(
                layer(last.center()),
                layer(first.center()),
                "the last item is in the menu, on screen: {last:?}"
            );
            seen += 1;
        }
        assert!(seen >= 3, "{seen}");
    }

    /// With several selected, the menu of one of them is for them all.
    #[test]
    fn a_compact_rows_menu_is_for_the_selection_its_in() {
        use egui_kittest::kittest::Queryable;
        let mut h = compact_harness(PanelId::Objects, three_squares());
        h.state_mut().set_selection(&[0, 1]);
        let two = layer_row(&h, "two");
        h.hover_at(two.center());
        h.run_steps(3);
        h.get_by_label("Layer Options").click();
        h.run_steps(6);
        h.get_by_label("Hide").click();
        h.run_steps(6);
        let hid: Vec<bool> = h.state().doc.shapes.iter().map(|s| s.params.hidden()).collect();
        assert_eq!(hid, [true, true, false]);
    }

    /// Under the pointer a Compact row shows what the thread does after
    /// its object, beside the ⋮, to click and set. Set, it's there at rest
    /// too, in the same place.
    #[test]
    fn a_compact_row_shows_its_trim_under_the_pointer() {
        use egui_kittest::kittest::Queryable;
        let mut h = compact_harness(PanelId::Objects, three_red_squares());
        let two = layer_row(&h, "two");
        assert!(h.query_by_label("After this object").is_none());
        h.hover_at(two.center());
        h.run_steps(3);
        let mark = h.get_by_label("After this object").rect();
        let more = h.get_by_label("Layer Options").rect();
        assert!(two.contains_rect(mark) && mark.right() <= more.left() + 1.0, "{mark:?} {more:?}");
        // It's there on the way to it, and while it's being set.
        h.hover_at(mark.center());
        h.run_steps(3);
        assert_eq!(h.get_by_label("After this object").rect(), mark);
        h.get_by_label("After this object").click();
        h.run_steps(5);
        let trim = h.get_by_label("Trim After").rect();
        h.hover_at(trim.center());
        h.run_steps(5);
        assert_eq!(h.get_by_label("After this object").rect(), mark, "off the row");
        h.get_by_label("Trim After").click();
        h.run_steps(5);
        assert_eq!(h.state().doc.shapes[1].params.trim, Some(true));
        h.hover_at(Pos2::new(300.0, 500.0));
        h.run_steps(5);
        assert!(h.query_by_label("Layer Options").is_none());
        assert_eq!(h.get_by_label("After this object").rect(), mark, "at rest");
    }

    /// What the thread does after an object is in a Compact row's menu
    /// too, where a finger finds it: there's no place for it at rest until
    /// it's set.
    #[test]
    fn a_compact_rows_menu_sets_the_trim() {
        use egui_kittest::kittest::Queryable;
        let mut h = compact_harness(PanelId::Objects, three_red_squares());
        assert!(h.query_by_label("After this object").is_none());
        let two = layer_row(&h, "two");
        h.hover_at(two.center());
        h.run_steps(3);
        h.get_by_label("Layer Options").click();
        h.run_steps(6);
        // Each is a row of the menu, by name.
        use egui_kittest::kittest::NodeT;
        let rows = ["Trim After", "Jump to Next", "Run to Next", "Stop"].map(|name| {
            let n = h
                .query_all_by_label(name)
                .find(|n| n.accesskit_node().role() == egui::accesskit::Role::MenuItem)
                .unwrap_or_else(|| panic!("no {name}"));
            (n.rect(), n.accesskit_node().is_disabled())
        });
        assert!(rows.windows(2).all(|w| w[0].0.bottom() <= w[1].0.top() + 0.5), "{rows:?}");
        assert_eq!(rows.map(|r| r.1), [false; 4], "there's more of its thread to come");
        h.get_by_label("Trim After").click();
        h.run_steps(6);
        let trims: Vec<_> = h.state().doc.shapes.iter().map(|s| s.params.trim).collect();
        assert_eq!(trims, [None, Some(true), None]);
        // Chosen again, it's taken off.
        h.hover_at(two.center());
        h.run_steps(3);
        h.get_by_label("Layer Options").click();
        h.run_steps(6);
        h.get_by_label("Trim After").click();
        h.run_steps(6);
        assert_eq!(h.state().doc.shapes[1].params.trim, None);
    }

    /// Reset to Defaults starts where the settings above it do, however
    /// wide the panel is, and all of it's in the panel.
    #[test]
    fn reset_is_in_line_with_the_settings() {
        use egui_kittest::kittest::{NodeT, Queryable};
        for (compact, narrower) in
            [(true, 0.0), (false, 0.0), (false, 35.0), (false, 90.0), (false, 150.0)]
        {
            let mut h = compact_harness(PanelId::Stitch, three_squares());
            h.state_mut().prefs.compact = compact;
            h.state_mut().set_selection(&[0]);
            h.run_steps(10);
            if narrower > 0.0 {
                let edge = Pos2::new(h.state().canvas_rect.max.x + 1.0, 400.0);
                drag(&mut h, edge, edge + Vec2::new(narrower, 0.0));
                h.run_steps(10);
            }
            let dock = h.state().canvas_rect.max.x;
            let spacing = h
                .query_all_by_label("Spacing")
                .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Slider)
                .map(|n| n.rect())
                .find(|r| r.left() > dock)
                .unwrap();
            let reset = h.get_by_label("Reset to Defaults").rect();
            let what = format!("compact {compact}, {} wide", 968.0 - dock);
            assert!((reset.left() - spacing.left()).abs() < 1.5, "{what}: {reset:?} {spacing:?}");
            assert!(reset.right() <= 956.0 && reset.top() > spacing.bottom(), "{what}: {reset:?}");
            assert!(reset.width() > 35.0, "{what}: {reset:?}");
        }
    }

    /// The dot by a changed setting says what it means when it's pointed
    /// at, as its label does: in a row of a narrow panel or a wide one,
    /// and in a group.
    /// A connection taken off is as it was before it: cut, where ZigZag
    /// cuts. Its way, changed on the canvas, is kept with the object it
    /// goes to, and stayed there, so the thread was still sewn across,
    /// with nothing set to take off.
    #[test]
    fn a_connection_taken_off_takes_its_route_with_it() {
        use crate::app::History;
        use egui_kittest::kittest::{NodeT, Queryable};
        const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="30mm" viewBox="0 0 80 30">
            <rect id="left" x="0" y="0" width="10" height="10" fill="#aa0000"/>
            <rect id="right" x="60" y="0" width="10" height="10" fill="#aa0000"/>
        </svg>"##;
        let new = || {
            let mut h = Harness::builder()
                .with_size(Vec2::new(1400.0, 1300.0))
                .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
            h.state_mut()
                .set_document(zigzag::document::Document::from_svg(SVG, "t", None).unwrap());
            h.state_mut().dock.reveal(PanelId::Sequence);
            h.run_steps(4);
            let order = h.state().sequence_order();
            (h, order[0], order[1])
        };
        let settle = |h: &mut Harness<'static, Studio>| {
            h.run_steps(4);
            h.state_mut().plan_now();
            h.run_steps(3);
        };
        // The route as a drag on the canvas leaves it.
        let route = |h: &mut Harness<'static, Studio>, to: usize| {
            let uid = h.state().doc.shapes[to].uid;
            h.state_mut().set_route(uid, vec![(0.0, 8.0)]);
            settle(h);
            assert_eq!((h.state().design.routes.len(), h.state().design.trim_count()), (1, 0));
        };
        let open = |h: &mut Harness<'static, Studio>| {
            h.query_all_by_label("After this object").next().unwrap().click();
            h.run_steps(4);
        };
        let lit = |h: &Harness<'static, Studio>, what: &str| {
            use egui::accesskit::{Role, Toggled};
            h.query_all_by_label(what)
                .find(|n| n.accesskit_node().role() == Role::Button)
                .map(|n| n.accesskit_node().toggled() == Some(Toggled::True))
                .unwrap()
        };
        let choose = |h: &mut Harness<'static, Studio>, what: &str| {
            h.query_all_by_label(what)
                .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
                .unwrap()
                .click();
            settle(h);
        };
        let said = |h: &Harness<'static, Studio>, i: usize, j: usize| {
            let s = &h.state().doc.shapes;
            (s[i].params.trim, s[i].params.join, s[j].params.via.is_some())
        };
        for joined in [true, false] {
            for what in ["Run to Next", "Trim After", "Jump to Next"] {
                let (mut h, a, b) = new();
                assert_eq!(h.state().design.trim_count(), 1, "ZigZag cuts it");
                if joined {
                    open(&mut h);
                    choose(&mut h, "Run to Next");
                    assert_eq!(h.state().design.trim_count(), 0);
                }
                route(&mut h, b);
                let (before, steps) = (said(&h, a, b), h.state().undo.len());
                // It's set, and says so: Run, and nothing else.
                open(&mut h);
                assert!(lit(&h, "Run to Next") && !lit(&h, "Trim After") && !lit(&h, "Jump to Next"));
                choose(&mut h, what);
                let now = match what {
                    "Run to Next" => (None, None, false),
                    "Trim After" => (Some(true), None, false),
                    _ => (None, Some(Join::Jump), false),
                };
                assert_eq!(said(&h, a, b), now, "{what}, joined {joined}");
                assert!(h.state().design.routes.is_empty(), "{what}");
                let trims = if what == "Jump to Next" { 0 } else { 1 };
                assert_eq!(h.state().design.trim_count(), trims, "{what}, joined {joined}");
                // One step to undo, the route with it.
                assert_eq!(h.state().undo.len(), steps + 1);
                h.state_mut().apply_history(History::Undo);
                settle(&mut h);
                assert_eq!(said(&h, a, b), before, "{what}, undone");
                assert_eq!(h.state().design.routes.len(), 1);
            }
        }
        // A cut taken off again: ZigZag's to decide, with no route.
        let (mut h, a, b) = new();
        route(&mut h, b);
        for _ in 0..2 {
            open(&mut h);
            choose(&mut h, "Trim After");
        }
        assert_eq!((said(&h, a, b), h.state().design.trim_count()), ((None, None, false), 1));
        // The Stitch panel has it as Run too, and As Planned takes it off;
        // so does Reset to Defaults.
        for reset in [false, true] {
            let (mut h, a, b) = new();
            route(&mut h, b);
            h.state_mut().set_selection(&[a]);
            h.run_steps(4);
            let steps = h.state().undo.len();
            let combo = h
                .query_all_by_role(egui::accesskit::Role::ComboBox)
                .find(|n| n.accesskit_node().value().as_deref() == Some("Run"));
            let combo = combo.expect("Connect says Run");
            if reset {
                h.get_by_label("Reset to Defaults").scroll_to_me();
                h.run_steps(20);
                h.get_by_label("Reset to Defaults").click();
            } else {
                combo.scroll_to_me();
                h.run_steps(20);
                h.query_all_by_role(egui::accesskit::Role::ComboBox)
                    .find(|n| n.accesskit_node().value().as_deref() == Some("Run"))
                    .unwrap()
                    .click();
                h.run_steps(4);
                h.get_by_label("As Planned").click();
            }
            settle(&mut h);
            assert_eq!(said(&h, a, b), (None, None, false), "reset {reset}");
            assert_eq!(h.state().design.trim_count(), 1, "reset {reset}");
            assert_eq!(h.state().undo.len(), steps + 1, "reset {reset}");
            h.state_mut().apply_history(History::Undo);
            settle(&mut h);
            assert_eq!(h.state().design.routes.len(), 1, "reset {reset}: undone");
        }
    }

    #[test]
    fn a_changed_settings_dot_says_what_it_is() {
        use egui_kittest::kittest::{NodeT, Queryable};
        const TIP: &str = "An advanced setting, shown because it's been changed. Reset to Defaults puts it back.";
        for (w, group) in [(170.0, false), (170.0, true), (320.0, false), (320.0, true)] {
            let mut h = Harness::builder()
                .with_size(Vec2::new(w, 300.0))
                .build_ui(move |ui| {
                    theme::form_for(ui, "t", false, |fm| {
                        // (With two, a narrow panel's group has its heading.)
                        for label in ["One", "Two"] {
                            fm.advanced(true);
                            if group {
                                fm.group("Both", |fm| {
                                    for _ in 0..2 {
                                        fm.item(label, |ui| ui.label("value"));
                                    }
                                });
                            } else {
                                fm.row(label, |ui, _| ui.label("value"));
                            }
                        }
                    });
                });
            h.run_steps(4);
            // (The dots, as drawn.)
            let dots: Vec<Pos2> = h
                .output()
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Circle(c) if (c.radius - 2.5).abs() < 0.01 => Some(c.center),
                    _ => None,
                })
                .collect();
            assert_eq!(dots.len(), 2, "{w} {group}");
            for dot in dots {
                for at in [dot, dot + Vec2::new(0.0, 8.0)] {
                    h.hover_at(Pos2::new(w - 2.0, 290.0));
                    h.run_steps(4);
                    let tips = |h: &Harness<'_>| {
                        h.query_all_by_role(egui::accesskit::Role::Label)
                            .filter(|n| n.accesskit_node().value().as_deref() == Some(TIP))
                            .count()
                    };
                    assert_eq!(tips(&h), 0);
                    h.hover_at(at);
                    h.run_steps(8);
                    assert_eq!(tips(&h), 1, "{w} {group}: at {at:?}");
                }
            }
        }
    }

    /// Underlay that's Automatic isn't a changed setting, though a file
    /// or an agent says it's on; off, or its parts picked, it is.
    #[test]
    fn automatic_underlay_isnt_a_changed_setting() {
        use egui_kittest::kittest::{NodeT, Queryable};
        for kind in [Kind::Fill, Kind::Satin, Kind::Applique] {
            let mut h = compact_harness(PanelId::Stitch, three_squares());
            h.state_mut().doc.shapes[0].params.kind = Some(kind);
            h.state_mut().set_selection(&[0]);
            for (underlay, changed) in
                [(None, false), (Some(true), false), (Some(false), true)]
            {
                h.state_mut().doc.shapes[0].params.underlay = underlay;
                h.run_steps(8);
                let there = h
                    .query_all_by_role(egui::accesskit::Role::Label)
                    .any(|n| n.accesskit_node().value().as_deref() == Some("Underlay"));
                assert_eq!(there, changed, "{kind:?} {underlay:?}");
            }
            h.state_mut().doc.shapes[0].params.underlay = None;
            h.state_mut().doc.shapes[0].params.fill_underlay = Some(fill_underlay::WALK);
            h.run_steps(8);
            let there = h
                .query_all_by_role(egui::accesskit::Role::Label)
                .any(|n| n.accesskit_node().value().as_deref() == Some("Underlay"));
            assert_eq!(there, kind == Kind::Fill, "{kind:?}");
        }
    }

    /// A compact Sequence row's menu is its object's: putting the colors in
    /// order is in the panel's.
    #[test]
    fn a_compact_sequence_rows_menu_leaves_the_order_to_the_panels() {
        use egui_kittest::kittest::Queryable;
        let mut h = compact_harness(PanelId::Sequence, three_red_squares());
        let order = ["Back 1 Color", "Forward 1 Color", "Sequence by Selection"];
        h.hover_at(layer_row(&h, "two").center());
        h.run_steps(3);
        h.get_by_label("Layer Options").click();
        h.run_steps(6);
        assert!(h.query_by_label("Trim After").is_some(), "its menu's open");
        assert!(order.iter().all(|n| h.query_by_label(n).is_none()));
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        h.get_by_label("Sequence menu").click();
        h.run_steps(6);
        assert!(order.iter().all(|n| h.query_by_label(n).is_some()));
    }

    /// On a touch screen there's no ⋮: a finger held on a row opens its menu.
    #[test]
    fn a_finger_held_on_a_compact_row_opens_its_menu() {
        use egui_kittest::kittest::Queryable;
        let mut h = compact_harness(PanelId::Objects, three_squares());
        let at = layer_row(&h, "two").center();
        h.event(egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(0),
            phase: egui::TouchPhase::Start,
            pos: at,
            force: None,
        });
        h.event(egui::Event::PointerMoved(at));
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        });
        h.run_steps(5);
        assert!(h.query_by_label("Layer Options").is_none());
        assert!(h.query_by_label("Hide").is_none(), "not yet");
        h.run_steps(90);
        assert!(h.query_by_label("Hide").is_some(), "held");
        assert_eq!(h.state().sel_indices(), [1]);
        h.event(egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(0),
            phase: egui::TouchPhase::End,
            pos: at,
            force: None,
        });
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        });
        h.event(egui::Event::PointerGone);
        h.run_steps(10);
        assert!(h.query_by_label("Hide").is_some(), "it stays open when the finger's lifted");
        h.get_by_label("Hide").click();
        h.run_steps(6);
        assert!(h.state().doc.shapes[1].params.hidden());
    }

    /// In a narrow panel a setting is one line, its name beside it, its
    /// menu's text short; and a number is text until it's clicked.
    #[test]
    fn a_narrow_panels_settings_are_one_line_each() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let mut h = compact_harness(PanelId::Document, three_squares());
        h.state_mut().prefs.set_fold("more-document", true);
        h.run_steps(5);
        for (name, value) in [("Fabric", "Standard"), ("Hoop", "4×4 in")] {
            let label = h
                .query_all_by_role(egui::accesskit::Role::Label)
                .find(|n| n.accesskit_node().value().as_deref() == Some(name))
                .unwrap_or_else(|| panic!("no {name}"))
                .rect();
            let menu = h
                .query_all_by_role(egui::accesskit::Role::ComboBox)
                .find(|n| n.accesskit_node().value().as_deref() == Some(value))
                .unwrap_or_else(|| panic!("no {value}"))
                .rect();
            assert!((label.center().y - menu.center().y).abs() < 3.0, "{name}: {label:?} {menu:?}");
            assert!(label.right() <= menu.left(), "{name}: {label:?} {menu:?}");
        }
        // The checkboxes are together under a heading, set in from it.
        let heading = h
            .query_all_by_role(egui::accesskit::Role::Label)
            .find(|n| n.accesskit_node().value().as_deref() == Some("Sewing"))
            .unwrap()
            .rect();
        let boxes = ["Remove overlaps", "Cap order", "Sew over fill"].map(|n| h.get_by_label(n).rect());
        for b in boxes {
            assert!(b.top() >= heading.bottom() - 1.0, "{heading:?} {b:?}");
            assert_eq!(b.left(), boxes[0].left());
            assert!(b.left() > heading.left() + 4.0, "{heading:?} {b:?}");
        }
        // One on its own, there without More for being changed, is a row
        // like the others, by its own name.
        h.state_mut().prefs.set_fold("more-document", false);
        h.state_mut().doc.settings.over_sewn = true;
        h.run_steps(5);
        let said = |h: &Harness<'_, Studio>, name: &str| {
            h.query_all_by_role(egui::accesskit::Role::Label)
                .find(|n| n.accesskit_node().value().as_deref() == Some(name))
                .map(|n| n.rect())
        };
        let b = h.get_by_label("Sew over fill").rect();
        assert!(said(&h, "Sewing").is_none());
        let travel = said(&h, "Travel").unwrap();
        assert!((travel.center().y - b.center().y).abs() < 3.0, "{travel:?} {b:?}");
        assert!(travel.right() <= b.left(), "{travel:?} {b:?}");
        // With another, they're under the heading again.
        h.state_mut().doc.settings.hat_order = true;
        h.run_steps(5);
        assert!(said(&h, "Sewing").is_some() && said(&h, "Travel").is_none());

        assert_eq!(before_note("Standard (twill, denim, patches)"), "Standard");
        assert_eq!(before_note("70 × 70 mm · Skitch small frame"), "70 × 70 mm");
        assert_eq!(before_note("100 × 120 mm"), "100 × 120 mm");

        let mut h = compact_harness(PanelId::Transform, three_squares());
        h.state_mut().set_selection(&[0]);
        h.run_steps(5);
        let rect = |h: &Harness<'_, Studio>, name: &str| {
            h.query_all_by_label(name)
                .find(|n| n.accesskit_node().role() == egui::accesskit::Role::SpinButton)
                .map(|n| n.rect())
        };
        let (w, high) = (rect(&h, "W").unwrap(), rect(&h, "H").unwrap());
        assert!((w.center().y - high.center().y).abs() < 1.0, "{w:?} {high:?}");
        // Over one another, they start together.
        let (x, y) = (rect(&h, "X").unwrap(), rect(&h, "Y").unwrap());
        assert!((x.left() - w.left()).abs() < 1.0, "{x:?} {w:?}");
        assert!((y.left() - high.left()).abs() < 1.0, "{y:?} {high:?}");
        let at = w.center();
        h.hover_at(at);
        h.run_steps(2);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(3);
        // (Clicked, the whole of it's selected: typing replaces it.)
        h.event(egui::Event::Text("20".into()));
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(5);
        let b = crate::app::shape_bounds(&h.state().doc.shapes[0]);
        assert!((b.width() - 200.0).abs() < 1.0, "typed: {}", b.width());
    }

    /// A stitch setting's "mm" is left off in a narrow panel only while
    /// the status bar says mm too: they aren't in its inches.
    #[test]
    fn a_narrow_panel_leaves_off_the_status_bars_unit_and_no_other() {
        use crate::units::{Unit, current, set_current};
        let was = current();
        // (By the panel's width, in either layout.)
        for compact in [false, true] {
            for (w, bar, mm) in [
                (180.0, Unit::Mm, ""),
                (180.0, Unit::In, " mm"),
                (246.0, Unit::Mm, ""),
                (280.0, Unit::Mm, " mm"),
            ] {
                let mut h = Harness::builder().with_size(Vec2::new(400.0, 100.0)).build_ui(move |ui| {
                    set_current(bar);
                    theme::set_compact(ui.ctx(), compact);
                    theme::fitted(ui, w, |ui| {
                        assert_eq!(theme::unit(ui, " mm"), mm, "{compact} {w} {bar:?}");
                        assert_eq!(theme::unit(ui, "°"), "°");
                    });
                    // (Nothing's cut down outside a panel.)
                    assert!(!theme::snug(ui) && !theme::narrow(ui));
                });
                h.run_steps(1);
            }
        }
        set_current(was);
    }

    /// As the Standard layout's dock is made narrower, its settings stay
    /// on their lines, and its rows become the compact ones.
    #[test]
    fn the_standard_layouts_panels_fit_themselves_to_the_dock() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let mut h = compact_harness(PanelId::Stitch, three_squares());
        h.state_mut().prefs.compact = false;
        h.state_mut().set_selection(&[0]);
        h.run_steps(5);
        let mut widths = Vec::new();
        for narrower in [0.0, 25.0, 35.0, 40.0, 60.0] {
            let edge = Pos2::new(h.state().canvas_rect.max.x + 1.0, 400.0);
            if narrower > 0.0 {
                let to = edge + Vec2::new(narrower, 0.0);
                h.hover_at(edge);
                h.run_steps(1);
                h.drag_at(edge);
                h.run_steps(1);
                h.hover_at(to);
                h.run_steps(1);
                h.drop_at(to);
                h.run_steps(5);
            }
            let w = 968.0 - h.state().canvas_rect.max.x;
            widths.push(w);
            for name in ["Angle", "Spacing", "Length"] {
                let label = h
                    .query_all_by_role(egui::accesskit::Role::Label)
                    .find(|n| n.accesskit_node().value().as_deref() == Some(name))
                    .unwrap_or_else(|| panic!("no {name} at {w}"))
                    .rect();
                let on_line = h
                    .query_all_by_role(egui::accesskit::Role::SpinButton)
                    .filter(|n| (n.rect().center().y - label.center().y).abs() < 4.0)
                    .count();
                assert_eq!(on_line, 1, "{name}'s number beside it at {w}");
            }
        }
        assert!(widths[0] - widths[4] > 100.0, "it was made narrower: {widths:?}");
        for p in ALL {
            h.state_mut().dock.hidden[p.index()] = p != PanelId::Objects;
        }
        h.run_steps(5);
        h.hover_at(layer_row(&h, "two").center());
        h.run_steps(3);
        assert!(h.query_by_label("Layer Options").is_some());
    }

    /// In the Compact layout a panel starts with what most designs need,
    /// whatever Settings says. The rest is under More, but for what's
    /// been changed, and it's kept open or shut. More isn't scrolled
    /// away, and the Stitch panel has room for what it opens.
    #[test]
    fn compact_panels_keep_what_few_designs_need_under_show_more() {
        use egui_kittest::kittest::Queryable;
        // Text: its Lettering panel.
        let mut h = compact_harness(PanelId::Lettering, zigzag::document::Document::empty());
        let r = h
            .state_mut()
            .run_mcp_call("add_text", &serde_json::json!({ "text": "CAMP", "size_mm": 15.0 }));
        assert!(!r.is_error);
        h.state_mut().set_selection(&[0]);
        h.run_steps(10);
        let label = |h: &Harness<'_, Studio>, name: &str| {
            use egui_kittest::kittest::NodeT;
            h.query_all_by_role(egui::accesskit::Role::Label)
                .filter(|n| n.accesskit_node().value().as_deref() == Some(name))
                .count()
        };
        let rare = ["Tracking", "Kern", "Align"];
        for name in ["Font", "Height"] {
            assert_eq!(label(&h, name), 1, "{name}");
        }
        // (Its stitch type is the Stitch panel's, as any object's is.)
        assert_eq!(label(&h, "Stitch") + label(&h, "Baseline") + label(&h, "Scale"), 0);
        assert!(rare.iter().all(|n| label(&h, n) == 0));
        h.get_by_label("More").click();
        h.run_steps(5);
        assert!(h.state().prefs.fold_open("more-lettering", false), "kept");
        for name in rare {
            assert_eq!(label(&h, name), 1, "{name}");
        }
        h.get_by_label("Less").click();
        h.run_steps(5);
        assert!(rare.iter().all(|n| label(&h, n) == 0));
        // One that's been changed shows all the same.
        let mut spec = h.state().doc.lettering(0).expect("text");
        spec.spacing_mm = 1.5;
        h.state_mut().update_lettering(0, &spec).unwrap();
        h.run_steps(5);
        assert_eq!((label(&h, "Tracking"), label(&h, "Kern")), (1, 0));
        spec.arc_mm = 25.0;
        h.state_mut().update_lettering(0, &spec).unwrap();
        h.run_steps(5);
        assert_eq!((label(&h, "Baseline"), label(&h, "Radius")), (1, 1));

        // A satin, with more settings than the panel's height holds.
        let badge = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg");
        let svg = std::fs::read_to_string(badge).unwrap();
        let doc = zigzag::document::Document::from_svg(&svg, "t", None).unwrap();
        let mut h = compact_harness(PanelId::Stitch, doc);
        let satin = (0..h.state().doc.shapes.len())
            .find(|&i| h.state().doc.shapes[i].params.kind == Some(Kind::Satin))
            .expect("a satin");
        let fill = (0..h.state().doc.shapes.len())
            .find(|&i| h.state().doc.shapes[i].params.kind.unwrap_or(Kind::Fill) == Kind::Fill)
            .expect("a fill");
        h.state_mut().set_selection(&[fill]);
        h.run_steps(10);
        // Half of its stitch types, the one in use among them.
        let tile = |h: &Harness<'_, Studio>, name: &str| {
            use egui_kittest::kittest::NodeT;
            h.query_all_by_label(name)
                .any(|n| n.accesskit_node().role() == egui::accesskit::Role::Button && n.rect().height() > 50.0)
        };
        assert!(tile(&h, "Fill") && tile(&h, "Appliqué") && !tile(&h, "Ripple"));
        h.state_mut().set_kind_selected(Kind::Ripple);
        h.run_steps(5);
        assert!(tile(&h, "Fill") && tile(&h, "Ripple") && !tile(&h, "Appliqué"));
        h.state_mut().set_kind_selected(Kind::Fill);
        h.run_steps(10);
        let foot = |h: &Harness<'_, Studio>| h.get_by_label("Stitch panel height").rect().bottom();
        let shut = foot(&h);
        h.state_mut().set_selection(&[satin]);
        h.run_steps(10);
        assert!((foot(&h) - shut).abs() < 0.5, "one height: {} was {shut}", foot(&h));
        assert!(h.get_by_label("More").rect().bottom() <= shut);
        h.get_by_label("More").click();
        h.run_steps(10);
        let open = foot(&h);
        assert!(open > shut + 40.0, "room for more: {open}, {shut} before");
        let less = h.get_by_label("Less").rect();
        assert!(less.bottom() <= open && less.top() > open - 45.0, "{less:?} in {open}");
        h.get_by_label("Less").click();
        h.run_steps(10);
        assert!((foot(&h) - shut).abs() < 0.5, "as it was: {} not {shut}", foot(&h));

        // Two objects: what's done to their shapes, and flipping them.
        let mut h = compact_harness(PanelId::Transform, three_squares());
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(5);
        let more = ["Flip Horizontal", "Unite"];
        // (In the panel: the bar on the canvas has some of them too.)
        let there = |h: &Harness<'_, Studio>, name: &str| {
            let dock = h.state().canvas_rect.max.x;
            h.query_all_by_label(name).filter(|n| n.rect().left() > dock).count()
        };
        assert_eq!(there(&h, "Center in Hoop"), 1);
        assert!(more.iter().all(|n| there(&h, n) == 0));
        h.get_by_label("More").click();
        h.run_steps(5);
        assert!(more.iter().all(|n| there(&h, n) == 1));
        assert_eq!(there(&h, "Center in Hoop"), 1);
    }

    /// Any panel's menu has the Compact layout, for them all.
    #[test]
    fn a_panels_menu_turns_the_compact_layout_on_and_off() {
        use egui_kittest::kittest::Queryable;
        let mut h = compact_harness(PanelId::Document, three_squares());
        for on in [false, true] {
            h.get_by_label("Document menu").click();
            h.run_steps(5);
            h.get_by_label("Compact Layout").click();
            h.run_steps(5);
            assert_eq!(h.state().prefs.compact, on);
            assert!(h.query_by_label("Compact Layout").is_none(), "the menu's closed");
        }
    }

    /// In the Compact layout (a small window: an 11-inch iPad at 125%,
    /// 968 × 667) the right dock keeps to its narrowest, two rows of stitch
    /// types wide, whatever is selected: its panels stack and wrap to fit.
    /// One harness throughout, since a dock that's widened stays wide.
    #[test]
    fn in_the_compact_layout_the_right_dock_stays_at_its_narrowest() {
        let path =
            std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
        let mut s = Studio::with_file(Some(path), None);
        s.prefs.compact = true;
        s.set_selection(&[]);
        // Every setting showing: the most there can be to fit.
        s.prefs.advanced = true;
        for panel in ["stitch", "document", "lettering", "transform"] {
            s.prefs.set_fold(&format!("more-{panel}"), true);
        }
        let mut h = Harness::builder()
            .with_size(Vec2::new(968.0, 667.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(4);
        // The dock starts 8 points past where the canvas ends, and nothing
        // in it runs past the window's edge (which would be cut off).
        let width = |h: &Harness<'_, Studio>| {
            use egui_kittest::kittest::{NodeT, Queryable};
            let dock = h.state().canvas_rect.max.x + 8.0;
            for n in h.query_all(egui_kittest::kittest::By::new()) {
                let n = n.accesskit_node();
                let Some(b) = n.bounding_box() else { continue };
                // (What's past the edge makes the dock as wide as it would
                // need to be.)
                if b.x0 as f32 >= dock && b.x1 as f32 > 968.5 {
                    return b.x1 as f32 - dock;
                }
            }
            968.0 - dock
        };
        let most = crate::app::RIGHT_DOCK_NARROWEST + 4.0;
        assert!(width(&h) <= most, "nothing selected: {:.0} wide", width(&h));
        // Lettering too.
        let r = h
            .state_mut()
            .run_mcp_call("add_text", &serde_json::json!({ "text": "CAMP", "size_mm": 15.0 }));
        assert!(!r.is_error);
        for i in 0..h.state().doc.shapes.len() {
            h.state_mut().set_selection(&[i]);
            h.run_steps(3);
            let name = h.state().names[i].clone();
            assert!(width(&h) <= most, "{name} selected: {:.0} wide", width(&h));
            // Each stitch type it can take, with its own settings.
            for k in crate::widgets::allowed_kinds(&h.state().doc.shapes[i]) {
                h.state_mut().set_kind_selected(k);
                h.run_steps(3);
                assert!(width(&h) <= most, "{name} as {k:?}: {:.0} wide", width(&h));
            }
        }
        // Two at once.
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(3);
        assert!(width(&h) <= most, "two selected: {:.0} wide", width(&h));
        // And the bars are the compact ones.
        assert_eq!(crate::chrome::bars(&h.ctx), crate::chrome::Bars::COMPACT);
    }

    fn harness() -> Harness<'static, Studio> {
        let path =
            std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(Some(path), None),
            );
        // As it starts outside tests: the Agent in the left dock.
        h.state_mut().dock.reveal(PanelId::Agent);
        h.run_steps(3);
        h
    }

    fn drag(h: &mut Harness<'_, Studio>, from: Pos2, to: Pos2) {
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
    }

    /// Objects of several stitch types: a tile after the others says so,
    /// in place of settings they don't share. Any type one of them can
    /// take can be picked, for all that can.
    #[test]
    fn several_stitch_types_say_so_until_one_is_picked() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
            <path id="line_run" d="M5 50 L60 50" fill="none" stroke="#00c000" stroke-width="0.5"/>
            <rect id="one_fill" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="two_contour" x="25" y="5" width="15" height="15" fill="#00a000"/>
        </svg>"##;
        for compact in [true, false] {
            let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
            let mut h = compact_harness(PanelId::Stitch, doc);
            h.state_mut().prefs.compact = compact;
            h.run_steps(60);
            let at = |h: &Harness<'_, Studio>, name: &str| {
                h.state().names.iter().position(|n| n.starts_with(name)).unwrap()
            };
            let (line, one, two) = (at(&h, "line"), at(&h, "one"), at(&h, "two"));
            let kind = |h: &Harness<'_, Studio>, i: usize| h.state().doc.shapes[i].params.kind;
            // The panel's tiles: (name, whether it's lit, whether it can be
            // picked).
            let tile = |h: &Harness<'_, Studio>, name: &str| {
                let dock = h.state().canvas_rect.max.x;
                h.query_all_by_label(name)
                    .filter(|n| n.rect().left() > dock && n.rect().height() > 50.0)
                    .map(|n| {
                        let lit = n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
                        (n.rect(), lit)
                    })
                    .next()
            };
            let click = |h: &mut Harness<'_, Studio>, name: &str| {
                let c = tile(h, name).unwrap_or_else(|| panic!("no {name}")).0.center();
                h.hover_at(c);
                h.run_steps(2);
                h.drag_at(c);
                h.run_steps(1);
                h.drop_at(c);
                h.run_steps(8);
            };
            let text = |h: &Harness<'_, Studio>, what: &str| {
                h.query_all_by_role(egui::accesskit::Role::Label)
                    .any(|n| n.accesskit_node().value().is_some_and(|v| v.contains(what)))
            };
            h.state_mut().set_selection(&[one, two]);
            h.run_steps(8);
            let (last, lit) = tile(&h, "Multiple").expect("it says so");
            assert!(lit && !tile(&h, "Fill").unwrap().1 && !tile(&h, "Contour").unwrap().1);
            for k in ["Fill", "Satin", "Run", "Contour", "Blanket"] {
                let r = tile(&h, k).unwrap().0;
                assert!(r.top() < last.top() - 1.0 || r.right() <= last.left(), "{k} is before it");
                assert_eq!(r.size(), last.size());
            }
            assert!(!text(&h, "Spacing") && !text(&h, "Showing"));
            assert!(h.query_by_label("Reset to Defaults").is_none());
            assert_eq!(h.query_by_label("More").is_some(), compact);
            // It isn't a type to pick.
            let undo = h.state().undo.len();
            click(&mut h, "Multiple");
            assert_eq!(h.state().undo.len(), undo);
            // One is, for both, in one step: then their settings show.
            click(&mut h, "Fill");
            assert_eq!((kind(&h, one), kind(&h, two)), (Some(Kind::Fill), Some(Kind::Fill)));
            assert_eq!(h.state().undo.len(), undo + 1);
            assert!(tile(&h, "Multiple").is_none() && tile(&h, "Fill").unwrap().1);
            assert!(text(&h, "Spacing") && !text(&h, "Showing"));
            assert!(h.query_by_label("Reset to Defaults").is_some());
            // With a line, which can't be a fill, first or not: a fill can
            // still be picked, for the shape.
            h.state_mut().doc.shapes[one].params.kind = Some(Kind::Contour);
            for sel in [[line, one], [one, line]] {
                h.state_mut().doc.shapes[one].params.kind = Some(Kind::Contour);
                h.state_mut().set_selection(&sel);
                h.run_steps(8);
                assert!(tile(&h, "Multiple").is_some());
                click(&mut h, "Fill");
                assert_eq!((kind(&h, one), kind(&h, line)), (Some(Kind::Fill), Some(Kind::Run)));
                assert!(tile(&h, "Multiple").is_some(), "they're two types still");
            }
            click(&mut h, "Run");
            assert_eq!((kind(&h, one), kind(&h, line)), (Some(Kind::Run), Some(Kind::Run)));
            assert!(tile(&h, "Multiple").is_none());
        }
    }

    /// Objects of one stitch type: a setting they share shows its value,
    /// and one they don't, a question mark, whatever's under More. Setting
    /// that sets all of them, to what the first one has too. What's one
    /// object's (Sewing, Trim, Connect) shows for one alone.
    #[test]
    fn settings_that_differ_are_question_marks_until_theyre_set() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::{NodeT, Queryable};
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
            <rect id="a_fill_angle=10" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="b_fill_angle=20_pull=0.5" x="25" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="c_contour" x="45" y="5" width="15" height="15" fill="#0000c0"/>
            <rect id="d_contour" x="65" y="5" width="15" height="15" fill="#0000c0"/>
            <rect id="e_satin" x="5" y="30" width="30" height="3" fill="#00a000"/>
            <rect id="f_satin" x="5" y="40" width="30" height="3" fill="#00a000"/>
        </svg>"##;
        for (compact, narrower) in [(true, false), (false, false), (false, true)] {
            let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
            let mut h = compact_harness(PanelId::Stitch, doc);
            h.state_mut().prefs.compact = compact;
            h.run_steps(60);
            if narrower {
                let edge = Pos2::new(h.state().canvas_rect.max.x, 400.0);
                h.hover_at(edge);
                h.run_steps(2);
                h.drag_at(edge);
                h.run_steps(2);
                h.hover_at(edge + Vec2::new(150.0, 0.0));
                h.run_steps(4);
                h.drop_at(edge + Vec2::new(150.0, 0.0));
                h.run_steps(20);
            }
            let wide = 968.0 - h.state().canvas_rect.max.x;
            let what = format!("compact {compact}, {wide} wide");
            let at = |h: &Harness<'_, Studio>, name: &str| {
                h.state().names.iter().position(|n| n == name).unwrap_or_else(|| {
                    panic!("no {name} in {:?}", h.state().names)
                })
            };
            let param = |h: &Harness<'_, Studio>, i: usize| h.state().doc.shapes[i].params.clone();
            // How many question marks the panel has (as text).
            let marks = |h: &Harness<'_, Studio>| {
                let dock = h.state().canvas_rect.max.x;
                h.query_all(egui_kittest::kittest::By::new())
                    .filter(|n| n.accesskit_node().value().is_some_and(|v| v == theme::MIXED))
                    .filter(|n| n.rect().left() > dock)
                    .count()
            };
            let shown = |h: &Harness<'_, Studio>, label: &str| {
                let dock = h.state().canvas_rect.max.x;
                h.query_all_by_role(Role::Label)
                    .filter(|n| n.rect().left() > dock)
                    .any(|n| n.accesskit_node().value().is_some_and(|v| v == label))
            };
            let press = |h: &mut Harness<'_, Studio>, c: Pos2| {
                h.hover_at(c);
                h.run_steps(2);
                h.drag_at(c);
                h.run_steps(1);
                h.drop_at(c);
                h.run_steps(6);
            };
            let (a, b) = (at(&h, "a"), at(&h, "b"));
            h.state_mut().set_selection(&[a, b]);
            h.run_steps(10);
            let undo = h.state().undo.len();
            // The angle, and the pull that's under More.
            assert!(marks(&h) >= 2, "{what}: {} marks", marks(&h));
            assert!(shown(&h, "Pull comp."), "{what}");
            assert!(!shown(&h, "Sewing") && !shown(&h, "Connect"), "{what}");
            assert_eq!(h.state().undo.len(), undo, "showing them changes nothing");

            // Contours: the option that's the first one's already.
            let (c, d) = (at(&h, "c"), at(&h, "d"));
            h.state_mut().doc.shapes[d].params.spiral = Some(true);
            let doc = h.state().doc.clone();
            h.state_mut().stable = doc;
            h.state_mut().set_selection(&[c, d]);
            h.run_steps(10);
            let undo = h.state().undo.len();
            let dock = h.state().canvas_rect.max.x;
            let rings = h
                .query_all_by_label("Rings")
                .map(|n| n.rect())
                .find(|r| r.left() > dock)
                .unwrap_or_else(|| panic!("{what}: no Rings"));
            press(&mut h, rings.center());
            assert_eq!(param(&h, d).spiral, None, "{what}: rings, as the first is");
            assert_eq!(h.state().undo.len(), undo + 1, "{what}");

            // Satins: a checkbox, checked for all whichever had it.
            let (e, f) = (at(&h, "e"), at(&h, "f"));
            for first_on in [true, false] {
                h.state_mut().doc.shapes[e].params.short_stitches = Some(first_on);
                h.state_mut().doc.shapes[f].params.short_stitches = Some(!first_on);
                let doc = h.state().doc.clone();
            h.state_mut().stable = doc;
                h.state_mut().set_selection(&[e, f]);
                h.run_steps(10);
                let undo = h.state().undo.len();
                let node = h.get_by_role_and_label(Role::CheckBox, "Short stitches");
                node.scroll_to_me();
                h.run_steps(10);
                let r = h.get_by_role_and_label(Role::CheckBox, "Short stitches").rect();
                press(&mut h, r.center());
                for i in [e, f] {
                    assert!(param(&h, i).short_stitches_on(), "{what}: {first_on}");
                }
                assert_eq!(h.state().undo.len(), undo + 1, "{what}");
            }

            // One object: its Sewing rows are there.
            h.state_mut().doc.shapes[a].params.trim = Some(true);
            h.state_mut().set_selection(&[a]);
            h.run_steps(10);
            assert!(shown(&h, "Sewing") && shown(&h, "Connect"), "{what}");
            assert_eq!(marks(&h), 0, "{what}: one is never mixed");
            h.state_mut().set_selection(&[a, b]);
            h.run_steps(10);
            assert!(!shown(&h, "Sewing"), "{what}: even with one set");
        }
    }

    /// A fill's underlay is the fabric's, or the parts picked, in its rows
    /// or (a narrow panel) under one menu; for several, all of theirs.
    #[test]
    fn a_fills_underlay_is_automatic_or_picked() {
        use egui::accesskit::{Role, Toggled};
        use egui_kittest::kittest::{NodeT, Queryable};
        use fill_underlay::{ROWS, WALK};
        for compact in [false, true] {
            let mut h = compact_harness(PanelId::Stitch, three_red_squares());
            h.state_mut().prefs.compact = compact;
            h.state_mut().prefs.set_fold("more-stitch", true);
            h.state_mut().set_selection(&[0]);
            h.run_steps(20);
            let asked = |h: &Harness<'_, Studio>, i: usize| {
                let p = &h.state().doc.shapes[i].params;
                (p.underlay, p.fill_underlay)
            };
            let menu = |h: &mut Harness<'_, Studio>, says: &str| {
                if h.query_by_role_and_label(Role::CheckBox, "Automatic").is_some() {
                    return;
                }
                let find = |h: &Harness<'_, Studio>| {
                    h.query_all_by_role(Role::ComboBox)
                        .find(|n| n.accesskit_node().value().as_deref() == Some(says))
                        .map(|n| n.rect())
                };
                h.query_all_by_role(Role::ComboBox)
                    .find(|n| n.accesskit_node().value().as_deref() == Some(says))
                    .unwrap_or_else(|| panic!("no menu says {says}"))
                    .scroll_to_me();
                h.run_steps(10);
                let c = find(h).unwrap().center();
                h.hover_at(c);
                h.run_steps(2);
                h.drag_at(c);
                h.run_steps(1);
                h.drop_at(c);
                h.run_steps(8);
            };
            let click = |h: &mut Harness<'_, Studio>, name: &str| {
                h.get_by_role_and_label(Role::CheckBox, name).scroll_to_me();
                h.run_steps(10);
                h.get_by_role_and_label(Role::CheckBox, name).click();
                h.run_steps(6);
            };
            let on = |h: &Harness<'_, Studio>, name: &str| {
                let n = h.get_by_role_and_label(Role::CheckBox, name);
                n.accesskit_node().toggled() == Some(Toggled::True)
            };
            menu(&mut h, "Automatic");
            assert!(on(&h, "Automatic") && on(&h, "Rows") && !on(&h, "Edge walk"));
            let undo = h.state().undo.len();
            click(&mut h, "Edge walk");
            assert_eq!(asked(&h, 0), (None, Some(WALK | ROWS)), "compact {compact}");
            assert_eq!(h.state().undo.len(), undo + 1);
            assert!(!on(&h, "Automatic"));
            click(&mut h, "Rows");
            click(&mut h, "Edge walk");
            assert_eq!(asked(&h, 0), (None, Some(0)), "none");
            click(&mut h, "Automatic");
            assert_eq!(asked(&h, 0), (None, None));
            // Off, as a file can say it: no part's on, and one turns it on.
            h.state_mut().doc.shapes[0].params.underlay = Some(false);
            h.run_steps(6);
            assert!(!on(&h, "Automatic") && !on(&h, "Rows"));
            click(&mut h, "Rows");
            assert_eq!(asked(&h, 0), (None, Some(ROWS)));
            h.key_press(egui::Key::Escape);
            h.run_steps(6);
            // Two, with different ones: Automatic is for both.
            h.state_mut().doc.shapes[1].params.fill_underlay = Some(WALK);
            let doc = h.state().doc.clone();
            h.state_mut().stable = doc;
            h.state_mut().set_selection(&[0, 1]);
            h.run_steps(10);
            menu(&mut h, theme::MIXED);
            click(&mut h, "Automatic");
            assert_eq!((asked(&h, 0).1, asked(&h, 1).1), (None, None), "compact {compact}");
        }
    }

    /// A number typed for a mixed setting is for all of them, the first
    /// one's own number too; left as it was, it's for none.
    #[test]
    fn a_mixed_number_is_typed_for_all() {
        for width in [320.0, 200.0] {
            let set = std::rc::Rc::new(std::cell::Cell::new(false));
            let seen = set.clone();
            let mut h = egui_kittest::Harness::builder()
                .with_size(Vec2::new(width, 100.0))
                .build_ui_state(
                    move |ui, v: &mut f64| {
                        let label = ui.label("Number").id;
                        let (r, it) = theme::number_of(ui, v, true, " mm", |d| d.range(0.0..=9.0));
                        r.labelled_by(label);
                        seen.set(seen.get() || it);
                    },
                    4.0,
                );
            use egui_kittest::kittest::Queryable;
            for (typed, want) in [(None, None), (Some("4"), Some(4.0)), (Some("2.5"), Some(2.5))] {
                set.set(false);
                let c = h.get_by_role(egui::accesskit::Role::SpinButton).rect().center();
                h.hover_at(c);
                h.run_steps(2);
                h.drag_at(c);
                h.run_steps(1);
                h.drop_at(c);
                h.run_steps(3);
                if let Some(t) = typed {
                    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
                    h.event(egui::Event::Text(t.into()));
                    h.run_steps(2);
                }
                h.key_press(egui::Key::Enter);
                h.run_steps(4);
                assert_eq!(set.get().then_some(*h.state()), want, "{typed:?}");
            }
        }
    }

    /// Layers and Sequence, tabs of one group, have one icon between them
    /// in a strip: it opens the one that was in front, stays lit for
    /// either, and takes them both when it's dragged. Apart, they've one
    /// each.
    #[test]
    fn layers_and_sequence_have_one_icon_while_theyre_tabs() {
        let mut h = harness();
        h.state_mut().dock.iconic = [false, true];
        h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
        h.run_steps(4);
        let both = "Layers · Sequence";
        assert_eq!(h.query_all_by_label(both).count(), 1);
        assert!(h.query_by_label("Layers").is_none() && h.query_by_label("Sequence").is_none());
        h.get_by_label(both).click();
        h.run_steps(8);
        assert_eq!(h.state().dock_ui.flyout, Some(PanelId::Sequence), "the one that was in front");
        // Over to the other: it's still the same icon's, which shuts it.
        h.get_by_label("Layers tab").click();
        h.run_steps(8);
        let group = h.state().dock.lead_of(PanelId::Objects);
        assert_eq!(h.state().dock.active[group.index()], Some(PanelId::Objects));
        h.get_by_label(both).click();
        h.run_steps(8);
        assert_eq!(h.state().dock_ui.flyout, None);
        h.get_by_label(both).click();
        h.run_steps(8);
        assert_eq!(h.state().dock_ui.flyout, Some(PanelId::Objects), "and opens it again");
        h.get_by_label(both).click();
        h.run_steps(8);
        // Dragged out over the canvas: both, still together.
        let from = h.get_by_label(both).rect().center();
        drag(&mut h, from, Pos2::new(700.0, 500.0));
        let dock = &h.state().dock;
        assert_eq!(dock.place_of(PanelId::Objects), Place::Float);
        assert_eq!(dock.place_of(PanelId::Sequence), Place::Float);
        assert_eq!(dock.lead_of(PanelId::Objects), dock.lead_of(PanelId::Sequence));
        // Apart in the strip: one each.
        let mut h = harness();
        h.state_mut().dock.iconic = [false, true];
        h.state_mut().dock.separate(PanelId::Sequence);
        h.run_steps(4);
        assert!(h.query_by_label(both).is_none());
        assert!(h.query_by_label("Layers").is_some() && h.query_by_label("Sequence").is_some());
    }

    #[test]
    fn docks_collapse_to_icons_with_flyouts() {
        let mut h = harness();
        // Right dock's » collapses it; there are two (one per dock).
        let n = h.query_all_by_label("Collapse to Icons").count();
        assert_eq!(n, 2);
        h.state_mut()
            .run_action(crate::commands::Action::IconicPanels);
        h.run_steps(2);
        assert!(h.state().dock.iconic[1]);
        assert!(h.query_by_label("Stitch panel").is_none(), "only icons now");
        h.get_by_label("Stitch").click();
        h.run_steps(2);
        assert_eq!(h.state().dock_ui.flyout, Some(PanelId::Stitch));
        h.get_by_label("Stitch panel"); // flown out beside the strip
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        assert_eq!(h.state().dock_ui.flyout, None);
        h.get_by_label("Expand Panels").click();
        h.run_steps(2);
        assert!(!h.state().dock.iconic[1]);
    }

    #[test]
    fn panels_drag_between_docks_and_out_to_float() {
        let mut h = harness();
        // Threads, dragged by its header onto the canvas, floats.
        let header = h.get_by_label("Threads panel").rect();
        let canvas = h.state().canvas_rect.center();
        drag(&mut h, header.center(), canvas);
        assert_eq!(
            h.state().dock.place_of(PanelId::Threads),
            Place::Float,
            "floated"
        );
        h.get_by_label("Threads panel");
        // Document, dragged into the left dock above the Agent.
        h.state_mut().dock.reveal(PanelId::Agent);
        h.run_steps(3);
        let header = h.get_by_label("Document panel").rect();
        let agent = h.get_by_label("Agent panel").rect();
        // (Its top edge: on the header itself it would join the Agent as a tab.)
        drag(
            &mut h,
            header.center(),
            agent.left_top() + Vec2::new(60.0, 3.0),
        );
        assert_eq!(h.state().dock.place_of(PanelId::Document), Place::Left);
        let left = h.state().panels_in(Place::Left);
        let d = left.iter().position(|&p| p == PanelId::Document).unwrap();
        let i = left.iter().position(|&p| p == PanelId::Agent).unwrap();
        assert!(d < i, "{left:?}");
        // The Agent stays at the bottom, the Document above it.
        h.run_steps(30);
        let doc = h.get_by_label("Document panel").rect();
        let agent = h.get_by_label("Agent panel").rect();
        assert!(doc.top() < agent.top(), "{doc:?} {agent:?}");
        // The floating one docks again from its menu.
        h.get_by_label("Threads menu").click();
        h.run_steps(2);
        h.get_by_label("Dock Right").click();
        h.run_steps(2);
        assert_eq!(h.state().dock.place_of(PanelId::Threads), Place::Right);
        // Reset puts everything back.
        h.state_mut()
            .run_action(crate::commands::Action::ResetPanels);
        h.run_steps(2);
        assert_eq!(h.state().dock.place_of(PanelId::Document), Place::Right);
    }

    /// A floating panel moves anywhere over the canvas, even where its
    /// empty dock would be, without docking; at the window's edge the dock
    /// opens for it to drop into.
    #[test]
    fn a_new_agent_panel_floats_in_the_canvass_lower_left() {
        let mut h = harness();
        let s = h.state_mut();
        s.dock.place[PanelId::Agent.index()] = Place::Float;
        s.dock.float_at[PanelId::Agent.index()] = IN_THE_CORNER;
        s.dock.hidden[PanelId::Agent.index()] = false;
        h.run_steps(3);
        let whole = |h: &Harness<'_, Studio>| {
            let id = egui::Id::unique(("float-panel", PanelId::Agent.index()));
            h.ctx.memory(|m| m.area_rect(id)).unwrap()
        };
        let panel = whole(&h);
        let canvas = h.state().canvas_rect;
        let gap = theme::space::M;
        // (The frame reaches a little past the panel's own rect.)
        assert!((panel.left() - (canvas.left() + gap)).abs() < 4.0, "{panel:?} {canvas:?}");
        assert!((panel.bottom() - (canvas.bottom() - gap)).abs() < 4.0, "{panel:?} {canvas:?}");
        // Moved, it stays where it was put.
        let from = h.get_by_label("Agent panel").rect().left_top() + Vec2::new(120.0, 12.0);
        drag(&mut h, from, from + Vec2::new(200.0, -100.0));
        assert!(h.state().dock.float_at[PanelId::Agent.index()].is_finite());
        assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Float);
        let moved = whole(&h);
        assert!((moved.left() - (panel.left() + 200.0)).abs() < 4.0, "{moved:?}");
        // Collapsed, it shrinks down to its header: its bottom stays put.
        h.state_mut().dock.collapsed[PanelId::Agent.index()] = true;
        h.run_steps(3);
        let collapsed = whole(&h);
        assert!(collapsed.height() < 60.0, "{collapsed:?}");
        assert!((collapsed.bottom() - moved.bottom()).abs() < 4.0, "{collapsed:?} {moved:?}");
        // Its top edge drags it taller; its bottom stays put.
        h.state_mut().dock.collapsed[PanelId::Agent.index()] = false;
        h.run_steps(3);
        let before = whole(&h);
        let edge = Pos2::new(before.center().x, before.top() + 1.0);
        drag(&mut h, edge, edge - Vec2::new(0.0, 100.0));
        let taller = whole(&h);
        assert!((taller.height() - before.height() - 100.0).abs() < 6.0, "{before:?} {taller:?}");
        assert!((taller.bottom() - before.bottom()).abs() < 2.0, "{before:?} {taller:?}");
        assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Float, "not moved");
        // Dragged down low and expanded: it stops at the canvas's bottom,
        // not over the bar under it.
        let from = h.get_by_label("Agent panel").rect().left_top() + Vec2::new(120.0, 12.0);
        drag(&mut h, from, from + Vec2::new(0.0, 600.0));
        h.state_mut().dock.collapsed[PanelId::Agent.index()] = false;
        h.run_steps(3);
        let low = whole(&h);
        assert!(low.bottom() <= h.state().canvas_rect.bottom() + 1.0, "{low:?}");
    }

    #[test]
    fn the_left_dock_button_shows_only_with_something_in_the_dock() {
        let mut h = harness();
        h.state_mut().dock.hidden[PanelId::Agent.index()] = false;
        h.run_steps(2);
        assert!(h.query_by_label("Show or Hide Layers").is_some(), "the Agent's docked");
        h.state_mut().dock.move_panel(PanelId::Agent, Place::Float, None);
        h.run_steps(2);
        assert!(h.query_by_label("Show or Hide Layers").is_none(), "floating: nothing to show");
    }

    #[test]
    fn an_empty_dock_opens_only_at_the_windows_edge() {
        let mut h = harness();
        // The Agent, alone in the left dock, floated: that dock is empty.
        let header = h.get_by_label("Agent panel").rect().left_top() + Vec2::new(120.0, 12.0);
        let canvas = h.state().canvas_rect.center();
        drag(&mut h, header, canvas);
        assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Float);
        assert!(h.state().panels_in(Place::Left).is_empty());
        // Over where the dock was: it stays floating.
        let grab = |h: &Harness<'_, Studio>| {
            h.get_by_label("Agent panel").rect().left_top() + Vec2::new(120.0, 12.0)
        };
        let from = grab(&h);
        let near = Pos2::new(crate::chrome::Bars::STANDARD.tools + 150.0, from.y);
        drag(&mut h, from, near);
        assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Float, "not docked");
        assert!(!h.state().dock_shown(Place::Left));
        // Over the right dock, which has panels: still floating.
        // Over the right dock, its right edge just inside the window.
        let from = grab(&h);
        let w = h.get_by_label("Agent panel").rect().width();
        let window = h.ctx.content_rect().right();
        // (Low down, in a panel's body: on a header it would join as a tab.)
        let header = h.get_by_label("Document panel").rect();
        let to = Pos2::new(window - 10.0 - w + 120.0, header.bottom() + 120.0);
        drag(&mut h, from, to);
        assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Float, "not docked right");
        // Past the window's right side: that dock is offered.
        let from = grab(&h);
        drag(&mut h, from, to + Vec2::new(60.0, 0.0));
        assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Right, "docked right");
        // Back out to float, for the left side.
        let from = grab(&h);
        let canvas = h.state().canvas_rect.center();
        drag(&mut h, from, canvas);
        assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Float);
        // Its left edge over the tool strip, the pointer still well inside
        // the canvas: into the dock.
        let from = grab(&h);
        let over = Pos2::new(crate::chrome::Bars::STANDARD.tools + 120.0 - 20.0, 300.0);
        drag(&mut h, from, over);
        assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Left, "docked");
    }

    #[test]
    fn panels_combine_into_tabs_and_come_apart() {
        let mut h = harness();
        // Threads dropped on the Stitch panel's header joins it as a tab.
        let threads = h.get_by_label("Threads panel").rect();
        let stitch = h.get_by_label("Stitch panel").rect();
        drag(
            &mut h,
            threads.center(),
            stitch.center() + Vec2::new(0.0, 4.0),
        );
        assert_eq!(h.state().dock.lead_of(PanelId::Threads), PanelId::Stitch);
        assert_eq!(
            h.state().dock.active[PanelId::Stitch.index()],
            Some(PanelId::Threads)
        );
        assert!(
            !h.state()
                .panels_in(Place::Right)
                .contains(&PanelId::Threads)
        );
        // Two tabs, Threads in front; click Stitch's tab to switch.
        assert!(h.query_by_label("Threads tab").is_some());
        h.get_by_label("Stitch tab").click();
        h.run_steps(2);
        assert_eq!(
            h.state().dock.active[PanelId::Stitch.index()],
            Some(PanelId::Stitch)
        );
        // Dragging the group's header moves both; to the left dock.
        let header = h.get_by_label("Stitch panel").rect();
        let agent = h.get_by_label("Agent panel").rect();
        drag(
            &mut h,
            header.right_center() - Vec2::new(60.0, 0.0),
            agent.left_top() + Vec2::new(60.0, 3.0),
        );
        assert_eq!(h.state().dock.place_of(PanelId::Stitch), Place::Left);
        assert_eq!(h.state().dock.place_of(PanelId::Threads), Place::Left);
        // Dragging a tab out takes just that panel, here onto the canvas.
        let tab = h.get_by_label("Threads tab").rect();
        let canvas = h.state().canvas_rect.center();
        drag(&mut h, tab.center(), canvas);
        assert_eq!(h.state().dock.lead_of(PanelId::Threads), PanelId::Threads);
        assert_eq!(h.state().dock.place_of(PanelId::Threads), Place::Float);
        assert_eq!(h.state().dock.place_of(PanelId::Stitch), Place::Left);
        assert!(
            h.query_by_label("Stitch tab").is_none(),
            "a group of one is a plain panel"
        );
    }

    #[test]
    fn issues_open_from_the_status_bar() {
        let mut h = harness();
        let id = egui::Id::unique("issues-popover");
        assert!(!egui::Popup::is_id_open(&h.ctx, id));
        h.get_by_label("Issues").click();
        h.run_steps(2);
        assert!(egui::Popup::is_id_open(&h.ctx, id));
        assert!(h.query_by_label("No problems found.").is_some());
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        // A problem shows in the list, and Window > Issues opens it.
        h.state_mut().run_tool(
            "set_object",
            &serde_json::json!({ "object": "sun", "kind": "satin" }),
        );
        h.run_steps(3);
        assert!(!h.state().issues.is_empty());
        egui::Popup::close_id(&h.ctx, id);
        h.state_mut()
            .run_action(crate::commands::Action::ShowIssues);
        h.run_steps(3);
        assert!(egui::Popup::is_id_open(&h.ctx, id));
        assert!(h.query_by_label("No problems found.").is_none());
        // Its whole row selects the object it's about.
        h.state_mut().set_selection(&[]);
        h.run_steps(2);
        h.get_by_label("Issue: sun").click();
        h.run_steps(2);
        let sun = h.state().names.iter().position(|n| n == "sun").unwrap();
        assert_eq!(h.state().sel_indices(), vec![sun]);
    }

    #[test]
    fn a_layout_from_before_the_agent_panel_moves_objects_right() {
        let file =
            std::env::temp_dir().join(format!("zigzag-old-panels-{}.json", std::process::id()));
        std::fs::write(
            &file,
            r#"{"left":true,"right":true,"panels":{"Objects":{"place":"left"},"Issues":{"place":"left"},"Stitch":{"place":"right"}},"order":["Objects","Issues","Stitch","Transform"]}"#,
        )
        .unwrap();
        let d = DockState::load_from(Some(file.clone()));
        assert_eq!(d.place_of(PanelId::Objects), Place::Right);
        assert_eq!(d.order[0], PanelId::Objects);
        assert_eq!(d.place_of(PanelId::Agent), Place::Left);
        assert!(d.visible(PanelId::Agent) || cfg!(test));
        // Saved again, it's a layout with the Agent: left as it is.
        let mut d = d;
        d.move_panel(PanelId::Objects, Place::Left, None);
        d.save();
        let e = DockState::load_from(Some(file.clone()));
        assert_eq!(e.place_of(PanelId::Objects), Place::Left);
        // The panel is called Layers now, and layouts still know it by the
        // name they were saved with.
        assert_eq!(PanelId::Objects.title(), "Layers");
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(
            saved.contains("\"Objects\"") && !saved.contains("Layers"),
            "{saved}"
        );
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_docked_panels_bottom_edge_sets_its_height_and_a_double_click_fits_it_again() {
        let path =
            std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1040.0))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(Some(path), None),
            );
        // (Layers in front, as this is about its list.)
        h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
        h.state_mut().select_index(Some(0));
        h.run_steps(8);
        // (Each panel's edge is at its foot: where one is says how tall
        // the panels above it are.)
        let edge = |h: &Harness<'_, Studio>, panel: &str| {
            let r = h.get_by_label(&format!("{panel} panel height")).rect();
            Pos2::new(r.center().x, r.bottom() - 2.0)
        };
        let (layers, stitch) = (edge(&h, "Layers"), edge(&h, "Stitch"));
        assert_eq!(h.state().dock.heights, [None; N], "as tall as what's in them");
        // The Layers list, dragged taller: the panels below move down.
        drag(&mut h, layers, layers + Vec2::new(0.0, 80.0));
        assert!((edge(&h, "Layers").y - layers.y - 80.0).abs() < 1.5);
        assert!((edge(&h, "Stitch").y - stitch.y - 80.0).abs() < 1.5);
        assert!(h.state().dock.heights[PanelId::Objects.index()].is_some());
        // And shorter than its rows: it scrolls, down to a least height.
        let at = edge(&h, "Layers");
        drag(&mut h, at, at - Vec2::new(0.0, 2000.0));
        assert_eq!(
            h.state().dock.heights[PanelId::Objects.index()],
            Some(PANEL_MIN_H)
        );
        // A panel of settings, dragged shorter, scrolls in what it's given…
        let (top, at) = (edge(&h, "Stitch").y, edge(&h, "Transform"));
        let whole = at.y - top;
        drag(&mut h, at, at - Vec2::new(0.0, 60.0));
        assert!((edge(&h, "Transform").y - top - (whole - 60.0)).abs() < 1.5);
        // …and dragged longer, is no taller than what's in it.
        let at = edge(&h, "Transform");
        drag(&mut h, at, at + Vec2::new(0.0, 600.0));
        assert!((edge(&h, "Transform").y - top - whole).abs() < 1.5);
        // The Stitch panel is held at one height, and takes any: shorter,
        // and taller than what's in it.
        let (top, at) = (edge(&h, "Layers").y, edge(&h, "Stitch"));
        let whole = at.y - top;
        drag(&mut h, at, at - Vec2::new(0.0, 120.0));
        assert!((edge(&h, "Stitch").y - top - (whole - 120.0)).abs() < 1.5);
        let at = edge(&h, "Stitch");
        drag(&mut h, at, at + Vec2::new(0.0, 300.0));
        assert!((edge(&h, "Stitch").y - top - (whole + 180.0)).abs() < 1.5);
        // A double click on an edge: as tall as what's in it again.
        let at = edge(&h, "Layers");
        h.hover_at(at);
        h.run_steps(1);
        for _ in 0..2 {
            for pressed in [true, false] {
                h.event(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
                h.run_steps(1);
            }
        }
        h.run_steps(3);
        assert_eq!(h.state().dock.heights[PanelId::Objects.index()], None);
        assert!((edge(&h, "Layers").y - layers.y).abs() < 1.5);
    }

    #[test]
    fn a_layout_from_before_the_sequence_panel_has_it_where_layers_is() {
        let file = std::env::temp_dir()
            .join(format!("zigzag-no-sequence-{}.json", std::process::id()));
        std::fs::write(
            &file,
            r#"{"left":true,"right":true,"panels":{"Objects":{"place":"left"},"Agent":{"place":"left"},"Stitch":{"place":"right"}},"order":["Agent","Objects","Stitch","Transform"]}"#,
        )
        .unwrap();
        let d = DockState::load_from(Some(file.clone()));
        let _ = std::fs::remove_file(&file);
        assert_eq!(d.place_of(PanelId::Objects), Place::Left);
        // A tab of Layers, in the dock Layers is in (not the one it would
        // start in): shown, and parted from it, it's there.
        assert_eq!(d.lead_of(PanelId::Sequence), PanelId::Objects);
        assert_eq!(d.place_of(PanelId::Sequence), Place::Left);
    }

    #[test]
    fn the_sequence_tab_is_as_tall_as_the_layers_list_was_made() {
        let path =
            std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
        let mut s = Studio::with_file(Some(path), Some(0));
        s.dock.move_panel(PanelId::Objects, Place::Right, None);
        s.dock.heights[PanelId::Objects.index()] = Some(243.0);
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 900.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        // (Layers in front, as this is about its list.)
        h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
        h.run_steps(8);
        let edge = |h: &Harness<'_, Studio>, panel: &str| {
            h.get_by_label(&format!("{panel} panel height")).rect()
        };
        let layers = edge(&h, "Layers");
        // The Sequence tab is the same list as it's sewn: the panel stays
        // the height its edge was dragged to (the panels under it don't
        // move), though the list has a bar more for each color block.
        h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
        h.run_steps(8);
        let sequence = edge(&h, "Sequence");
        assert!(
            (sequence.bottom() - layers.bottom()).abs() < 1.5,
            "{} then {}",
            layers.bottom(),
            sequence.bottom()
        );
    }

    #[test]
    fn a_set_height_holds_low_in_a_dock_and_near_all_of_a_panel_takes_all_of_it() {
        let path =
            std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
        let mut s = Studio::with_file(Some(path), Some(0));
        // The Layers list under the other panels, past the foot of the
        // window (the dock scrolls to it), and set taller than its rows.
        s.dock.move_panel(PanelId::Objects, Place::Right, None);
        s.dock.heights[PanelId::Objects.index()] = Some(243.0);
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 940.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        // (Layers in front, as this is about its list.)
        h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
        h.run_steps(8);
        let foot = |h: &Harness<'_, Studio>, panel: &str| {
            h.get_by_label(&format!("{panel} panel height"))
                .rect()
                .bottom()
        };
        let above = *h
            .state()
            .panels_in(Place::Right)
            .iter()
            .rev()
            .nth(1)
            .unwrap();
        let top = foot(&h, above.title());
        assert!(top > 500.0, "low in the dock: {top}");
        assert!(
            (foot(&h, "Layers") - top - HEADER_H - 243.0).abs() < 1.5,
            "{} under {top}",
            foot(&h, "Layers")
        );
        // A panel of settings dragged a little short of all of it: all of
        // it, fitted to what's in it (it doesn't scroll for a few points).
        let panel = h.get_by_label("Transform panel height").rect();
        let at = Pos2::new(panel.center().x, panel.bottom() - 2.0);
        drag(&mut h, at, at - Vec2::new(0.0, 8.0));
        assert_eq!(h.state().dock.heights[PanelId::Transform.index()], None);
        assert!((foot(&h, "Transform") - panel.bottom()).abs() < 1.5);
        // And well short of it: that height, scrolling.
        drag(&mut h, at, at - Vec2::new(0.0, 60.0));
        assert!(h.state().dock.heights[PanelId::Transform.index()].is_some());
        assert!((foot(&h, "Transform") - (panel.bottom() - 60.0)).abs() < 1.5);
        // A height from when there was more in the panel (another
        // selection, another design): no taller than what's in it now.
        h.state_mut().dock.heights[PanelId::Transform.index()] = Some(2000.0);
        h.run_steps(4);
        assert!((foot(&h, "Transform") - panel.bottom()).abs() < 1.5);
    }

    #[test]
    fn the_stitch_panel_is_one_height_whichever_layer_is_selected() {
        // The badge: a run, a satin and two fills, each with its own
        // settings (a satin's twice as many as a fill's).
        let path =
            std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1200.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(Some(path), Some(0)),
            );
        h.run_steps(6);
        let foot = |h: &Harness<'_, Studio>, panel: &str| {
            h.get_by_label(&format!("{panel} panel height"))
                .rect()
                .bottom()
        };
        let kinds: std::collections::HashSet<Kind> = h
            .state()
            .doc
            .shapes
            .iter()
            .filter_map(|s| s.params.kind)
            .collect();
        assert!(kinds.len() >= 2, "{kinds:?}");
        // (A fill first: the panel is as tall as a fill's settings, once
        // it has laid one's out.)
        let fill = (0..h.state().doc.shapes.len())
            .find(|&i| h.state().doc.shapes[i].params.kind.unwrap_or(Kind::Fill) == Kind::Fill)
            .expect("a fill");
        h.state_mut().select_index(Some(fill));
        h.run_steps(6);
        // All of a fill's settings are in it: nothing to scroll.
        let k = PanelId::Stitch.index();
        let all = h.state().dock_ui.natural[k];
        let held = h.state().dock_ui.stitch_fill_h[h.state().stitch_rows_shown()].expect("measured");
        assert!(all + PANEL_EDGE <= held && held < all + PANEL_EDGE + 2.5, "{all} in {held}");
        let (stitch, under) = (foot(&h, "Stitch"), foot(&h, "Transform"));
        for i in 0..h.state().doc.shapes.len() {
            h.state_mut().select_index(Some(i));
            h.run_steps(4);
            assert!((foot(&h, "Stitch") - stitch).abs() < 0.5, "layer {i}: {} was {stitch}", foot(&h, "Stitch"));
            assert!((foot(&h, "Transform") - under).abs() < 0.5, "layer {i}: {} was {under}", foot(&h, "Transform"));
        }
        // The height it's given is the one it keeps, for every layer.
        // (Given here, not dragged: a drag near all of what's in it for
        // the layer selected takes that, which is another test's.)
        h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(held - 100.0);
        for i in 0..h.state().doc.shapes.len() {
            h.state_mut().select_index(Some(i));
            h.run_steps(4);
            assert!((foot(&h, "Stitch") - (stitch - 100.0)).abs() < 0.5, "layer {i}");
        }
        // A double click on its edge: the height it began with.
        h.state_mut().dock.heights[PanelId::Stitch.index()] = None;
        h.run_steps(4);
        assert!((foot(&h, "Stitch") - stitch).abs() < 0.5);
        // Several stitch types: only as tall as the types, nothing cut
        // off or left empty, and back to its height for one of them. (And
        // whatever height it's been given, unless that's shorter.)
        let other = (0..h.state().doc.shapes.len())
            .find(|&i| h.state().doc.shapes[i].params.kind.unwrap_or(Kind::Fill) != Kind::Fill)
            .expect("another type");
        let edge = |h: &Harness<'_, Studio>| {
            let r = h.get_by_label("Stitch panel height").rect();
            Pos2::new(r.center().x, r.bottom() - 2.0)
        };
        let mut fitted = None;
        for given in [None, Some(held + 150.0), Some(held), Some(150.0)] {
            h.state_mut().dock.heights[k] = given;
            h.state_mut().set_selection(&[fill, other]);
            h.run_steps(8);
            let now = foot(&h, "Stitch");
            let want = *fitted.get_or_insert(now);
            if given == Some(150.0) {
                assert!(now < want - 50.0, "as short as it was made: {now}, {want}");
                continue;
            }
            assert!((now - want).abs() < 1.5, "{given:?}: {now}, {want}");
            assert!(now < stitch - 80.0, "{given:?}: {now}, {stitch}");
            let last = h
                .query_all_by_label("Multiple")
                .map(|n| n.rect())
                .max_by(|a, b| a.bottom().total_cmp(&b.bottom()))
                .expect("what says so");
            assert!(now > last.bottom() && now < last.bottom() + 30.0, "{now}: {last:?}");
            // Its edge dragged longer keeps what it's been given.
            let at = edge(&h);
            drag(&mut h, at, at + Vec2::new(0.0, 60.0));
            assert_eq!(h.state().dock.heights[k], given);
            h.state_mut().set_selection(&[fill]);
            h.run_steps(8);
            let want = stitch + given.map_or(0.0, |g| g - held);
            assert!((foot(&h, "Stitch") - want).abs() < 1.5, "{given:?}: {}", foot(&h, "Stitch"));
            let now = h.state().dock_ui.stitch_fill_h[h.state().stitch_rows_shown()];
            assert_eq!(now, Some(held), "a fill's is still a fill's");
        }
        // Made too short for them, and dragged long again: fitted.
        let at = edge(&h);
        drag(&mut h, at, at + Vec2::new(0.0, 400.0));
        assert_eq!(h.state().dock.heights[k], None);
        // The same type, it's the one height again. (Any can be a run.)
        h.state_mut().set_kind_selected(Kind::Run);
        h.run_steps(8);
        assert!((foot(&h, "Stitch") - stitch).abs() < 1.5, "{}", foot(&h, "Stitch"));
        // With nothing selected it's only as tall as its one line.
        h.state_mut().set_selection(&[]);
        h.run_steps(6);
        assert!(foot(&h, "Stitch") < stitch - 200.0);
    }

    #[test]
    fn panel_layout_is_remembered() {
        let file = std::env::temp_dir().join(format!("zigzag-panels-{}.json", std::process::id()));
        let mut d = DockState::load_from(Some(file.clone()));
        assert!(d.visible(PanelId::Lettering) && d.left);
        d.toggle(PanelId::Lettering);
        d.collapsed[PanelId::Document.index()] = true;
        d.left = false;
        d.move_panel(PanelId::Threads, Place::Float, None);
        d.float_at[PanelId::Threads.index()] = Pos2::new(500.0, 200.0);
        d.move_panel(PanelId::Document, Place::Left, Some(PanelId::Objects));
        d.iconic = [false, true];
        d.left = false;
        d.join_tab(PanelId::Transform, PanelId::Stitch);
        assert!(!d.layers_sewing_order);
        d.layers_sewing_order = true;
        assert!((d.sequence_commands, d.layers_commands) == (false, false));
        (d.sequence_commands, d.layers_commands) = (true, false);
        d.heights[PanelId::Objects.index()] = Some(240.0);
        d.save();
        let e = DockState::load_from(Some(file.clone()));
        assert!(e.layers_sewing_order);
        assert!((e.sequence_commands, e.layers_commands) == (true, false));
        assert_eq!(e.heights[PanelId::Objects.index()], Some(240.0));
        assert_eq!(e.heights[PanelId::Stitch.index()], None, "and the rest fit");
        assert_eq!(e.place_of(PanelId::Threads), Place::Float);
        assert_eq!(
            e.float_at[PanelId::Threads.index()],
            Pos2::new(500.0, 200.0)
        );
        assert_eq!(e.place_of(PanelId::Document), Place::Left);
        let at = |p: PanelId| e.order.iter().position(|&q| q == p).unwrap();
        assert!(
            at(PanelId::Document) < at(PanelId::Objects),
            "{:?}",
            e.order
        );
        assert_eq!(e.iconic, [false, true]);
        assert!(!e.visible(PanelId::Lettering));
        assert!(e.collapsed(PanelId::Document));
        assert!(!e.left && e.right);
        assert_eq!(
            e.lead_of(PanelId::Transform),
            PanelId::Stitch,
            "tab groups too"
        );
        assert_eq!(e.active[PanelId::Stitch.index()], Some(PanelId::Transform));
        let _ = std::fs::remove_file(file);
    }

    /// A finger on a touch screen: the touch, and the pointer it stands for.
    fn finger(h: &mut Harness<'_, Studio>, phase: egui::TouchPhase, pos: Pos2) {
        use egui::{Event, TouchDeviceId, TouchId, TouchPhase};
        h.event(Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(0),
            phase,
            pos,
            force: None,
        });
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        match phase {
            TouchPhase::Start => {
                h.event(Event::PointerMoved(pos));
                h.event(button(true));
            }
            TouchPhase::Move => h.event(Event::PointerMoved(pos)),
            TouchPhase::End | TouchPhase::Cancel => {
                h.event(button(false));
                h.event(Event::PointerGone);
            }
        }
        h.run_steps(1);
    }

    /// A finger drags `by` from `from`, in steps.
    fn finger_drag(h: &mut Harness<'_, Studio>, from: Pos2, by: Vec2) {
        use egui::TouchPhase;
        finger(h, TouchPhase::Start, from);
        for k in 1..=6 {
            finger(h, TouchPhase::Move, from + by * (k as f32 / 6.0));
        }
        finger(h, TouchPhase::End, from + by);
        h.run_steps(2);
    }

    #[test]
    fn a_finger_takes_hold_of_a_docks_edge_a_little_off_it() {
        let mut h = Harness::builder()
            .with_size(Vec2::new(1180.0, 820.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.state_mut().dock.toggle(PanelId::Agent);
        h.run_steps(2);
        let mid = h.state().canvas_rect.center().y;
        // A touch anywhere: from then on it's a touch screen.
        let c = h.state().canvas_rect.center();
        finger_drag(&mut h, c, Vec2::ZERO);
        assert!(touch_screen(&h.ctx));
        // 9 points in from each dock's edge: past egui's 3 for a mouse,
        // inside a finger's 12. (Not out over the canvas, which takes the
        // touches there: it's on top.)
        let canvas = h.state().canvas_rect;
        finger_drag(
            &mut h,
            Pos2::new(canvas.right() + 9.0, mid),
            Vec2::new(-60.0, 0.0),
        );
        // (As with a mouse, the edge goes to where the finger is.)
        let wider = h.state().canvas_rect;
        assert_eq!(
            wider.right(),
            canvas.right() + 9.0 - 60.0,
            "the right dock is wider: {canvas:?} → {wider:?}"
        );
        finger_drag(
            &mut h,
            Pos2::new(wider.left() - 9.0, mid),
            Vec2::new(60.0, 0.0),
        );
        let both = h.state().canvas_rect;
        assert_eq!(
            both.left(),
            wider.left() - 9.0 + 60.0,
            "the left dock is wider: {wider:?} → {both:?}"
        );
        assert_eq!(h.state().doc.shapes.len(), 0, "nothing drawn");
    }

    #[test]
    fn a_mouse_keeps_egui_s_narrow_edge() {
        let mut h = Harness::builder()
            .with_size(Vec2::new(1180.0, 820.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.run_steps(2);
        assert!(!touch_screen(&h.ctx), "no grabbers with a mouse");
        let canvas = h.state().canvas_rect;
        let from = Pos2::new(canvas.right() + 9.0, canvas.center().y);
        h.hover_at(from);
        h.run_steps(1);
        h.drag_at(from);
        h.run_steps(1);
        h.hover_at(from - Vec2::new(60.0, 0.0));
        h.run_steps(1);
        h.drop_at(from - Vec2::new(60.0, 0.0));
        h.run_steps(2);
        assert_eq!(h.state().canvas_rect, canvas, "9 points off isn't the edge");
    }

    #[test]
    fn every_panel_fits_the_right_dock_at_its_narrowest() {
        use egui_kittest::kittest::NodeT;
        // Each panel alone, with nothing selected and with a fill and a
        // satin selected: nothing in it reaches past the dock's margin.
        // (A dock doesn't widen for what's in it: what didn't fit would be
        // cut off at its edge.)
        let badge = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/badge.svg");
        let size = Vec2::new(1180.0, 820.0);
        // (And text, whose settings are the Lettering panel's.)
        let mut texts = Studio::with_file(None, None);
        let r = texts.run_mcp_call("add_text", &serde_json::json!({ "text": "CAMP", "size_mm": 15.0 }));
        assert!(!r.is_error);
        let texts = texts.doc.clone();
        for (text, sel) in [(false, None), (false, Some(0)), (false, Some(2)), (false, Some(3)), (true, Some(0))] {
            for only in ALL {
                let mut s = Studio::with_file((!text).then(|| badge.clone()), sel);
                s.prefs.advanced = true;
                if text {
                    s.set_document(texts.clone());
                    s.set_selection(&[0]);
                }
                for p in ALL {
                    s.dock.hidden[p.index()] = p != only;
                }
                let mut h = Harness::builder()
                    .with_size(size)
                    .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
                h.run_steps(3);
                // The dock's edge, dragged as far right as it goes.
                let edge = Pos2::new(h.state().canvas_rect.max.x + 1.0, 400.0);
                let to = edge + Vec2::new(200.0, 0.0);
                h.hover_at(edge);
                h.run_steps(1);
                h.drag_at(edge);
                h.run_steps(1);
                h.hover_at(to);
                h.run_steps(1);
                h.drop_at(to);
                h.run_steps(3);
                let dock = h.state().canvas_rect.max.x;
                // (Nothing to show: no dock.)
                if size.x - dock < 100.0 {
                    continue;
                }
                let most = crate::app::RIGHT_DOCK_NARROWEST + 20.0;
                assert!(size.x - dock < most, "at its narrowest: {}", size.x - dock);
                for n in h.root().query_all(egui_kittest::kittest::by()) {
                    let node = n.accesskit_node();
                    let Some(b) = node.bounding_box() else {
                        continue;
                    };
                    // (A panel's scroll bar is in the margin, where it's meant
                    // to be.)
                    if (b.x0 as f32) < dock
                        || b.y0 < 60.0
                        || b.y0 > 780.0
                        || node.role() == egui::accesskit::Role::ScrollBar
                    {
                        continue;
                    }
                    assert!(
                        b.x1 as f32 <= size.x - 12.0,
                        "{only:?} (selected {sel:?}): {:?} {:?} reaches {:.0}, past the dock's margin",
                        node.role(),
                        node.label(),
                        b.x1
                    );
                }
            }
        }
    }

    #[test]
    fn a_panel_opened_in_a_flyout_shows_all_of_itself() {
        use egui_kittest::kittest::NodeT;
        let badge = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/badge.svg");
        let flyout = |h: &Harness<'_, Studio>| {
            h.ctx
                .memory(|m| m.area_rect(egui::Id::unique("panel-flyout")))
                .expect("the flyout is open")
        };
        let open = |collapsed: bool| {
            // The right dock as icons, a fill selected (the Stitch panel's
            // settings are long).
            let mut s = Studio::with_file(Some(badge.clone()), Some(3));
            s.dock.iconic = [false, true];
            s.dock.collapsed[PanelId::Stitch.index()] = collapsed;
            let mut h = Harness::builder()
                .with_size(Vec2::new(1180.0, 820.0))
                .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
            h.run_steps(3);
            h.get_by_label("Stitch").click();
            h.run_steps(30);
            h
        };
        let full = flyout(&open(false));
        let mut h = open(true);
        let shut = flyout(&h);
        assert!(shut.height() < 40.0, "just its header: {shut:?}");
        // Opened in the flyout: as tall as it is opened in the first place.
        h.get_by_label("Stitch panel").click();
        h.run_steps(30);
        let opened = flyout(&h);
        assert!(full.height() > 200.0, "{full:?}");
        assert_eq!(opened, full, "all of the panel, not a scroll of it");
        let header = h
            .get_by_label("Stitch panel")
            .accesskit_node()
            .bounding_box()
            .unwrap();
        assert!(
            (header.x1 - header.x0) as f32 >= opened.width() - 2.0,
            "the header as wide as the flyout: {header:?} in {opened:?}"
        );
        // And back.
        h.get_by_label("Stitch panel").click();
        h.run_steps(30);
        assert_eq!(flyout(&h), shut);
    }

    #[test]
    fn the_stitch_types_fit_in_one_row_at_the_default_width() {
        use egui_kittest::kittest::NodeT;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1180.0, 820.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.run_steps(3);
        let top = |h: &Harness<'_, Studio>, label: &str| {
            h.get_by_label(label)
                .accesskit_node()
                .bounding_box()
                .unwrap()
                .y0
        };
        // (The last ones under "…", which is in the row too.)
        assert_eq!(top(&h, "Fill"), top(&h, "More Stitch Types"), "one row");
        assert!(h.query_by_label("Motif").is_none());
    }

    #[test]
    fn reset_panels_puts_the_docks_back_to_the_widths_they_start_at() {
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 900.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.run_steps(3);
        // (The dock starts 8 points past where the canvas ends.)
        let width = |h: &Harness<'_, Studio>| 1400.0 - (h.state().canvas_rect.max.x + 8.0);
        assert!((width(&h) - crate::app::RIGHT_DOCK_START).abs() < 1.5, "{}", width(&h));
        // Its edge dragged: wider, and it stays so.
        // (Beside the Layers list, clear of the foot of any panel: there
        // the few points of a panel's own edge, for its height, are on top.)
        let edge = Pos2::new(h.state().canvas_rect.max.x + 8.0, 150.0);
        drag(&mut h, edge, edge - Vec2::new(60.0, 0.0));
        assert!(width(&h) > crate::app::RIGHT_DOCK_START + 40.0, "{}", width(&h));
        h.state_mut().run_action(crate::commands::Action::ResetPanels);
        h.run_steps(3);
        assert!((width(&h) - crate::app::RIGHT_DOCK_START).abs() < 1.5, "{}", width(&h));
    }

    #[test]
    fn stitch_types_that_dont_fit_are_behind_more() {
        use egui_kittest::kittest::NodeT;
        let mut h = Harness::builder()
            .with_size(Vec2::new(240.0, 200.0))
            .build_ui(|ui| { crate::widgets::stitch_type_guide(ui, true, &mut Vec::new()); });
        h.run_steps(2);
        // One row: the first ones, then "…"; the last ones behind it.
        assert!(h.query_by_label("Motif").is_none());
        let row = |h: &Harness<'_>, l: &str| h.get_by_label(l).accesskit_node().bounding_box().unwrap().y0;
        assert_eq!(row(&h, "Fill"), row(&h, "More Stitch Types"));
        h.get_by_label("More Stitch Types").click();
        h.run_steps(2);
        assert!(h.query_by_label("Motif").is_some(), "all of them");
        h.get_by_label("Fewer Stitch Types").click();
        h.run_steps(2);
        assert!(h.query_by_label("Motif").is_none());
    }

    /// With them all showing, a stitch type dragged along the row moves
    /// there (and the order is every stitch type, kept for the whole app).
    #[test]
    fn a_stitch_type_dragged_along_the_row_moves() {
        let mut order: Vec<Kind> = Vec::new();
        let mut h = Harness::builder()
            .with_size(Vec2::new(600.0, 200.0))
            .build_ui_state(
                |ui, order: &mut Vec<Kind>| {
                    crate::widgets::stitch_type_guide(ui, true, order);
                },
                std::mem::take(&mut order),
            );
        h.run_steps(2);
        let at = |h: &Harness<'_, Vec<Kind>>, l: &str| h.get_by_label(l).rect().center();
        let (from, to) = (at(&h, "Motif"), at(&h, "Fill") - Vec2::new(10.0, 0.0));
        h.event(egui::Event::PointerMoved(from));
        h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.run_steps(1);
        for k in 1..=8 {
            h.event(egui::Event::PointerMoved(from + (to - from) * (k as f32 / 8.0)));
            h.run_steps(1);
        }
        h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.run_steps(2);
        let order = h.state();
        assert_eq!(order.first(), Some(&Kind::Motif), "{order:?}");
        assert_eq!(order.len(), crate::widgets::ALL_KINDS.len(), "every stitch type");
        assert!(at(&h, "Motif").x < at(&h, "Fill").x);
    }

    #[test]
    fn with_auto_adjust_off_every_stitch_type_shows() {
        let mut h = Harness::builder()
            .with_size(Vec2::new(240.0, 200.0))
            .build_ui(|ui| { crate::widgets::stitch_type_guide(ui, false, &mut Vec::new()); });
        h.run_steps(2);
        assert!(h.query_by_label("Motif").is_some(), "on another row");
        assert!(h.query_by_label("More Stitch Types").is_none());
    }

    #[test]
    fn a_forms_rows_are_one_line_each_in_a_flyout() {
        use egui_kittest::kittest::NodeT;
        // The Stitch panel in a flyout (narrower than the dock), a satin
        // selected: Underlay's checkboxes, too many for a line, are a menu.
        let badge = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/badge.svg");
        let mut s = Studio::with_file(Some(badge), Some(2));
        s.prefs.advanced = true;
        s.dock.iconic = [false, true];
        let mut h = Harness::builder()
            .with_size(Vec2::new(1180.0, 900.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(3);
        h.get_by_label("Stitch").click();
        h.run_steps(3);
        let menu = |value: &str| {
            h.query_all_by_role(egui::accesskit::Role::ComboBox)
                .find(|n| n.accesskit_node().value().as_deref() == Some(value))
                .map(|n| n.rect())
        };
        assert!(h.query_by_label("Center").is_none(), "in the menu");
        let underlay = menu("Automatic").expect("Underlay's menu");
        let curves = h.get_by_label("Short stitches").rect();
        let gap = curves.top() - underlay.bottom();
        assert!((0.0..16.0).contains(&gap), "Curves just under it: {underlay:?} {curves:?}");
        // A label is level with its controls.
        let role = |label: &str, role: egui::accesskit::Role| {
            h.query_all_by_label(label)
                .find(|n| n.accesskit_node().role() == role)
                .and_then(|n| n.accesskit_node().bounding_box())
                .unwrap_or_else(|| panic!("{label}"))
        };
        let sewing = role("Sewing", egui::accesskit::Role::Label);
        let start = role("Start", egui::accesskit::Role::Button);
        let mid = |r: egui::accesskit::Rect| (r.y0 + r.y1) / 2.0;
        assert!(
            (mid(sewing) - mid(start)).abs() < 4.0,
            "Sewing beside Start: {sewing:?} {start:?}"
        );
    }

    #[test]
    fn a_window_s_panel_scrolls_under_its_header() {
        use egui_kittest::kittest::NodeT;
        // A short window: the Stitch panel's settings, in a flyout, are
        // taller than the room for them.
        let badge = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/badge.svg");
        let mut s = Studio::with_file(Some(badge), Some(2));
        s.prefs.advanced = true;
        s.dock.iconic = [false, true];
        let mut h = Harness::builder()
            .with_size(Vec2::new(1180.0, 600.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(3);
        h.get_by_label("Stitch").click();
        h.run_steps(4);
        let at = |h: &Harness<'_, Studio>, label: &str| {
            h.get_by_label(label)
                .accesskit_node()
                .bounding_box()
                .unwrap()
        };
        let flyout = h
            .ctx
            .memory(|m| m.area_rect(egui::Id::unique("panel-flyout")))
            .unwrap();
        let header = at(&h, "Stitch panel");
        let last = at(&h, "Reset to Defaults");
        assert!(
            last.y0 as f32 > flyout.bottom(),
            "the settings run on past the flyout: {last:?} {flyout:?}"
        );
        // Scrolled to the end: the header is where it was, the end in sight.
        h.get_by_label("Reset to Defaults").scroll_to_me();
        h.run_steps(4);
        assert_eq!(at(&h, "Stitch panel"), header, "the header stays put");
        let last = at(&h, "Reset to Defaults");
        assert!(
            (last.y1 as f32) <= flyout.bottom() && last.y0 > header.y1,
            "the end shows under the header: {last:?} {flyout:?}"
        );
    }

    /// Text selected, Lettering's above the other panels but for Layers at
    /// the top, which doesn't move: as panels, and as icons.
    #[test]
    fn lettering_opens_under_layers() {
        use PanelId::{Lettering, Objects, Sequence, Stitch};
        let mut h = harness();
        let spec = zigzag::document::TextSpec { text: "HI".into(), ..Default::default() };
        let text = h.state_mut().add_lettering(&spec, (0.0, 0.0)).unwrap();
        h.state_mut().set_selection(&[]);
        h.run_steps(4);
        let top = |h: &Harness<'_, Studio>, n: usize| -> Vec<PanelId> {
            h.state().panels_in(Place::Right).into_iter().take(n).collect()
        };
        assert_eq!(top(&h, 2), [Objects, Stitch]);
        // (By the group's height handle: Layers and its tab have one.)
        let foot = |h: &Harness<'_, Studio>, title: &str| {
            h.get_by_label(&format!("{title} panel height")).rect().bottom()
        };
        // (Sequence is the tab in front, at first.)
        let tab = |h: &Harness<'_, Studio>| h.get_by_label("Sequence panel").rect().top();
        let layers = tab(&h);
        h.state_mut().set_selection(&[text]);
        h.run_steps(8);
        assert_eq!(top(&h, 3), [Objects, Lettering, Stitch]);
        assert_eq!(tab(&h), layers, "it didn't move");
        let feet = ["Sequence", "Lettering", "Stitch"].map(|p| foot(&h, p));
        assert!(feet[0] < feet[1] && feet[1] < feet[2], "{feet:?}");
        assert_eq!(
            h.state().panels_flat_in(Place::Right)[..3],
            [Objects, Sequence, Lettering],
            "the icons too"
        );
        // Layers as Sequence's tab is there as well.
        let dock = &mut h.state_mut().dock;
        dock.tab_of[Sequence.index()] = None;
        dock.tab_of[Objects.index()] = Some(Sequence);
        dock.order = vec![Sequence];
        dock.order.extend(ALL.into_iter().filter(|&p| p != Sequence));
        assert_eq!(top(&h, 3), [Sequence, Lettering, Stitch]);
        // With Layers not at the top, or not there, Lettering's first.
        let dock = &mut h.state_mut().dock;
        dock.tab_of = [None; N];
        dock.tab_of[Sequence.index()] = Some(Objects);
        dock.order = vec![Stitch];
        dock.order.extend(ALL.into_iter().filter(|&p| p != Stitch));
        assert_eq!(top(&h, 3), [Lettering, Stitch, Objects]);
        let dock = &mut h.state_mut().dock;
        dock.order = ALL.to_vec();
        dock.hidden[Objects.index()] = true;
        dock.hidden[Sequence.index()] = true;
        assert_eq!(top(&h, 2), [Lettering, Stitch]);
        // Put above Layers, it stays there.
        let dock = &mut h.state_mut().dock;
        dock.hidden[Objects.index()] = false;
        dock.order = vec![Lettering];
        dock.order.extend(ALL.into_iter().filter(|&p| p != Lettering));
        assert_eq!(top(&h, 2), [Lettering, Objects]);
    }

    /// Reset Panels brings the others back, and leaves the Agent panel
    /// open or closed, as it was.
    #[test]
    fn reset_panels_leaves_the_agent_open_or_closed() {
        for hidden in [true, false] {
            let mut d = DockState::default();
            d.hidden[PanelId::Agent.index()] = hidden;
            d.hidden[PanelId::Stitch.index()] = true;
            d.place[PanelId::Agent.index()] = Place::Right;
            d.reset_layout();
            assert_eq!(d.hidden[PanelId::Agent.index()], hidden);
            assert_eq!(d.place_of(PanelId::Agent), default_place(PanelId::Agent));
            assert!(!d.hidden[PanelId::Stitch.index()]);
        }
    }

    /// In the Compact layout, a panel floating or opened from its icon is
    /// as narrow as the dock's, its settings one line each and fitted.
    #[test]
    fn a_panel_out_of_the_docks_is_compact_too() {
        use egui_kittest::kittest::NodeT;
        let badge = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/badge.svg");
        for (id, title) in [
            (PanelId::Stitch, "Stitch"),
            (PanelId::Objects, "Layers"),
            (PanelId::Transform, "Transform"),
            (PanelId::Document, "Document"),
            (PanelId::Threads, "Threads"),
        ] {
            for flyout in [false, true] {
                let mut widths = Vec::new();
                for compact in [false, true] {
                    let mut s = Studio::with_file(Some(badge.clone()), Some(1));
                    s.prefs.compact = compact;
                    s.dock.tab_of = [None; N];
                    if flyout {
                        s.dock.iconic = [false, true];
                        s.dock.place[id.index()] = Place::Right;
                    } else {
                        s.dock.place[id.index()] = Place::Float;
                    }
                    let mut h = Harness::builder()
                        .with_size(Vec2::new(1180.0, 900.0))
                        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
                    h.run_steps(3);
                    if flyout {
                        h.state_mut().dock_ui.flyout = Some(id);
                    }
                    h.run_steps(6);
                    let b = h
                        .query_all_by_label(&format!("{title} panel"))
                        .next()
                        .unwrap_or_else(|| panic!("no {title}"))
                        .accesskit_node()
                        .bounding_box()
                        .unwrap();
                    widths.push((b.x1 - b.x0) as f32);
                }
                let most = crate::app::RIGHT_DOCK_NARROWEST + 2.0;
                assert!(widths[0] > 250.0 && widths[1] <= most, "{title}, {flyout}: {widths:?}");
            }
        }
        // A float's settings are the narrow dock's: numbers as text, no mm.
        let mut s = Studio::with_file(Some(badge), Some(1));
        s.prefs.compact = true;
        s.dock.place[PanelId::Stitch.index()] = Place::Float;
        assert_eq!(s.window_w(PanelId::Agent), float_w(PanelId::Agent));
        let mut h = Harness::builder()
            .with_size(Vec2::new(1180.0, 900.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(8);
        let with_unit = h
            .query_all_by_role(egui::accesskit::Role::SpinButton)
            .filter(|n| n.rect().left() < h.state().canvas_rect.max.x)
            .filter_map(|n| n.accesskit_node().value())
            .filter(|v| v.ends_with(" mm"))
            .count();
        assert_eq!(with_unit, 0);
    }

    /// Transform's reference point is always on X and Y's line, and the
    /// lock on W and H's, whatever the dock's width, the unit and the
    /// numbers: none over another or past the panel's edge, and lined up
    /// above each other. As one's typed in, too.
    #[test]
    fn transform_s_icons_are_never_on_a_line_of_their_own() {
        use crate::units::Unit;
        use egui::accesskit::Role;
        use egui_kittest::kittest::{NodeT, Queryable};
        let doc = |x: i32, y: i32, w: i32, h: i32| {
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
                <rect id="one" x="{x}" y="{y}" width="{w}" height="{h}" fill="#c00000"/></svg>"##
            );
            zigzag::document::Document::from_svg(&svg, "t", None).unwrap()
        };
        // (The first as reported; the others as long as they come.)
        let was = crate::units::current();
        for (unit, at) in [
            (Unit::Mm, (8, 8, 84, 84)),
            (Unit::Mm, (-425, -425, 123, 234)),
            (Unit::In, (-425, -425, 123, 234)),
        ] {
            for compact in [false, true] {
                let mut h = compact_harness(PanelId::Transform, doc(at.0, at.1, at.2, at.3));
                h.state_mut().prefs.compact = compact;
                h.state_mut().dock.units = unit;
                crate::units::set_current(unit);
                h.state_mut().set_selection(&[0]);
                h.run_steps(10);
                let check = |h: &Harness<'_, Studio>, typing: bool| {
                    let dock = h.state().canvas_rect.max.x;
                    let what = format!("{unit:?} {at:?}, {} wide, typing {typing}", 968.0 - dock);
                    let place = |name: &str, role: Option<Role>| {
                        h.query_all_by_label(name)
                            .filter(|n| role.is_none_or(|r| n.accesskit_node().role() == r))
                            .map(|n| n.rect())
                            .find(|r| r.left() > dock)
                            .unwrap_or_else(|| panic!("{what}: no {name}"))
                    };
                    let spin = Some(Role::SpinButton);
                    let lines =
                        [("X", "Y", "Reference point"), ("W", "H", "Keep proportions")];
                    let mut columns = Vec::new();
                    for (first, second, icon) in lines {
                        let (b, icon) = (place(second, spin), place(icon, None));
                        assert!((b.center().y - icon.center().y).abs() < 2.5, "{what}: {b:?} {icon:?}");
                        assert!(b.right() <= icon.left() + 0.5, "{what}: {b:?} {icon:?}");
                        assert!(icon.right() <= 956.5, "{what}: {icon:?}");
                        let a = place(first, spin);
                        assert!((a.center().y - b.center().y).abs() < 2.5, "{what}");
                        assert!(a.right() <= b.left() + 0.5, "{what}: {a:?} {b:?}");
                        columns.push((b.left(), icon.left()));
                        // (The row's label, where it has one.)
                        let label = if first == "X" { "Position" } else { "Size" };
                        let label = h
                            .query_all_by_role(Role::Label)
                            .filter(|n| n.accesskit_node().value().as_deref() == Some(label))
                            .map(|n| n.rect())
                            .find(|r| r.left() > dock);
                        if let Some(l) = label {
                            assert!((l.center().y - b.center().y).abs() < 1.5, "{what}: {l:?} {b:?}");
                        }
                    }
                    // (Rotate's angle is level with its arrows as well.)
                    let angle = place("Rotation angle", spin).center().y;
                    let arrow = place("Rotate Left 90°", None).center().y;
                    assert!((angle - arrow).abs() < 1.5, "{what}: {angle} {arrow}");
                    assert!((columns[0].0 - columns[1].0).abs() < 1.0, "{what}: {columns:?}");
                    assert!((columns[0].1 - columns[1].1).abs() < 1.0, "{what}: {columns:?}");
                };
                // (As the dock starts, there's room for the unit.)
                if !compact && unit == Unit::Mm && at.0 == 8 {
                    let w = h
                        .query_all_by_label("W")
                        .filter_map(|n| n.accesskit_node().value())
                        .next()
                        .unwrap();
                    assert_eq!(w, "W 84.0 mm");
                }
                // From as wide as the dock goes to as narrow.
                let edge = |h: &Harness<'_, Studio>| Pos2::new(h.state().canvas_rect.max.x + 1.0, 400.0);
                let at_edge = edge(&h);
                drag(&mut h, at_edge, at_edge - Vec2::new(400.0, 0.0));
                h.run_steps(4);
                let widest = 968.0 - h.state().canvas_rect.max.x;
                assert!(widest > 400.0, "{widest}");
                // (One drag, 3 points at a time, each as it's drawn.)
                let mut widths = std::collections::BTreeSet::new();
                let mut to = edge(&h);
                h.hover_at(to);
                h.run_steps(2);
                h.drag_at(to);
                h.run_steps(2);
                for _ in 0..110 {
                    to.x += 3.0;
                    h.hover_at(to);
                    h.run_steps(3);
                    check(&h, false);
                    widths.insert((968.0 - h.state().canvas_rect.max.x) as i32);
                }
                h.drop_at(to);
                h.run_steps(4);
                check(&h, false);
                let narrowest = *widths.first().unwrap();
                assert!(narrowest < 205 && widths.len() > 60, "{widths:?}");
                // X being typed in, with more than fits, at a few widths.
                for out in [0.0, 60.0, 50.0, 60.0] {
                    if out > 0.0 {
                        let at_edge = edge(&h);
                        drag(&mut h, at_edge, at_edge - Vec2::new(out, 0.0));
                    }
                    h.run_steps(3);
                    let dock = h.state().canvas_rect.max.x;
                    let x = h
                        .query_all_by_label("X")
                        .filter(|n| n.accesskit_node().role() == Role::SpinButton)
                        .map(|n| n.rect().center())
                        .find(|c| c.x > dock)
                        .unwrap();
                    drag(&mut h, x, x);
                    h.event(egui::Event::Text("-123.456789".into()));
                    h.run_steps(3);
                    check(&h, true);
                    // (Which lets go of the object too.)
                    h.key_press(egui::Key::Escape);
                    h.run_steps(4);
                    h.state_mut().set_selection(&[0]);
                    h.run_steps(6);
                    check(&h, false);
                }
            }
        }
        crate::units::set_current(was);
    }

    #[test]
    fn transform_s_rows_stay_on_one_line_in_a_window() {
        use egui_kittest::kittest::NodeT;
        let badge = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/badge.svg");
        for flyout in [false, true] {
            let mut s = Studio::with_file(Some(badge.clone()), Some(0));
            if flyout {
                s.dock.iconic = [false, true];
            } else {
                s.dock.place[PanelId::Transform.index()] = Place::Float;
            }
            let mut h = Harness::builder()
                .with_size(Vec2::new(1180.0, 900.0))
                .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
            h.run_steps(3);
            if flyout {
                h.get_by_label("Transform").click();
            }
            h.run_steps(4);
            let mid = |label: &str| {
                let b = h
                    .get_by_label(label)
                    .accesskit_node()
                    .bounding_box()
                    .unwrap();
                (b.y0 + b.y1) / 2.0
            };
            for (field, beside) in [("Y", "Reference point"), ("H", "Keep proportions")] {
                assert!(
                    (mid(field) - mid(beside)).abs() < 4.0,
                    "{beside} beside {field} (flyout {flyout})"
                );
            }
        }
    }

    // (The agent's stand-in is a shell script.)
    #[cfg(unix)]
    #[test]
    fn issues_go_to_the_agent_to_fix_when_there_is_one() {
        use crate::agent::{AgentKind, Entry};
        let _env = crate::agent::AGENT_ENV
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut h = harness();
        // A problem: the sun as satin, too wide for it.
        h.state_mut().run_tool(
            "set_object",
            &serde_json::json!({ "object": "sun", "kind": "satin" }),
        );
        h.run_steps(3);
        assert!(!h.state().issues.is_empty());
        h.state_mut()
            .run_action(crate::commands::Action::ShowIssues);
        h.run_steps(3);
        // No MCP server for an agent to work through: no Fix.
        assert!(h.state().mcp.is_none());
        assert!(h.query_by_label("Fix").is_none(), "no agent to fix them");
        // An agent (a stand-in that answers and stops) and the server.
        let dir = std::env::temp_dir().join(format!("tl-fix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("claude");
        std::fs::write(
            &fake,
            "#!/bin/sh\ncat >/dev/null\necho '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"num_turns\":1,\"duration_ms\":1}'\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        unsafe { std::env::set_var("ZIGZAG_CLAUDE", &fake) };
        {
            let s = h.state_mut();
            s.mcp = Some(
                crate::mcp::start(0, crate::tools::tool_specs(), String::new(), || {}).unwrap(),
            );
            s.agent.kind = AgentKind::Claude;
            s.agent.found = [Some(Some(fake.clone())), Some(Some(fake.clone())), Some(Some(fake.clone()))];
            s.agent.prompt = "half a thought".into();
            s.set_selection(&[]);
            // A note pinned on the canvas, not yet sent.
            s.add_note(zigzag::geom::P::new(0.0, 0.0), None);
            s.review.notes[0].text = "longer rays".into();
        }
        h.run_steps(2);
        h.get_by_label("Fix").click();
        h.run_steps(2);
        let sent = h
            .state()
            .agent
            .log
            .iter()
            .find_map(|e| match e {
                Entry::You(t) => Some(t.clone()),
                _ => None,
            })
            .expect("a message to the agent");
        assert!(sent.starts_with("Fix these problems"), "{sent}");
        assert!(sent.contains("1. sun: "), "{sent}");
        let sun = h.state().names.iter().position(|n| n == "sun").unwrap();
        assert_eq!(h.state().sel_indices(), vec![sun], "what it starts on");
        assert_eq!(h.state().agent.prompt, "half a thought", "the draft kept");
        let tab = h.state().session.rec;
        assert_eq!(h.state().review.pending(tab), 1, "the note isn't sent");
        assert!(!sent.contains("longer rays"), "{sent}");
        unsafe { std::env::remove_var("ZIGZAG_CLAUDE") };
        assert!(h.state().agent_showing(), "the conversation in view");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// What a menu of checkboxes says is on: their names, or none.
fn listed<'a>(on: impl Iterator<Item = &'a str>) -> String {
    let on: Vec<&str> = on.collect();
    if on.is_empty() { tr("None").to_string() } else { on.join(", ") }
}

/// A name without what's said after it: "Standard" of "Standard (twill,
/// denim, patches)", "4×4 in" of "4×4 in (100 × 100 mm) · Skitch / PE".
fn before_note(name: &str) -> &str {
    name.split(['(', '（', '·']).next().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(name)
}

/// What's sewn under an object: Automatic (`auto`, if it's that now, `tip`
/// what that is), or any of its `parts` (a bit, its name and what it does;
/// `now` has those sewn), under one menu where there's little room. `many`:
/// the selected objects have different ones (see [`Mixed`]). What was
/// picked: the parts, or none of them picked (Automatic).
fn underlay_rows(
    fm: &mut Form,
    id: &str,
    parts: &[(u8, &str, &str)],
    now: u8,
    auto: bool,
    tip: &str,
    many: bool,
) -> Option<Option<u8>> {
    let automatic = |ui: &mut egui::Ui| {
        let mut on = auto;
        theme::check_of(ui, &mut on, tr("Automatic"), many)
            .on_hover_text(tip)
            .changed()
            .then(|| (!on).then_some(now))
    };
    let each = |ui: &mut egui::Ui| {
        let mut picked = None;
        for &(bit, name, tip) in parts {
            let mut on = now & bit != 0;
            if theme::check_of(ui, &mut on, name, many).on_hover_text(tip).changed() {
                // (Mixed, it's the one part that's clicked: the first
                // object's others aren't shown.)
                let others = if many { 0 } else { now };
                picked = Some(Some(if on { others | bit } else { others & !bit }));
            }
        }
        picked
    };
    if !theme::snug(fm.ui) {
        let a = fm.row(tr("Underlay"), |ui, _| automatic(ui));
        let mut b = None;
        fm.wide(|ui| b = each(ui));
        return a.or(b);
    }
    fm.row(tr("Underlay"), |ui, lid| {
        let said = if many {
            theme::MIXED.to_string()
        } else if auto {
            tr("Automatic").to_string()
        } else {
            listed(parts.iter().filter(|x| now & x.0 != 0).map(|x| x.1))
        };
        let names: Vec<&str> =
            [tr("Automatic")].into_iter().chain(parts.iter().map(|x| x.1)).collect();
        theme::folded(ui, id, lid, &said, &names, |ui| {
            let a = automatic(ui);
            a.or(each(ui))
        })
        .flatten()
    })
}

/// One side of a tile that the selected objects have different ones of.
/// Whether it was set.
fn tile_side_mixed(ui: &mut egui::Ui, v: &mut f64) -> (egui::Response, bool) {
    let mm = crate::units::current().mm();
    let mut shown = *v / mm;
    let (r, set) = theme::number_of(ui, &mut shown, true, "", |d| {
        d.range(1.0 / mm..=50.0 / mm).speed(0.1 / mm)
    });
    if set {
        *v = shown * mm;
    }
    (r, set)
}

/// A [`value_row`] for setting `s` of everything selected (see [`Mixed`]).
#[allow(clippy::too_many_arguments)]
fn set_row(
    fm: &mut Form,
    mixed: &Mixed,
    s: Setting,
    label: &str,
    value: &mut Option<f64>,
    default: f64,
    range: std::ops::RangeInclusive<f64>,
    suffix: &str,
    step: f64,
    tip: &str,
) {
    let many = mixed.has(s);
    let (_, set) =
        theme::value_row_of(fm, label, value, default, range, suffix, step, tip, many);
    mixed.set(s, set);
}

/// Whether one was chosen for setting `s` of everything selected, by
/// `choose`, given whether they've different ones (see [`Mixed`]).
fn mixed_choice(mixed: &Mixed, s: Setting, choose: impl FnOnce(bool) -> bool) -> bool {
    let chosen = choose(mixed.has(s));
    mixed.set(s, chosen);
    chosen
}

/// The motif's rows in the Stitch panel (see `zigzag::stitch::motif`): a
/// picture of it tiled, its size, the distance between copies, the layout,
/// and what won't sew as drawn. `pattern`: on a fill (a patterned fill),
/// else a motif fill.
fn motif_rows(fm: &mut Form, pr: &mut Params, pattern: bool, mixed: &Mixed) {
    let label = if pattern { tr("Pattern") } else { tr("Motif") };
    let remove_tip = if pattern {
        tr("Back to a plain fill")
    } else {
        tr("Take the motif off (it stops sewing)")
    };
    // (Different ones, or some without: they can all be taken off.)
    if mixed.has(Setting::Motif) {
        fm.row(label, |ui, _| {
            caption(ui, theme::MIXED);
            let remove = egui::Button::new(tr("Remove")).small();
            if ui.add(remove).on_hover_text(remove_tip).clicked() {
                mixed.set(Setting::Motif, true);
                pr.motif = None;
                pr.tile = None;
                pr.layout = None;
            }
        });
        return;
    }
    let Some(m) = design::shape_motif(pr) else {
        // A plain fill says nothing of patterns, Advanced or not: there's
        // nothing here to change, and one's made from the Object menu. (A
        // motif fill without its motif sews nothing, so that one says how
        // it gets one.)
        if !pattern {
            let how = tr("None. Draw a small line, select it with this shape, and choose Object › Use as Motif.");
            if theme::snug(fm.ui) {
                // (Said in full, on as many lines as it takes.)
                fm.wide(|ui| {
                    caption(ui, how);
                });
            } else {
                fm.row(label, |ui, _| caption(ui, how));
            }
        }
        return;
    };
    let mut remove = false;
    fm.row(label, |ui, _| {
        // The motif tiled in a little window: what it'll look like.
        // (Beside the button, where that's one line: as wide as there's room for.)
        let w = if theme::snug(ui) {
            (ui.available_width() - theme::small_button_w(ui, tr("Remove"))).clamp(40.0, 120.0)
        } else {
            120.0
        };
        let (r, _) = ui.allocate_exact_size(Vec2::new(w, 48.0), Sense::hover());
        let p = ui.painter_at(r);
        let pal = pal_ui(ui);
        p.rect_stroke(r, 3.0, Stroke::new(1.0, pal.separator), egui::StrokeKind::Inside);
        let k = r.height() as f64 / (m.h.max(m.w) * 2.0);
        let s = Stroke::new(1.2, pal.text);
        for j in -1..4 {
            for i in -1..8 {
                let o = m.layout.offset(m.w, m.h, i, j);
                for l in &m.lines {
                    let pts: Vec<Pos2> = l
                        .iter()
                        .map(|q| {
                            r.left_top()
                                + Vec2::new(((q.x + o.x) * k) as f32, ((q.y + o.y) * k) as f32)
                                + Vec2::splat(4.0)
                        })
                        .collect();
                    p.add(egui::Shape::line(pts, s));
                }
            }
        }
        if ui
            .add(egui::Button::new(tr("Remove")).small())
            .on_hover_text(remove_tip)
            .clicked()
        {
            remove = true;
        }
    });
    if remove {
        pr.motif = None;
        pr.tile = None;
        pr.layout = None;
        return;
    }
    // Size: the motif's longer side, scaled with its tile.
    let lines = pr.motif.clone().unwrap_or_default();
    let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
    for &(x, y) in lines.iter().flatten() {
        lo = (lo.0.min(x), lo.1.min(y));
        hi = (hi.0.max(x), hi.1.max(y));
    }
    let width = (hi.0 - lo.0).max(hi.1 - lo.1);
    let mut size = Some(width);
    let r = value_row(
        fm,
        tr("Size"),
        &mut size,
        width,
        1.0..=30.0,
        " mm",
        0.1,
        tr("How big the motif is (its longer side)"),
    );
    if r.changed()
        && let Some(v) = size
        && width > 1e-6
        && (v - width).abs() > 1e-6
    {
        let k = v.max(0.5) / width;
        let round = |v: f64| (v * 100.0).round() / 100.0;
        pr.motif = Some(
            lines
                .iter()
                .map(|l| {
                    l.iter()
                        .map(|&(x, y)| (round((x - lo.0) * k), round((y - lo.1) * k)))
                        .collect()
                })
                .collect(),
        );
        pr.tile = pr.tile.map(|(w, h)| (round(w * k), round(h * k)));
    }
    fm.row(tr("Tile"), |ui, lid| {
        let (mut w, mut h) = pr.tile.unwrap_or((m.w / 10.0, m.h / 10.0));
        let many_w = mixed.tile_w_mixed();
        let many_h = mixed.tile_h_mixed();
        let many = mixed.has(Setting::Tile);
        let side = |ui: &mut egui::Ui, v: &mut f64, is_mixed: bool| {
            if is_mixed {
                tile_side_mixed(ui, v)
            } else {
                let r = theme::number(ui, crate::units::field_mm(ui, v, 1.0..=50.0, 0.1));
                let set = r.changed();
                (r, set)
            }
        };
        let (a, a_set) = side(ui, &mut w, many_w);
        a.labelled_by(lid)
            .on_hover_text(tr("How far apart the copies are, across"));
        ui.label("×");
        let (b, b_set) = side(ui, &mut h, many_h);
        b.on_hover_text(tr("How far apart the rows of copies are"));
        if a_set {
            mixed.set_tile_axis(0);
            pr.tile = Some((w, h));
        }
        if b_set {
            mixed.set_tile_axis(1);
            pr.tile = Some((w, h));
        }
        if (many || pr.tile.is_some())
            && ui
                .add(egui::Button::new(tr("Fit")).small())
                .on_hover_text(tr("Copies touching: the tile the motif's own size"))
                .clicked()
        {
            mixed.set(Setting::Tile, true);
            pr.tile = None;
        }
    });
    // (`Layout::label` is the library's: translated here.)
    fm.row(tr("Layout"), |ui, lid| {
        let now = pr.layout.unwrap_or_default();
        let many = mixed.has(Setting::Layout);
        let shown = if many { theme::MIXED } else { tr(now.label()) };
        egui::ComboBox::from_id_salt("motif-layout")
            .selected_text(theme::value_text(ui, shown))
            .width(ui.available_width().min(ui.spacing().combo_width))
            .truncate()
            .show_value(ui, |ui| {
                for l in zigzag::stitch::motif::Layout::ALL {
                    if ui.selectable_label(!many && l == now, tr(l.label())).clicked() {
                        mixed.set(Setting::Layout, true);
                        pr.layout = (l != Default::default()).then_some(l);
                    }
                }
            })
            .response
            .labelled_by(lid);
    });
    for problem in zigzag::stitch::motif::problems(&m, pattern, pr.fill_angle().to_radians()) {
        fm.row("", |ui, _| {
            let warn = pal_ui(ui).warning;
            theme::callout_brief(ui, problem.clone(), warn, Icon::Warning, &problem)
        });
    }
}
