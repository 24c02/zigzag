//! Studio app state and panels.

use crate::canvas::{self, DrawOptions, View};
use crate::widgets::*;
use eframe::egui::{self, Color32, Key, Pos2, Rect, Sense, Stroke, Vec2};
use std::path::{Path, PathBuf};
use std::time::Instant;
use zigzag::checks::{self, Issue, Level};
use zigzag::design::{self, Design};
use zigzag::document::{Document, Settings};
use zigzag::geom::{Bounds, P};
use zigzag::params::{Kind, Params};
use zigzag::svg::{Geometry, Shape};
use zigzag::{i18n::tr, tr, trn};

/// The standard hoops, smallest first; any other size is a custom hoop.
/// (id, label, width mm, height mm). The id is the size as files and
/// agents write it.
pub const HOOPS: [(&str, &str, f64, f64); 10] = [
    ("20x60", "1×2.5 in (20 × 60 mm)", 20.0, 60.0),
    ("70x70", "70 × 70 mm · Skitch small frame", 70.0, 70.0),
    (
        "100x100",
        "4×4 in (100 × 100 mm) · Skitch / PE",
        100.0,
        100.0,
    ),
    ("110x110", "110 × 110 mm · Janome A", 110.0, 110.0),
    ("130x180", "5×7 in (130 × 180 mm) · PE800", 130.0, 180.0),
    ("140x200", "140 × 200 mm · Janome B", 140.0, 200.0),
    ("160x260", "6×10 in (160 × 260 mm)", 160.0, 260.0),
    ("200x200", "8×8 in (200 × 200 mm)", 200.0, 200.0),
    ("200x300", "8×12 in (200 × 300 mm)", 200.0, 300.0),
    ("240x360", "9.5×14 in (240 × 360 mm)", 240.0, 360.0),
];

/// The standard hoop of this size, if it is one.
pub fn standard_hoop(
    (w, h): (f64, f64),
) -> Option<&'static (&'static str, &'static str, f64, f64)> {
    HOOPS
        .iter()
        .find(|x| (x.2 - w).abs() < 0.005 && (x.3 - h).abs() < 0.005)
}

/// Typical single-needle home machine speed, for time estimates.
pub const SPM: f64 = 400.0;

/// A way the thread goes from one object to the next: the object it
/// leads to (its uid), the way (from where the thread was to where that
/// object begins), the one it comes from (its uid), whether it's a route
/// kept with the object (or one the planner made), and whether it's sewn
/// in the open.
#[derive(Clone, Debug, PartialEq)]
pub struct Connection {
    pub uid: usize,
    pub from: Option<usize>,
    pub way: Vec<P>,
    pub kept: bool,
    pub open: bool,
}

/// A point of an object's thread route in hand: the object (its uid),
/// which of the route's points (or, pulled out of the middle of a stretch
/// to add one, the place it goes in at), and where it's been dragged to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteDrag {
    pub uid: usize,
    pub k: usize,
    pub insert: bool,
    pub at: P,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Tool {
    Select,
    /// Illustrator's Direct Selection: points, handles and segments.
    Direct,
    /// Lasso (Q): draw a loop round points, or round objects, to select
    /// them.
    Lasso,
    /// Drag to pan the view.
    Hand,
    Angle,
    /// Draw shapes, lines or manual stitches point by point.
    Pen,
    /// Curvature (Shift+`): click points and the curve runs smoothly
    /// through them, with no handles to drag.
    Curvature,
    /// Illustrator's Anchor Point tool (Shift+C): convert points, pull out
    /// or take in handles, bend segments.
    Anchor,
    /// Add Anchor Point (+): click a path's outline to add a point there.
    AddAnchor,
    /// Delete Anchor Point (-): click a point to take it out.
    DeleteAnchor,
    /// Paint a smoothed line (satin or run).
    Brush,
    /// Blob Brush (Shift+B): paint a filled shape, which joins the fills
    /// in the same thread that it touches.
    Blob,
    /// Smooth: drag along a selected path to take the wobble out of it.
    Smooth,
    /// Path Eraser: drag across a selected path to cut that part away.
    PathEraser,
    /// Join: scrub between two open ends to join them.
    Join,
    /// Shape Builder (Shift+M): drag across the parts of overlapping
    /// shapes to make one shape of them; Alt takes a part away.
    ShapeBuilder,
    /// Knife (K): draw a cut across filled shapes.
    Knife,
    /// Rectangle, Ellipse, Polygon, Star and Line.
    Shape,
    /// Rotate (Shift+R): turn the selection about a point you place.
    Rotate,
    Measure,
    /// Eyedropper (E): click an object to give the selection its thread
    /// and stitch settings.
    Eyedropper,
    /// Not a mode: opens the Add Text window.
    Text,
    /// Type on a Path: click a path to put text along it.
    TypeOnPath,
}

impl Tool {
    /// Whether it types text on the canvas.
    pub fn types(self) -> bool {
        matches!(self, Tool::Text | Tool::TypeOnPath)
    }
}

#[derive(Clone, Copy)]
pub enum History {
    Undo,
    Redo,
}

/// Cheap fingerprint of everything editable, compared every frame to detect edits.
pub(crate) type Snap = (Vec<(usize, Params, [u8; 3])>, Settings);

/// How many steps Undo can go back.
pub const UNDO_STEPS: usize = 200;

pub struct Studio {
    pub doc: Document,
    /// The document as of the last completed edit (what undo returns to).
    pub(crate) stable: Document,
    pub design: Design,
    pub issues: Vec<Issue>,
    /// The names of objects delete_object took (outlines with their
    /// shapes): an agent naming one of them again is told it's gone.
    pub deleted_names: Vec<String>,
    /// The line Edit Thread Route made, and the object whose route it is
    /// (their uids): Route Thread Along Path puts it back from that alone.
    pub(crate) route_edit: Option<(usize, usize)>,
    /// A point of a thread route being dragged on the canvas.
    pub(crate) route_drag: Option<RouteDrag>,
    /// The connection in hand (the uid of the object it leads to): shown
    /// in yellow with its points, till something else on the canvas is
    /// clicked or something else is selected (the panels can be used).
    pub(crate) route_active: Option<usize>,
    /// What was selected (uids, sorted) when it was taken in hand.
    route_with: Vec<usize>,
    /// The objects the connection lit on the canvas (in hand, or under
    /// the pointer) goes from and to (their uids): marked in the Layers
    /// and Sequence lists too.
    pub(crate) route_ends: Option<(Option<usize>, usize)>,
    /// The connection under the pointer on the canvas (the uid of the
    /// object it leads to).
    pub(crate) route_hover: Option<usize>,
    /// What `review_design` found other settings would come to, for the
    /// design as it stood (document, revision, trims): see `trim_what_ifs`.
    pub(crate) what_ifs: std::cell::RefCell<Option<((u32, u64, usize), Vec<serde_json::Value>)>>,
    /// The trim settings (over_sewn, connect_mm, blend_mm) the agent turned
    /// on itself, per document (its recovery number): review_design asks it
    /// to undo those where their thread shows, and leaves the person's own
    /// choices (from a card of choices, or the Document panel) alone.
    pub(crate) agent_set: std::collections::HashMap<u32, std::collections::HashSet<&'static str>>,
    /// A card of choices is being applied: what it sets is the person's.
    pub(crate) person_choosing: bool,
    pub names: Vec<String>,
    pub(crate) dirty: bool,
    pub(crate) plan_ms: f64,
    pub modified: bool,

    pub selected: Option<usize>,       // uid
    pub(crate) hovered: Option<usize>, // index
    pub view: View,
    pub canvas_rect: Rect,
    /// The fingers on a touch screen, and whether two of them are moving
    /// the view (see `touch`).
    pub(crate) fingers: crate::touch::Fingers,
    pub(crate) fit_pending: bool,
    pub tool: Tool,
    pub(crate) angle_drag: Option<Pos2>,
    /// Move / scale / rotate gesture in progress.
    pub(crate) drag: Option<crate::layout::Drag>,
    /// Pan instead of moving objects (drag started on empty canvas).
    pub(crate) panning: bool,
    /// The Selection tool's box, dragged out over empty canvas: where it
    /// began and where the pointer is (design units). Let go, what it
    /// touches is selected.
    pub(crate) marquee: Option<(P, P)>,
    /// The last scrolling came from a wheel (which zooms), not a trackpad
    /// (which pans).
    pub(crate) wheel: bool,
    /// Space held (Illustrator's temporary Hand): Some(true) once it panned.
    /// A tap without dragging plays the stitch-out instead.
    pub(crate) space_pan: Option<bool>,
    pub(crate) layout: crate::layout::LayoutState,
    pub(crate) images: crate::reference_images::Images,
    pub(crate) path_edit: crate::path_edit::PathEdit,
    pub(crate) shapes: crate::shapes::ShapeState,
    pub(crate) brush: crate::brush::BrushState,
    pub(crate) trace: Option<crate::trace_ui::TraceUi>,
    pub(crate) snap: crate::snap::SnapState,
    pub(crate) cursor: crate::cursors::CursorState,
    /// Tool group flyouts and torn-off toolbars.
    pub(crate) flyouts: crate::flyout::Flyouts,
    /// A drag with Smooth, Path Eraser or Join.
    pub(crate) gesture: crate::path_tools::Gesture,
    pub(crate) palettes: crate::palettes::Palettes,
    /// File › Open Recent (see `recent.rs`).
    pub(crate) recent: crate::recent::Recent,
    /// The machines to choose from, and the app's (every tab's).
    pub(crate) machines: crate::machines::Machines,
    /// Settings kept for this computer, and the Settings window.
    pub(crate) prefs: crate::settings::Prefs,
    pub(crate) settings_ui: crate::settings::SettingsUi,
    /// The in-app agent (Claude Code or Codex) and its prompt bar.
    pub(crate) agent: crate::agent::AgentState,
    /// Notes pinned for the agent, its turns' before and after, and the
    /// versions it tries (see `review`).
    pub(crate) review: crate::review::Review,
    /// Room taken from the bottom of the canvas for its HUD (none now).
    pub(crate) hud_lift: f32,
    /// Open the issues list (Window › Issues) next frame.
    pub(crate) open_issues: bool,
    /// How many times the stitches were planned (tests check gestures
    /// don't re-plan every frame).
    pub(crate) replans: u64,
    /// The plan on show has had the stitches of objects that went (or are
    /// hidden) taken out of it (`drop_planned`): good to look at until the
    /// next plan, not to sew.
    pub(crate) plan_cut: bool,
    /// What shows under the objects a gesture carries, until their
    /// stitches are planned again (see `backing`).
    pub(crate) backing: Option<crate::backing::Backing>,
    /// What the last plan can lend the next (see `PlanCache`).
    pub(crate) plan_cache: zigzag::design::PlanCache,
    /// An MCP batch is running: edits re-plan once at its end (or before a
    /// step that reads the stitches), not after every step.
    pub(crate) batching: bool,
    /// Planning on a worker thread, for big designs.
    pub(crate) planner: crate::planner::Planner,
    /// An MCP call whose edit is made, its answer waiting for the worker's
    /// plan (see `handle_mcp`).
    pub(crate) mcp_waiting: Option<WaitingCall>,
    /// When the menu bar's states were last brought up to date (egui time).
    pub(crate) menu_synced: f64,
    /// The stitches, tessellated (see `canvas::draw_design_cached`).
    pub(crate) stitch_mesh: std::cell::RefCell<Option<canvas::StitchMesh>>,
    /// The Shapes view's drawings (see `shapes_view`).
    pub(crate) shape_meshes: std::cell::RefCell<crate::shapes_view::ShapeMeshes>,
    /// The stitches drawn by the GPU (None: by the painter, as in tests).
    pub(crate) gpu: Option<std::cell::RefCell<crate::gpu::StitchGpu>>,
    /// Comparing the renderers (`ZIGZAG_BENCH`, see `render_bench`).
    pub(crate) render_bench: Option<crate::render_bench::RenderBench>,
    /// What draws the window, this launch (Settings › General › Renderer).
    pub(crate) renderer: crate::gpu::Renderer,
    /// Screenshots and recordings for the README (`ZIGZAG_CAPTURE`).
    pub(crate) capture: Option<crate::capture::Capture>,
    /// The design's bounds, by the plan they were measured on (the title
    /// bar and the Skitch window ask every frame).
    pub(crate) bounds_memo: std::cell::Cell<Option<(u64, Bounds)>>,
    /// The selected satin's rails, rungs and mean width, worked out once
    /// per version of it rather than every frame.
    pub(crate) satin_memo: std::cell::RefCell<Option<(u64, std::rc::Rc<SatinInfo>)>>,
    /// Last per-frame edit-detection snapshot, avoiding fresh `Snap` clones on idle frames.
    pub(crate) snap_memo: Option<Snap>,
    /// Cached thread connections keyed by `(self.replans, self.doc.rev(), self.doc.shapes.len())`.
    #[allow(clippy::type_complexity)]
    pub(crate) connections_memo:
        std::cell::RefCell<Option<((u64, u64, usize), std::rc::Rc<[Connection]>)>>,
    /// Cached `(stops, stop_blocks)` keyed by `self.replans`.
    #[allow(clippy::type_complexity)]
    pub(crate) stops_memo:
        std::cell::RefCell<Option<(u64, std::rc::Rc<[usize]>, std::rc::Rc<[usize]>)>>,
    /// Cached selection indices and bounds (see `layout::SelMemo`).
    pub(crate) sel_memo: std::cell::RefCell<Option<crate::layout::SelMemo>>,
    /// The thread color picker is open, anchored at this point.
    pub(crate) picker: Option<Pos2>,
    /// The picker is for this object (its uid) rather than the selection:
    /// a shape's outline, opened from the outline's row of the task bar.
    /// Set by [`Studio::open_picker`] alone, which every way of opening
    /// the picker goes through, so one opened for the selection is never
    /// left pointing at an outline; and it holds only while that outline's
    /// shape is what's selected.
    pub(crate) picker_for: Option<usize>,
    pub(crate) lettering: crate::lettering::LetteringState,
    /// Fonts beyond the computer's: the catalogue, downloads, and the
    /// lettering waiting on them.
    pub(crate) font_store: crate::fonts::FontStore,
    pub(crate) view_tools: crate::view_tools::ViewTools,
    pub(crate) dock: crate::dock::DockState,
    /// The panel layout as last written to disk.
    pub(crate) dock_saved: crate::dock::DockState,
    pub(crate) dock_ui: crate::dock::DockUi,
    /// The macOS menu bar (None elsewhere, and in tests).
    pub(crate) native_menu: Option<crate::native_menu::NativeMenu>,
    /// The gaps Connect sews across are lit up on the canvas until then
    /// (while its bar is being dragged, and a moment after).
    pub(crate) bridges_peek: Option<Instant>,
    /// The Document panel shows the hoop's width and height fields: Custom
    /// was chosen (a hoop that isn't a standard one shows them anyway).
    pub(crate) hoop_custom: bool,
    /// An object being renamed in the Layers list: its uid, the name as
    /// typed so far, and whether the field has just appeared (to be given
    /// the keyboard, its text selected).
    pub(crate) renaming: Option<(usize, String, bool)>,

    pub(crate) player: Option<usize>,
    pub(crate) playing: bool,
    pub(crate) speed: f32,
    pub(crate) player_acc: f32,

    pub undo: Vec<Document>,
    pub redo: Vec<Document>,
    /// Incremented whenever `redo` is intentionally cleared (by a committed edit
    /// or document replacement), so `run_tool_caught` knows whether to restore a
    /// moved-out redo stack.
    pub(crate) redo_cleared: u64,
    pub(crate) editing: bool,
    pub(crate) pending_history: Option<History>,
    /// An Open / Save As / Export panel on screen (a sheet on macOS).
    pub(crate) file_dialog: Option<crate::file_dialog::Pending>,

    pub status: String,
    pub(crate) title: String,
    pub mcp: Option<crate::mcp::Server>,
    /// The status bar's MCP chip: recent calls, and why the server is off.
    pub(crate) mcp_ui: crate::mcp_chip::McpUi,
    /// Updates: the latest release, and installing it.
    pub(crate) updater: crate::update::Updater,
    /// Looking for updates by itself (not in tests, nor headless).
    pub(crate) updates_on: bool,
    /// The log of a crash last time that nobody has been told about yet:
    /// the window offering to report it is up.
    pub(crate) crash: Option<std::path::PathBuf>,
    /// The About window is open.
    pub(crate) about: bool,
    /// Keeping the interface at the size Settings says (see `ui_scale`).
    pub(crate) ui_scale: crate::ui_scale::UiScale,
    /// The file agents' tool calls are logged to (none in tests).
    pub(crate) agent_log: crate::agent_log::AgentLog,
    /// The UI context, for waking the window from background work.
    pub egui_ctx: Option<egui::Context>,
    /// The Skitch: the connection, and what was sent to it.
    pub machine: crate::machine::Machine,
    /// Sending over Wi-Fi to a machine on the network.
    pub wlan: crate::wlan::WlanSend,
    /// The stitches as the machine is sewing them, tessellated.
    pub(crate) sew_mesh: std::cell::RefCell<Option<canvas::StitchMesh>>,
    /// Stitches drawn up to a limit (the player, a sew in progress).
    pub(crate) limited_mesh: std::cell::RefCell<Option<canvas::StitchMesh>>,
    /// The Sew window's preview of what's sewn so far.
    pub(crate) preview_sewn_mesh: std::cell::RefCell<Option<canvas::StitchMesh>>,
    /// The Skitch window's picture of the design, tessellated.
    pub(crate) preview_mesh: std::cell::RefCell<Option<canvas::StitchMesh>>,
    /// What's open, kept for next time (see `session.rs`).
    pub(crate) session: crate::session::SessionState,
    /// The documents open in tabs (the one in front is `doc` and the rest
    /// of these fields; see `tabs.rs`).
    pub(crate) tabs: crate::tabs::Tabs,
    /// The density map of the current plan (by plan number).
    pub(crate) density: std::cell::RefCell<Option<(u64, std::rc::Rc<crate::density::DensityMap>)>>,
    /// Files that later launches of ZigZag hand to this window (see
    /// `instance.rs`).
    pub(crate) inbox: Option<crate::instance::Inbox>,
    /// Bring the window to the front again next frame (it may only just
    /// have been restored from the taskbar or Dock).
    pub(crate) focus_again: bool,
    /// File › Share… (see `share.rs`).
    pub(crate) share: crate::share::ShareUi,
    /// File › Open from Cloud (see `library`).
    pub(crate) library: crate::library::LibraryUi,
    /// Help › Contact Support… (see `support.rs`).
    pub(crate) support: crate::support::SupportUi,
    /// Settings › Account: signed in to zigzag.diy (see `account.rs`).
    pub(crate) account: crate::account::AccountUi,
    /// Settings that follow you between computers (see `sync.rs`).
    pub(crate) sync: crate::sync::Sync,
}

impl Studio {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        paths: Vec<PathBuf>,
        select: Option<usize>,
        mcp_port: Option<u16>,
        inbox: Option<crate::instance::Inbox>,
    ) -> Self {
        crate::theme::install(&cc.egui_ctx);
        // (A script taking pictures of a file shows just that file.)
        let reopen = paths.is_empty() || std::env::var_os("ZIGZAG_CAPTURE").is_none();
        let mut s = Self::with_file(None, None);
        s.load_machines();
        // Kept from now on: what was open comes back, and a file asked for
        // opens on top of it.
        s.session = crate::session::SessionState::in_config();
        s.start_with(&paths, select, reopen);
        // What a later launch hands over wakes the window to open it.
        if let Some(i) = &inbox {
            let ctx = cc.egui_ctx.clone();
            i.on_arrival(move || ctx.request_repaint());
        }
        s.inbox = inbox;
        // And so does a `zigzag://` link's download, when it's done.
        let ctx = cc.egui_ctx.clone();
        crate::link::on_news(move || ctx.request_repaint());
        // So do files the Mac asks to open (from the Finder).
        let ctx = cc.egui_ctx.clone();
        crate::open_documents::on_arrival(move || ctx.request_repaint());
        // A job on the Skitch outlives the app: pick it up too.
        let resume = s.restore_sent() && s.session.resume_skitch;
        s.dock = crate::dock::DockState::load();
        s.palettes = crate::palettes::Palettes::load();
        // (Read after the session's tabs came back, which aren't newly
        // opened; the files this launch asked for are.)
        s.recent = crate::recent::Recent::load();
        for p in &paths {
            if s.tab_with_path(p).is_some() {
                s.recent.note(p);
            }
        }
        s.agent = crate::agent::AgentState::load();
        s.dock_saved = s.dock.clone();
        s.egui_ctx = Some(cc.egui_ctx.clone());
        s.prefs = crate::settings::Prefs::load();
        // (Another version than opened here last: it says so once, in the
        // toolbar. Not while a script is taking pictures or in the tests,
        // which have no settings of their own to write.)
        let here = env!("CARGO_PKG_VERSION");
        if s.prefs.seen_version != here && s.prefs.kept() {
            // (Only a newer one: going back to the version before, or one
            // put back because an update didn't open, isn't an update.)
            s.updater.updated = crate::update::newer_than(&s.prefs.seen_version);
            s.prefs.seen_version = here.to_string();
            s.prefs.save();
        }
        crate::ui_scale::install(&cc.egui_ctx, s.prefs.ui_size);
        s.apply_prefs();
        s.dock.without_agent = !s.ai();
        s.dock_saved = s.dock.clone();
        s.apply_agent_log();
        // (Not while a script is taking pictures.)
        // (Nor where updates come from elsewhere: see `platform`.)
        s.updates_on = std::env::var_os("ZIGZAG_CAPTURE").is_none() && crate::platform::UPDATES;
        if s.updates_on {
            s.crash = crate::crash::dir().and_then(|d| crate::crash::unreported(&d));
        }
        s.capture = crate::capture::Capture::from_env();
        // (For screenshots taken by a script: see `capture`.)
        if s.capture.is_some() {
            use crate::settings::Section;
            match std::env::var("ZIGZAG_CAPTURE_SHOW").as_deref() {
                // The Stitch Lines view.
                Ok("lines") => s.view_tools.stitch_view = crate::canvas::StitchView::Lines,
                // The Shapes view.
                Ok("shapes") => s.view_tools.stitch_view = crate::canvas::StitchView::Shapes,
                Ok("settings") => s.open_settings(Section::Machines),
                Ok("settings-general") => s.open_settings(Section::General),
                Ok("settings-agent") => s.open_settings(Section::Agent),
                Ok("settings-account") => s.open_settings(Section::Account),
                // Changing the screen name.
                Ok("settings-account-name") => {
                    s.open_settings(Section::Account);
                    s.account.editing = true;
                }
                // Signing in, a code on its way.
                Ok("settings-account-code") => {
                    s.open_settings(Section::Account);
                    s.account.step = crate::account::Step::Code("you@example.com".into());
                }
                // The Cloud Designs window (File › Open from Cloud…).
                Ok("cloud") => s.open_library(),
                Ok("select") => s.select_index(Some(0)),
                Ok("issues") => s.open_issues = true,
                // (A selection box, part way through being dragged out.)
                Ok("marquee") => s.marquee = Some((P::new(-220.0, -120.0), P::new(60.0, 90.0))),
                // The windows about ZigZag itself.
                Ok("about") => s.about = true,
                // The floating Agent panel with its menu open.
                Ok("agent-menu") => {
                    use crate::dock::{PanelId, Place};
                    s.dock.move_panel(PanelId::Agent, Place::Float, None);
                    s.dock.reveal(PanelId::Agent);
                    s.dock_ui.peek_menu = Some(PanelId::Agent);
                }
                // A Sequence row's After menu.
                Ok("row-command") => s.dock_ui.peek_command = true,
                // Every text's letters listed under it.
                Ok("letters") => s.dock_ui.peek_letters = true,
                // File › Share… on the design.
                Ok("share") => {
                    s.open_share();
                    s.share.from_menu = false;
                }
                // File › Share…: the popover at the left.
                Ok("share-menu") => s.open_share(),
                // Its menus, open.
                Ok(show @ ("share-who" | "share-license" | "share-downloads" | "share-length")) => {
                    s.open_share();
                    s.share.from_menu = false;
                    s.share.peek = Some(match show {
                        "share-who" => "who",
                        "share-license" => "license",
                        "share-length" => "length",
                        _ => "downloads",
                    });
                }
                Ok("share-export") => {
                    s.open_share();
                    s.share.from_menu = false;
                    s.share.tab = crate::share::Tab::Export;
                }
                Ok("crash") => s.crash = Some(std::path::PathBuf::from("crash.txt")),
                // Simplify Design, part way: half the threads, no small details.
                Ok(
                    show
                    @ ("simplify-design" | "simplify-design-similar" | "simplify-design-unite"),
                ) => {
                    s.open_design_dialog();
                    let half = s.doc.threads().len().div_ceil(2).max(1);
                    if let Some(d) = &mut s.layout.design_dialog {
                        d.opt.threads = Some(half);
                        d.opt.min_size_mm = 1.5;
                        d.opt.connect_mm = 2.0;
                        d.opt.unite = match show {
                            "simplify-design-unite" => zigzag::document::Unite::All,
                            "simplify-design-similar" => zigzag::document::Unite::Similar,
                            _ => zigzag::document::Unite::Off,
                        };
                    }
                }
                // An agent at work: on everything, selected (as it is when
                // a prompt is sent with it all selected), or (`agent-one`)
                // on the last object alone.
                Ok(show @ ("agent" | "agent-one")) => {
                    let n = if show == "agent" { usize::MAX } else { 1 };
                    let uids: Vec<usize> =
                        s.doc.shapes.iter().rev().map(|x| x.uid).take(n).collect();
                    s.agent.work.pose(&uids);
                    if show == "agent" {
                        let all: Vec<usize> = (0..s.doc.shapes.len()).collect();
                        s.set_selection(&all);
                    }
                }
                // The Agent panel's slash command menu: the commands, or
                // (`agent-slash-model`) the models after /model.
                Ok(show @ ("agent-slash" | "agent-slash-model")) => {
                    s.dock.reveal(crate::dock::PanelId::Agent);
                    s.agent.prompt = if show == "agent-slash" {
                        "/"
                    } else {
                        "/model "
                    }
                    .into();
                    s.agent.focus = true;
                }
                // Messages written while it works, waiting for its turn to end.
                Ok("agent-queued") => {
                    use crate::agent::Entry;
                    s.dock.reveal(crate::dock::PanelId::Agent);
                    s.agent.log = vec![
                        Entry::You("make the sun satin".into()),
                        Entry::Said("Changing the sun to satin and checking the trims.".into()),
                    ];
                    s.agent.queued = vec![
                        "can you make the surrounding box a little less wide".into(),
                        "and use a darker blue for the ring".into(),
                        "then check it for problems before I sew, and if anything\nlooks off, tell me what you'd change".into(),
                        "one more thing".into(),
                    ];
                    s.agent.start_fake_run();
                }
                // The panel put away: the Agent button's spinner while it
                // works, or its dot for a reply not read yet.
                Ok(away @ ("agent-away-working" | "agent-away-unread")) => {
                    if s.dock.visible(crate::dock::PanelId::Agent) {
                        s.dock.toggle(crate::dock::PanelId::Agent);
                    }
                    if away.ends_with("working") {
                        s.agent.start_fake_run();
                    } else {
                        s.agent.unread = true;
                    }
                }
                // One change on offer: a question and two buttons.
                Ok("agent-choice") => {
                    use crate::agent::{Choice, Entry};
                    s.dock.reveal(crate::dock::PanelId::Agent);
                    s.agent.log = vec![
                        Entry::You("can you clean up the trims".into()),
                        Entry::Said("I joined the sun's stray pieces and sewed the swoosh in one pass: 4 trims now, down from 9.".into()),
                        Entry::Choices {
                            title: "Fewer trims".into(),
                            question: "Let the thread run over the disc, so it sews faster?".into(),
                            choices: vec![
                                Choice {
                                    label: "Yes, do it".into(),
                                    detail: "Cuts the thread once instead of 4 times; a short thread line shows on the ring.".into(),
                                    steps: serde_json::json!([{ "tool": "set_document", "arguments": { "over_sewn": true } }]),
                                    picked: false,
                                },
                                Choice {
                                    label: "Keep it as it is".into(),
                                    detail: String::new(),
                                    steps: serde_json::json!([]),
                                    picked: false,
                                },
                            ],
                            applied: None,
                        },
                        Entry::Done("1 turn · 41 s".into()),
                    ];
                }
                // The Agent panel with a card of choices (`offer_choices`),
                // as an agent leaves one after a review.
                Ok("agent-choices") => {
                    use crate::agent::{Choice, Entry};
                    s.dock.reveal(crate::dock::PanelId::Agent);
                    let set = |k: &str, v: serde_json::Value| serde_json::json!([{ "tool": "set_document", "arguments": { k: v } }]);
                    s.agent.log = vec![
                        Entry::You("can you clean up the trims".into()),
                        Entry::Said("I joined the sun's stray pieces and sewed the swoosh in one pass. The review found two more ways to cut trims, but each changes how the badge looks a little, so they're yours to choose.".into()),
                        Entry::Choices {
                            title: "Fewer trims".into(),
                            question: "These make the badge quicker to sew, but each changes the look a little. Which should I do?".into(),
                            choices: vec![
                                Choice {
                                    label: "Let the thread run over the disc".into(),
                                    detail: "Cuts the thread once instead of 4 times; a short thread line shows on the ring.".into(),
                                    steps: set("over_sewn", serde_json::json!(true)),
                                    picked: false,
                                },
                                Choice {
                                    label: "Stitch across tiny gaps".into(),
                                    detail: "One fewer cut; two tiny stitches show near the sun.".into(),
                                    steps: set("connect_mm", serde_json::json!(3.0)),
                                    picked: false,
                                },
                                Choice {
                                    label: "Make the swoosh smooth and shiny".into(),
                                    detail: "Long side-to-side stitches that catch the light; same sewing time.".into(),
                                    steps: serde_json::json!([{ "tool": "set_object", "arguments": { "object": "swoosh", "kind": "satin" } }]),
                                    picked: false,
                                },
                                Choice {
                                    label: "Do all of these".into(),
                                    detail: String::new(),
                                    steps: serde_json::json!([]),
                                    picked: false,
                                },
                                Choice {
                                    label: "Keep it as it is".into(),
                                    detail: String::new(),
                                    steps: serde_json::json!([]),
                                    picked: false,
                                },
                            ],
                            applied: None,
                        },
                        Entry::Done("1 turn · 48 s".into()),
                    ];
                }
                // (The update window, offering a release that isn't out; or
                // the toolbar's button alone at one of its steps:
                // `update-btn-offer`, `update-btn-downloading`,
                // `update-btn-checking`, `update-btn-ready`,
                // `update-btn-failed`, `update-btn-menu` (ready, its menu
                // open), `update-updated`; `update-ready` and
                // `update-whats-new` for those windows; or the window
                // at another of its steps: `update-checking`,
                // `update-downloading`, `update-installing`,
                // `update-relaunch`, `update-up-to-date`, `update-go-back`
                // (up to date, with the version before kept),
                // `update-going-back`, `update-put-back`, `update-failed`,
                // `update-failed-download` (with the release to get by
                // hand).)
                Ok(w) if w == "update" || w.starts_with("update-") => {
                    use crate::update::Status;
                    let here = crate::update::this_version();
                    let mut v = here;
                    v[2] += 1;
                    let mut before = here;
                    before[2] = before[2].saturating_sub(1);
                    let release = crate::update::Release {
                        version: v,
                        notes: std::env::var("ZIGZAG_CAPTURE_NOTES")
                            .ok()
                            .and_then(|f| std::fs::read_to_string(f).ok())
                            .unwrap_or_default(),
                        page: crate::update::DOWNLOAD_PAGE.into(),
                        asset: Some(crate::update::Asset {
                            name: "ZigZag.dmg".into(),
                            url: String::new(),
                            size: 25_000_000,
                        }),
                        sums: None,
                    };
                    let why = "The download didn't finish (the connection was lost). Nothing was changed.";
                    s.updater.show(match w {
                        "update-checking" => Status::Checking,
                        "update-downloading" | "update-btn-downloading" => Status::Downloading {
                            release,
                            got: 9_400_000,
                        },
                        "update-installing" | "update-btn-checking" => Status::Installing(release),
                        "update-ready" | "update-btn-ready" | "update-btn-menu" => Status::Ready {
                            release,
                            stage: std::path::PathBuf::new(),
                        },
                        "update-btn-failed" => Status::Failed {
                            release: Some(release),
                            why: why.into(),
                        },
                        "update-relaunch" => Status::Relaunch,
                        "update-up-to-date" | "update-go-back" => Status::UpToDate,
                        "update-going-back" => Status::GoingBack(before),
                        "update-put-back" => Status::PutBack(v),
                        "update-failed" => Status::Failed {
                            release: None,
                            why: why.into(),
                        },
                        "update-failed-download" => Status::Failed {
                            release: Some(release),
                            why: why.into(),
                        },
                        _ => Status::Available(release),
                    });
                    match w {
                        "update-updated" => {
                            s.updater.show(Status::Idle);
                            s.updater.updated = true;
                        }
                        "update-whats-new" => {
                            s.updater.show(Status::Idle);
                            s.updater.whats_new = true;
                        }
                        "update-btn-menu" => {
                            s.updater.show_menu = true;
                            s.updater.show_previous(before);
                        }
                        w if w.starts_with("update-btn-") => {}
                        _ => s.updater.open = true,
                    }
                    if w == "update-go-back" {
                        s.updater.show_previous(before);
                    }
                }
                // (The Wi-Fi Send window, on a simulated machine: found,
                // sent to, or on another network so none is found.
                // Development builds only: a release build has no
                // simulated machine to show.)
                #[cfg(debug_assertions)]
                Ok(w @ ("wlan" | "wlan-sent" | "wlan-none" | "wlan-permission" | "wlan-connecting" | "wlan-advanced" | "wlan-several")) => {
                    s.choose_machine(Some("brother-5x7"));
                    if w == "wlan-connecting" {
                        // (Partway through a search that never ends.)
                        s.wlan.chosen = None;
                        s.wlan.shared.lock().unwrap().searching = Some((96, 254));
                    } else if w == "wlan-none" || w == "wlan-permission" {
                        if w == "wlan-permission" {
                            s.wlan.page = crate::wlan::Page::Permission;
                        }
                        s.wlan.sim = Some(
                            zigzag::machine::wlan::SimMachine::new("10.99.0.7")
                                .searching([10, 98, 0]),
                        );
                        s.wlan.chosen = None;
                        s.wlan.search(&cc.egui_ctx);
                    } else {
                        s.wlan.use_sim(true, &cc.egui_ctx);
                    }
                    s.wlan.open = true;
                    if w == "wlan-advanced" {
                        s.open_connections();
                    }
                    if w == "wlan-several" || w == "wlan-advanced" {
                        // (Two more machines on the network, and one the
                        // design is too big for.)
                        for _ in 0..100 {
                            if s.wlan.snapshot().searched {
                                break;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(20));
                        }
                        let mut snap = s.wlan.shared.lock().unwrap();
                        if let Some(first) = snap.found.first().cloned() {
                            let memory = snap.memory.first().map(|m| m.1.clone());
                            for (host, name, field) in [
                                ("10.99.0.12", "Sewing Room PE900", Some((130.0, 180.0))),
                                ("10.99.0.31", "Studio M370", Some((40.0, 40.0))),
                            ] {
                                let mut f = first.clone();
                                f.host = host.into();
                                f.info.name = name.into();
                                f.info.field_mm = field;
                                snap.found.push(f);
                                // (The last of them off: known, not found.)
                                if host == "10.99.0.31" {
                                    snap.missing.push(host.into());
                                } else if let Some(m) = &memory {
                                    snap.memory.push((host.into(), m.clone()));
                                }
                            }
                        }
                    }
                    if w == "wlan-sent" {
                        let _ = s.wlan_send_design();
                    }
                }
                // (Send to Machine for a machine on its USB cable, a
                // simulated one plugged in: development builds only.)
                #[cfg(debug_assertions)]
                Ok(w @ ("usb" | "usb-sent" | "usb-none")) => {
                    s.choose_machine(Some(
                        &std::env::var("ZIGZAG_CAPTURE_MACHINE")
                            .unwrap_or_else(|_| "brother-4x4".into()),
                    ));
                    let drives = zigzag::machine::usb::SimDrives::new();
                    if w != "usb-none" {
                        let dir = std::env::temp_dir().join("zigzag-capture-usb");
                        let _ = std::fs::remove_dir_all(&dir);
                        drives.plug(&dir, "SE600", "Brother SE600");
                    }
                    s.wlan.sim_drives = Some(drives);
                    s.wlan.list_drives_now();
                    s.wlan.open = true;
                    if w == "usb-sent" {
                        s.wlan.drive = s.wlan.snapshot().drives.first().map(|d| d.path.clone());
                        let _ = s.wlan_send_design();
                    }
                }
                // (The machine window, on a simulated machine.)
                Ok("skitch") => {
                    s.machine.open = true;
                    s.machine.connect(true, &cc.egui_ctx);
                }
                _ => {}
            }
        }
        s.renderer = if cc.gl.is_some() {
            crate::gpu::Renderer::OpenGl
        } else {
            crate::gpu::Renderer::Wgpu
        };
        // Started with the other renderer, the chosen one having failed.
        if let Ok(why) = std::env::var(crate::gpu::FALLBACK_ENV) {
            s.status = why;
        }
        if std::env::var_os("TL_NO_GPU").is_none() {
            let made = if let Some(gl) = cc.gl.clone() {
                Some(crate::gpu::StitchGpu::new(gl))
            } else {
                #[cfg(feature = "wgpu")]
                {
                    cc.wgpu_render_state
                        .as_ref()
                        .map(crate::gpu::StitchGpu::new_wgpu)
                }
                #[cfg(not(feature = "wgpu"))]
                None
            };
            match made {
                Some(Ok(g)) => s.gpu = Some(std::cell::RefCell::new(g)),
                Some(Err(e)) => s.status = tr!("Stitches drawn by the CPU ({error}).", error = e),
                None => {}
            }
        }
        s.render_bench = crate::render_bench::RenderBench::from_env();
        if resume && !s.machine.open {
            // Reopens the Skitch window, which reconnects; once the machine
            // reports the design, its progress shows on it again.
            s.toggle_machine_window();
            let name = s
                .machine
                .sent
                .as_ref()
                .map(|x| x.design.name.clone())
                .unwrap_or_default();
            s.status = format!(
                "{} · {}",
                s.status,
                tr!("Picking up the job on the Skitch: {name}.", name = name)
            );
        }
        #[cfg(target_os = "macos")]
        match crate::native_menu::NativeMenu::new(cc.egui_ctx.clone(), &s) {
            Ok(m) => s.native_menu = Some(m),
            Err(e) => s.status = tr!("Menu bar unavailable: {error}", error = e),
        }
        s.mcp_ui.port = mcp_port;
        s.mcp_ui.from_settings = mcp_port.is_some() && mcp_port == s.prefs.agent_port();
        s.start_mcp(&cc.egui_ctx);
        s
    }

    /// Construct without an eframe context (used by tests).
    pub fn with_file(path: Option<PathBuf>, select: Option<usize>) -> Self {
        let doc = Document::empty();
        let mut s = Studio {
            stable: doc.clone(),
            doc,
            design: Design::default(),
            issues: Vec::new(),
            deleted_names: Vec::new(),
            route_edit: None,
            route_drag: None,
            route_active: None,
            route_with: Vec::new(),
            route_ends: None,
            route_hover: None,
            what_ifs: Default::default(),
            agent_set: Default::default(),
            person_choosing: false,
            names: Vec::new(),
            dirty: true,
            plan_ms: 0.0,
            modified: false,
            selected: None,
            hovered: None,
            view: View::default(),
            canvas_rect: Rect::NOTHING,
            fingers: Default::default(),
            fit_pending: true,
            tool: Tool::Select,
            angle_drag: None,
            drag: None,
            panning: false,
            marquee: None,
            wheel: false,
            space_pan: None,
            layout: Default::default(),
            images: Default::default(),
            path_edit: Default::default(),
            shapes: Default::default(),
            brush: Default::default(),
            trace: None,
            snap: Default::default(),
            cursor: Default::default(),
            flyouts: Default::default(),
            gesture: Default::default(),
            palettes: Default::default(),
            recent: Default::default(),
            machines: Default::default(),
            prefs: Default::default(),
            settings_ui: Default::default(),
            picker: None,
            picker_for: None,
            agent: Default::default(),
            review: Default::default(),
            hud_lift: 0.0,
            open_issues: false,
            replans: 0,
            plan_cut: false,
            backing: None,
            plan_cache: Default::default(),
            batching: false,
            planner: Default::default(),
            mcp_waiting: None,
            menu_synced: f64::NEG_INFINITY,
            stitch_mesh: Default::default(),
            shape_meshes: Default::default(),
            gpu: None,
            render_bench: None,
            renderer: crate::gpu::Renderer::OpenGl,
            capture: None,
            bounds_memo: Default::default(),
            satin_memo: Default::default(),
            snap_memo: None,
            connections_memo: Default::default(),
            stops_memo: Default::default(),
            sel_memo: Default::default(),
            lettering: Default::default(),
            font_store: Default::default(),
            view_tools: Default::default(),
            dock: Default::default(),
            dock_saved: Default::default(),
            dock_ui: Default::default(),
            native_menu: None,
            bridges_peek: None,
            hoop_custom: false,
            renaming: None,
            player: None,
            playing: false,
            speed: 400.0,
            player_acc: 0.0,
            undo: Vec::new(),
            redo: Vec::new(),
            redo_cleared: 0,
            editing: false,
            pending_history: None,
            file_dialog: None,
            status: tr("Open an SVG (or drop one on the window).").into(),
            title: String::new(),
            mcp: None,
            mcp_ui: Default::default(),
            agent_log: Default::default(),
            updater: Default::default(),
            updates_on: false,
            crash: None,
            about: false,
            ui_scale: Default::default(),
            egui_ctx: None,
            machine: Default::default(),
            wlan: Default::default(),
            sew_mesh: Default::default(),
            limited_mesh: Default::default(),
            preview_sewn_mesh: Default::default(),
            preview_mesh: Default::default(),
            session: Default::default(),
            tabs: Default::default(),
            density: Default::default(),
            inbox: None,
            focus_again: false,
            share: Default::default(),
            library: Default::default(),
            support: Default::default(),
            account: Default::default(),
            sync: Default::default(),
        };
        if let Some(p) = path {
            s.load(&p);
        }
        if let Some(i) = select.filter(|&i| i < s.doc.shapes.len()) {
            s.select_index(Some(i));
        }
        s.replan();
        s
    }

    pub fn load(&mut self, path: &Path) {
        if path
            .extension()
            .is_some_and(|e| zigzag::trace::is_image(&e.to_string_lossy()))
        {
            self.open_image(path, crate::trace_ui::Target::Open);
            return;
        }
        // Open in another tab already: that one comes forward.
        if let Some(i) = self.tab_with_path(path)
            && i != self.active_tab()
        {
            self.switch_tab(i);
            self.recent.note(path);
            self.status = tr!("{file} is open in this tab.", file = path.display());
            return;
        }
        match Document::open(path) {
            Ok(doc) => {
                let n = doc.shapes.len();
                if !self.open_document(doc) {
                    self.status = tr!(
                        "{file} is already open, with unsaved changes (kept).",
                        file = path.display()
                    );
                    return;
                }
                self.recent.note(path);
                self.status = trn!("Opened {file} ({n} object).", "Opened {file} ({n} objects).", n = n, file = path.display());
                // Artwork too big for the hoop is scaled down to fit (one
                // undo step). Stitch files keep their size.
                let svg = path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
                if svg && let Some(s) = self.fit_to_hoop(true) {
                    self.status = tr!(
                        "Opened {file}. It was bigger than the hoop, so it's scaled to {percent}%. Undo puts it back to full size.",
                        file = path.display(),
                        percent = format!("{:.0}", s * 100.0)
                    );
                }
            }
            Err(e) => {
                self.status = tr!(
                    "Couldn't open {file}: {error}",
                    file = path.display(),
                    error = format!("{e:#}")
                )
            }
        }
    }

    /// Replace the whole document (open, new). Clears history.
    pub fn set_document(&mut self, doc: Document) {
        self.images.cancel_import_for(self.session.rec);
        self.dock_ui.image_drag = None;
        self.hoop_custom = false;
        self.let_go_of_route();
        self.forget_planned_after();
        self.images.strength = None;
        // (A point or path-text bracket drag was on the document this replaces.)
        self.path_edit.drag = None;
        self.lettering.bracket = None;
        self.lettering.bracket_hot = None;
        self.doc = doc;
        self.stable = self.doc.clone();
        self.selected = None;
        self.layout.multi.clear();
        self.layout.images.clear();
        self.images.geometry.borrow_mut().take();
        // Which groups are open in Layers was the last document's.
        self.layout.expanded.clear();
        self.layout.open_runs.clear();
        self.open_lone_groups();
        self.drag = None;
        self.backing = None;
        // (And what a tool was part way through was on it too.)
        self.view_tools.curve = Default::default();
        self.view_tools.lasso.clear();
        self.view_tools.build.cancel();
        self.undo.clear();
        self.clear_redo();
        self.player = None;
        self.playing = false;
        self.dirty = true;
        self.fit_pending = true;
        self.modified = false;
        // A design with a lot to plan is planned on the worker from the
        // start: the window stays live, showing the artwork, instead of
        // standing still for as long as the first plan takes. (What's on
        // screen till then mustn't be the last document's stitches.)
        self.planner.superseded();
        self.design = Design::default();
        self.issues.clear();
        self.replans += 1;
        if self.heavy_to_plan() {
            self.planner.expect_slow();
        } else {
            self.planner.entered(false);
        }
        // A document opened into this tab: its own chats are looked for
        // (unless a conversation is already under way here).
        if self.agent.log.is_empty() && !self.agent.running() {
            self.agent.forget_document();
        }
        // Lettering in fonts that aren't here: downloaded, or said so.
        self.check_document_fonts();
    }

    /// Whether the document is one whose plan may well take longer than a
    /// frame, going by what's in it (it hasn't been planned yet to know):
    /// any lettering (its letters are split the first time, which can
    /// take seconds), or more artwork than a few plain shapes.
    pub(crate) fn heavy_to_plan(&self) -> bool {
        const SHAPES: usize = 20;
        const POINTS: usize = 400;
        let shapes = &self.doc.shapes;
        if shapes.len() >= SHAPES || (0..shapes.len()).any(|i| self.doc.is_lettering(i)) {
            return true;
        }
        let mut points = 0;
        for s in shapes {
            points += match &s.geometry {
                zigzag::svg::Geometry::Fill { rings, .. } => rings.iter().map(Vec::len).sum::<usize>(),
                zigzag::svg::Geometry::Stroke { lines, .. } => {
                    lines.iter().map(|(l, _)| l.len()).sum::<usize>()
                }
            };
            if points >= POINTS {
                return true;
            }
        }
        false
    }

    /// The plan shown is of the document as it is now.
    pub(crate) fn plan_is_current(&self) -> bool {
        !self.dirty && !self.planner.pending && !self.plan_cut
    }

    pub fn replan(&mut self) {
        let t = Instant::now();
        // An internal error planning (a panic on some odd geometry) keeps
        // the last plan on screen and says so, rather than ending the app
        // (and then again on the next launch, when the document comes back).
        let planned = zigzag::design::caught(|| {
            let design = self.doc.plan_cached(&mut self.plan_cache);
            let issues = checks::check(
                &self.doc.shapes,
                &design,
                &self.doc.plan_options(),
                Some(self.hoop_dims()),
            );
            (design, issues)
        });
        match planned {
            Ok((design, issues)) => {
                let was = self.design.stitch_count();
                self.design = design;
                self.issues = issues;
                self.follow_plan(was);
                // (Whatever the worker's last one came to.)
                self.planner.failed = false;
            }
            Err(e) => {
                self.planner.failed = true;
                self.status = tr!(
                    "Couldn't update the stitches ({error}); showing the last plan.",
                    error = crate::planner::panic_text(&e)
                );
                self.dirty = false;
                self.planner.superseded();
                return;
            }
        }
        self.plan_ms = t.elapsed().as_secs_f64() * 1000.0;
        self.replans += 1;
        self.plan_cut = false;
        self.hide_planned_text();
        // A slow plan sends the next ones to the worker; one made here
        // supersedes any still out.
        self.planner.took(self.plan_ms);
        self.planner.superseded();
        self.names = self.doc.object_names();
        self.dirty = false;
    }

    /// The stitch position after a new plan, whose last had `was`
    /// stitches. Played to the end, it stays at the end, so stitches the
    /// edit added (a paste, a duplicate) show; part way through, it stays
    /// where it is, or goes to the end if the plan is now shorter than that.
    pub(crate) fn follow_plan(&mut self, was: usize) {
        let now = self.design.stitch_count();
        self.player = self.player.filter(|&p| p < was && p < now);
    }

    /// Draw a design's stitches: on the GPU, or by the painter (tests, or
    /// a GL context that can't). `slot` and `generation`: see
    /// [`crate::gpu::StitchGpu::draw`].
    fn paint_stitches(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        d: &Design,
        opt: &DrawOptions,
        slot: usize,
        generation: u64,
    ) -> Option<Pos2> {
        self.paint_stitches_in(painter, rect, &self.view, d, opt, slot, generation)
    }

    /// [`Studio::paint_stitches`] through any view. Slots from 2 are the
    /// panes of a comparison (see `review`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_stitches_in(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        view: &crate::canvas::View,
        d: &Design,
        opt: &DrawOptions,
        slot: usize,
        generation: u64,
    ) -> Option<Pos2> {
        if let Some(gpu) = &self.gpu
            && self.view_tools.gpu_stitches
        {
            return gpu
                .borrow_mut()
                .draw(painter, rect, view, d, opt, slot, generation);
        }
        if slot >= 2 && opt.limit == usize::MAX {
            let mut panes = self.review.meshes.borrow_mut();
            if panes.len() <= slot - 2 {
                panes.resize_with(slot - 1, || None);
            }
            return canvas::draw_design_cached(
                painter,
                rect,
                view,
                d,
                opt,
                generation,
                &mut panes[slot - 2],
            );
        }
        let cache = if opt.limit != usize::MAX {
            // The player, or what's sewn so far: kept apart from the whole
            // design's meshes, which are drawn in the same frame.
            &self.limited_mesh
        } else if slot == 0 {
            &self.stitch_mesh
        } else {
            &self.sew_mesh
        };
        canvas::draw_design_cached(
            painter,
            rect,
            view,
            d,
            opt,
            generation,
            &mut cache.borrow_mut(),
        )
    }

    /// Object `i` is the text being typed on the canvas.
    pub(crate) fn typing_into(&self, i: usize) -> bool {
        match (&self.lettering.typing, self.doc.shapes.get(i)) {
            (Some(t), Some(s)) => t.uid == s.uid,
            _ => false,
        }
    }

    /// Take the stitches of the objects at `indices` (as the plan on show
    /// numbers them) out of it, there and then: something deleted, or text
    /// with every letter typed away, is gone from the canvas in the frame
    /// it goes, not when the next plan arrives (a frame later; longer
    /// when planning is the worker's, or the computer is busy).
    pub(crate) fn drop_planned(&mut self, indices: &[usize]) {
        if self.design.drop_shapes(indices) {
            self.replans += 1;
            self.plan_cut = true;
        }
    }

    /// [`Studio::drop_planned`] for the objects of `before` (the document
    /// the plan on show was made of) that the document no longer has.
    pub(crate) fn drop_planned_gone(&mut self, before: &Document) {
        if before.shapes.len() != self.design.per_shape.len() {
            return;
        }
        let still: std::collections::HashSet<usize> =
            self.doc.shapes.iter().map(|s| s.uid).collect();
        let gone: Vec<usize> = (0..before.shapes.len())
            .filter(|&i| !still.contains(&before.shapes[i].uid))
            .collect();
        self.drop_planned(&gone);
    }

    /// Move the planned stitches of the blocks made only of `indices` by
    /// `m`, as a stand-in until they're planned again (a drop while the
    /// worker is still planning: the stitches stay with their objects).
    pub(crate) fn shift_planned(&mut self, indices: &[usize], m: zigzag::geom::Affine) {
        let mut in_indices = vec![false; self.doc.shapes.len()];
        for &i in indices {
            if let Some(slot) = in_indices.get_mut(i) {
                *slot = true;
            }
        }
        let mut any = false;
        for (k, blk) in self.design.blocks.iter_mut().enumerate() {
            let shapes = self
                .design
                .block_shapes
                .get(k)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            if shapes.is_empty()
                || !shapes
                    .iter()
                    .all(|&i| in_indices.get(i).copied().unwrap_or(false))
            {
                continue;
            }
            for r in &mut blk.runs {
                for p in &mut r.pts {
                    *p = zigzag::geom::affine_apply(m, *p);
                }
            }
            any = true;
        }
        if any {
            self.replans += 1;
        }
    }

    /// The current plan's bounds (units): measured once per plan, not every
    /// frame (a scan of every stitch).
    pub(crate) fn design_bounds(&self) -> Bounds {
        if let Some((plan, b)) = self.bounds_memo.get()
            && plan == self.replans
        {
            return b;
        }
        let b = self.design.bounds();
        self.bounds_memo.set(Some((self.replans, b)));
        b
    }

    /// Keep `doc` as an undo step. The history keeps the last [`UNDO_STEPS`]
    /// (each is a whole document: half a megabyte for a traced logo).
    pub(crate) fn push_undo(&mut self, doc: Document) {
        self.undo.push(doc);
        // (A batch counts on its steps' places in the history: trimmed after.)
        if !self.batching && self.undo.len() > UNDO_STEPS {
            let extra = self.undo.len() - UNDO_STEPS;
            self.undo.drain(..extra);
        }
    }

    pub(crate) fn clear_redo(&mut self) {
        self.redo.clear();
        self.redo_cleared = self.redo_cleared.wrapping_add(1);
    }

    /// Apply a structural change (add, delete, replace…) as one undo step.
    pub fn structural(
        &mut self,
        f: impl FnOnce(&mut Document) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        // (An edit made under a corner or bracket drag ends the drag: the undo
        // step keeps the shapes as they are in the file, not as the drag shows.)
        self.cancel_point_drag();
        self.call_off_bracket();
        let before = self.doc.clone();
        match f(&mut self.doc) {
            Ok(()) => {
                let stitches_changed = plan_changed(&self.doc, &before);
                if stitches_changed {
                    self.drop_planned_gone(&before);
                }
                self.push_undo(before);
                self.clear_redo();
                self.stable = self.doc.clone();
                self.dirty |= stitches_changed;
                self.modified = true;
                Ok(())
            }
            Err(e) => {
                self.doc = before;
                Err(e)
            }
        }
    }

    pub fn apply_history(&mut self, h: History) -> bool {
        // (A corner or bracket being dragged shows in the shapes; the document
        // kept for the way back is the one without that.)
        self.cancel_point_drag();
        self.call_off_bracket();
        let from = match h {
            History::Undo => &mut self.undo,
            History::Redo => &mut self.redo,
        };
        let Some(doc) = from.pop() else { return false };
        let before = std::mem::replace(&mut self.doc, doc);
        let stitches_changed = plan_changed(&self.doc, &before);
        // (What the step takes away is off the canvas at once.)
        if stitches_changed {
            self.drop_planned_gone(&before);
        }
        match h {
            History::Undo => self.redo.push(before),
            History::Redo => self.undo.push(before),
        }
        self.stable = self.doc.clone();
        if self.sel_index().is_none() {
            self.selected = None;
        }
        self.dirty |= stitches_changed;
        self.modified = true;
        self.status = match h {
            History::Undo => tr("Undone.").into(),
            History::Redo => tr("Redone.").into(),
        };
        true
    }

    pub fn sel_index(&self) -> Option<usize> {
        self.selected
            .and_then(|uid| self.doc.shapes.iter().position(|s| s.uid == uid))
    }

    pub fn select_index(&mut self, i: Option<usize>) {
        self.layout.images.clear();
        self.selected = i.and_then(|i| self.doc.shapes.get(i)).map(|s| s.uid);
    }

    /// Show lengths in `u` (View › Units).
    pub fn set_units(&mut self, u: crate::units::Unit) {
        self.dock.units = u;
        crate::units::set_current(u);
        self.status = tr!("Showing lengths in {unit}.", unit = tr(u.label()));
    }

    /// The density map of the current plan, worked out once per plan.
    pub(crate) fn density_map(&self) -> std::rc::Rc<crate::density::DensityMap> {
        let mut slot = self.density.borrow_mut();
        if let Some((k, m)) = slot.as_ref()
            && *k == self.replans
        {
            return m.clone();
        }
        let m = std::rc::Rc::new(crate::density::DensityMap::of(&self.design));
        *slot = Some((self.replans, m.clone()));
        m
    }

    /// Number each object at its center, in sewing order (View › Sewing
    /// Order), like Ink/Stitch's stacking-order labels.
    fn draw_order_labels(&self, painter: &egui::Painter, rect: Rect) {
        let p = crate::theme::pal(painter.ctx());
        let font = egui::FontId::proportional(11.0);
        // Objects with the same center (a ring round a disc) would hide
        // each other's numbers: later ones step down.
        let mut placed: Vec<Rect> = Vec::new();
        for (k, &i) in self.design.sew_order.iter().enumerate() {
            let Some(s) = self.doc.shapes.get(i) else {
                continue;
            };
            if s.params.kind == Some(zigzag::params::Kind::Skip)
                || self.design.per_shape.get(i).copied().unwrap_or(0) == 0
            {
                continue;
            }
            let at = self.view.to_screen(rect, shape_bounds(s).center());
            if !rect.contains(at) {
                continue;
            }
            let g = painter.layout_no_wrap((k + 1).to_string(), font.clone(), Color32::WHITE);
            let size = Vec2::new(g.size().x.max(g.size().y) + 8.0, g.size().y + 4.0);
            let mut r = Rect::from_center_size(at, size);
            while placed.iter().any(|q| q.intersects(r)) {
                r = r.translate(Vec2::new(0.0, size.y + 2.0));
            }
            placed.push(r);
            painter.rect_filled(r, size.y / 2.0, p.accent);
            painter.galley(r.min + (size - g.size()) / 2.0, g, Color32::WHITE);
        }
    }

    pub fn request_fit(&mut self) {
        self.fit_pending = true;
    }

    pub fn hoop_dims(&self) -> (f64, f64) {
        self.doc.settings.hoop
    }

    /// The hoop's name: a standard hoop's, one of the machine's by its
    /// size and the machine, or a custom one's size.
    /// In English: it's written into the worksheet (see
    /// [`Studio::hoop_label_shown`] for the canvas).
    pub fn hoop_label(&self) -> String {
        self.hoop_label_in(false)
    }

    /// The hoop's name on the canvas, in the interface's language (the
    /// standard hoops' labels, from [`HOOPS`], translated here).
    pub(crate) fn hoop_label_shown(&self) -> String {
        self.hoop_label_in(true)
    }

    fn hoop_label_in(&self, shown: bool) -> String {
        let t = |s: &'static str| if shown { tr(s) } else { s };
        let (w, h) = self.doc.settings.hoop;
        let size = || crate::units::fmt_size(w * 10.0, h * 10.0);
        match (standard_hoop((w, h)), self.machine()) {
            (Some(x), _) => t(x.1).to_string(),
            (None, Some(p)) if p.has_hoop((w, h)) => format!("{} · {}", size(), p.name),
            _ => format!("{} · {}", if shown { tr("Custom") } else { "Custom" }, size()),
        }
    }

    pub(crate) fn design_over_hoop(&self) -> bool {
        self.issues
            .iter()
            .any(|i| i.shape.is_none() && i.level == Level::Error)
    }

    /// Save the document; false if it couldn't be written (the status says why).
    pub fn save(&mut self, path: Option<&Path>) -> bool {
        // (What's kept as saved is the document, not a corner drag's preview.)
        self.cancel_point_drag();
        let before = self.doc.clone();
        match self.doc.save(path) {
            Ok(p) => {
                self.recent.note(&p);
                self.stable = self.doc.clone();
                self.modified = false;
                self.status = tr!(
                    "Saved {file} (settings are stored in the object names)",
                    file = p.display()
                );
                self.dirty |= plan_changed(&self.doc, &before);
                // (One of your designs on zigzag.diy goes up too: last, so
                // what it says, signed out or failing, is what shows.)
                self.library_after_save(&p);
                true
            }
            Err(e) => {
                self.status = tr!("Couldn't save: {error}", error = format!("{e:#}"));
                false
            }
        }
    }

    pub(crate) fn save_as_dialog(&mut self) {
        let name = format!(
            "{}.svg",
            if self.doc.name.is_empty() {
                "design"
            } else {
                &self.doc.name
            }
        );
        let req = crate::file_dialog::Request::save()
            .filter("SVG", &["svg"])
            .file_name(name)
            .directory(self.doc_dir());
        self.file_dialog(req, crate::file_dialog::Then::SaveAs);
    }

    /// The open document's folder, where its panels start.
    fn doc_dir(&self) -> Option<PathBuf> {
        self.doc
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
    }

    pub fn export_to(&mut self, ext: &str, path: &Path) -> anyhow::Result<()> {
        self.plan_now();
        if ext == "html" {
            std::fs::write(path, self.worksheet_html()?)?;
        } else {
            // (With the files that go beside it: BERNINA's colors for EXP.)
            zigzag::formats::write_file_with(
                &self.design,
                ext,
                &self.doc.settings.export_options(),
                path,
            )?;
        }
        Ok(())
    }

    /// File › Print Worksheet: write the worksheet where temporary files go
    /// and open it in the browser, whose Print button (or the browser's own
    /// print) prints it or saves it as a PDF.
    pub(crate) fn print_worksheet(&mut self) {
        self.plan_now();
        let name: String = match self.doc.name.as_str() {
            "" => "design".into(),
            n => n
                .chars()
                .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
                .collect(),
        };
        let path = std::env::temp_dir()
            .join("zigzag-worksheets")
            .join(format!("{name}.html"));
        let written = self.worksheet_html().and_then(|html| {
            std::fs::create_dir_all(path.parent().expect("a folder"))?;
            std::fs::write(&path, html)?;
            Ok(())
        });
        self.status = match written {
            Ok(()) => {
                crate::sew::open_url(&path.to_string_lossy());
                tr("Opened the worksheet in your browser to print").into()
            }
            Err(e) => tr!("Couldn't make the worksheet: {error}", error = e),
        };
    }

    pub(crate) fn export_dialog(&mut self, ext: &'static str) {
        let default = format!(
            "{}.{ext}",
            if self.doc.name.is_empty() {
                "design"
            } else {
                &self.doc.name
            }
        );
        let req = crate::file_dialog::Request::save()
            .filter(ext.to_uppercase(), &[ext])
            .file_name(default)
            .directory(self.doc_dir());
        self.file_dialog(req, crate::file_dialog::Then::Export(ext));
    }

    /// Set the stitch type of every selected object that can take it.
    pub fn set_kind_selected(&mut self, kind: Kind) {
        // (Not an outline selected along with its shape: its stitch type is
        // its own.)
        self.set_kind_of(&self.subjects(), kind);
    }

    /// Make those of the objects `of` that can be sewn as `kind` so.
    pub(crate) fn set_kind_of(&mut self, of: &[usize], kind: Kind) {
        let idx: Vec<usize> = of
            .iter()
            .copied()
            .filter(|&i| {
                let s = &self.doc.shapes[i];
                s.params.kind != Some(kind) && allowed_kinds(s).contains(&kind)
            })
            .collect();
        if idx.is_empty() {
            return;
        }
        // An edit of its own (undo step, unsaved, re-planned) wherever it's
        // called from: a key or the menu bar runs outside the frame's own
        // tracking of edits made in the panels.
        let _ = self.structural(|d| {
            for i in idx {
                d.shapes[i].params.kind = Some(kind);
            }
            Ok(())
        });
    }

    /// The other selected objects with object `i`'s stitch type: what's
    /// changed of how `i` is stitched is changed for them too. (Not those of
    /// another type: the same setting means something else there. A fill's
    /// spacing is between its rows, a blanket stitch's between its prongs.)
    pub(crate) fn sewn_alike(&self, i: usize) -> Vec<usize> {
        let kind = |j: usize| self.doc.shapes[j].params.kind.unwrap_or(Kind::Fill);
        self.subjects()
            .into_iter()
            .filter(|&j| j != i && kind(j) == kind(i))
            .collect()
    }

    /// Edit › Paste Stitch Settings: the copied object's stitch type and
    /// settings onto the selection. Each object keeps its own thread, order
    /// and start/end points.
    pub fn paste_settings(&mut self) {
        let Some(src) = self.layout.settings_clip.clone() else {
            return;
        };
        // (Not onto an outline selected along with its shape: its settings
        // are its own.)
        let idx = self.subjects();
        if idx.is_empty() {
            return;
        }
        let mut n = 0;
        let _ = self.structural(|d| {
            for &i in &idx {
                give_settings(&mut d.shapes[i], &src);
                n += 1;
            }
            Ok(())
        });
        self.status = trn!(
            "Pasted stitch settings onto {n} object.",
            "Pasted stitch settings onto {n} objects.",
            n = n
        );
    }

    /// Edit › Select Same Stitch Type.
    pub fn select_same_kind(&mut self) {
        let Some(i) = self.sel_index() else { return };
        let kind = self.doc.shapes[i].params.kind.unwrap_or(Kind::Fill);
        let same: Vec<usize> = (0..self.doc.shapes.len())
            .filter(|&j| self.doc.shapes[j].params.kind.unwrap_or(Kind::Fill) == kind)
            .collect();
        let n = same.len();
        self.set_selection(&same);
        self.status = trn!(
            "{n} object selected: {kind}.",
            "{n} objects selected: {kind}.",
            n = n,
            kind = tr(crate::widgets::kind_name(kind))
        );
    }

    /// Object › Path › Reverse Direction: each selected path the other way
    /// round, so a satin or run sews from its other end.
    pub fn reverse_paths(&mut self) {
        let idx = self.sel_indices();
        if idx.is_empty() {
            return;
        }
        let r = self.structural(|d| {
            d.edit_paths_with(&idx, |p| {
                Some(p.iter().map(zigzag::bezier::reversed).collect())
            })?;
            Ok(())
        });
        self.status = match r {
            Ok(()) => tr("Reversed: it sews from the other end now.").into(),
            Err(e) => tr!("Couldn't reverse: {error}", error = format!("{e:#}")),
        };
    }

    /// Where the objects with these uids are among the objects now.
    pub(crate) fn uid_indices(&self, uids: &[usize]) -> Vec<usize> {
        let wanted: std::collections::HashSet<usize> = uids.iter().copied().collect();
        (0..self.doc.shapes.len())
            .filter(|&i| wanted.contains(&self.doc.shapes[i].uid))
            .collect()
    }

    /// The objects with `uids` moved to just before the one with uid
    /// `before` (none: to the end) in `d`'s sewing order, keeping their own
    /// order among themselves.
    pub(crate) fn reorder(d: &mut Document, uids: &[usize], before: Option<usize>) {
        let wanted: std::collections::HashSet<usize> = uids.iter().copied().collect();
        let (moving, stays): (Vec<_>, Vec<_>) = std::mem::take(&mut d.shapes)
            .into_iter()
            .partition(|s| wanted.contains(&s.uid));
        let at = before
            .and_then(|u| stays.iter().position(|s| s.uid == u))
            .unwrap_or(stays.len());
        let mut stays = stays;
        let rest = stays.split_off(at);
        d.shapes = stays.into_iter().chain(moving).chain(rest).collect();
    }

    /// Layers dropped in the Layers list: the objects at `moving` put into
    /// the group `group` (None: out of every group) and sewn just before
    /// the one at `before` (past the last: at the end). One undo step.
    /// False when nothing came of it.
    pub(crate) fn drop_layers(
        &mut self,
        moving: &[usize],
        before: usize,
        group: Option<&str>,
    ) -> bool {
        let uids: Vec<usize> = moving
            .iter()
            .filter_map(|&i| self.doc.shapes.get(i))
            .map(|s| s.uid)
            .collect();
        let mut in_moving = vec![false; self.doc.shapes.len()];
        for &i in moving {
            if let Some(slot) = in_moving.get_mut(i) {
                *slot = true;
            }
        }
        // (The first that isn't moving, from there on: where they go.)
        let before = (before..self.doc.shapes.len())
            .find(|&i| !in_moving[i])
            .map(|i| self.doc.shapes[i].uid);
        let label = match moving {
            [i] => self.names.get(*i).cloned().unwrap_or_default(),
            many => trn!("{n} layer", "{n} layers", n = many.len()),
        };
        let moving = moving.to_vec();
        let done = self.structural(|d| {
            d.regroup(&moving, group)?;
            Self::reorder(d, &uids, before);
            Ok(())
        });
        match done {
            Ok(()) => {
                self.status = match group {
                    Some(g) => tr!(
                        "Moved {what} into {group}.",
                        what = label,
                        group = self.group_label(g)
                    ),
                    None => tr!("Moved {what} out of its group.", what = label),
                };
                true
            }
            Err(e) => {
                self.status = tr!("Couldn't move {what}: {error}", what = label, error = e);
                false
            }
        }
    }

    /// Object › Group: the selected objects made one group, sewn together
    /// where the last of them is.
    pub fn group_selected(&mut self) {
        let sel = self.sel_indices();
        if self.subjects().len() < 2 {
            self.status = tr("Select two or more layers to group.").into();
            return;
        }
        let uids: Vec<usize> = sel.iter().map(|&i| self.doc.shapes[i].uid).collect();
        let last = sel.iter().copied().max().unwrap_or(0);
        let before = self.doc.shapes.get(last + 1).map(|s| s.uid);
        let mut made = None;
        let done = self.structural(|d| {
            made = Some(d.group(&sel)?);
            Self::reorder(d, &uids, before);
            Ok(())
        });
        match done {
            Ok(()) => {
                // (Shown shut, as one thing, and selected as that.)
                let members = made.map(|g| self.group_members(&g)).unwrap_or_default();
                self.set_selection(&members);
                self.status = trn!("Grouped {n} layer.", "Grouped {n} layers.", n = members.len());
            }
            Err(e) => self.status = tr!("Couldn't group: {error}", error = e),
        }
    }

    /// Object › Ungroup: the selected objects taken out of the group each
    /// is in (a group left empty is gone).
    pub fn ungroup_selected(&mut self) {
        let sel = self.sel_indices();
        let uids: Vec<usize> = sel.iter().map(|&i| self.doc.shapes[i].uid).collect();
        let mut out = 0;
        let done = self.structural(|d| {
            out = d.ungroup(&sel)?;
            if out == 0 {
                anyhow::bail!("{}", tr("nothing selected is in a group"));
            }
            Ok(())
        });
        match done {
            Ok(()) => {
                let now = self.uid_indices(&uids);
                self.set_selection(&now);
                self.status = trn!(
                    "Took {n} layer out of its group.",
                    "Took {n} layers out of their group.",
                    n = out
                );
            }
            Err(e) => self.status = tr!("Couldn't ungroup: {error}", error = e),
        }
    }

    /// Move the objects at `moving` to just before the one at `before`
    /// (as they're numbered now; past the last: to the end) in the sewing
    /// order, keeping their own order among themselves. One undo step;
    /// nothing, and false, when that's where they are already.
    pub(crate) fn move_layers(&mut self, moving: &[usize], before: usize) -> bool {
        let n = self.doc.shapes.len();
        let mut moving: Vec<usize> = moving.iter().copied().filter(|i| *i < n).collect();
        moving.sort_unstable();
        moving.dedup();
        if moving.is_empty() {
            return false;
        }
        let before = before.min(n);
        let mut in_moving = vec![false; n];
        for &i in &moving {
            in_moving[i] = true;
        }
        let stays = |i: &usize| !in_moving[*i];
        let mut order: Vec<usize> = (0..before).filter(stays).collect();
        order.extend(&moving);
        order.extend((before..n).filter(stays));
        if order.iter().enumerate().all(|(k, i)| k == *i) {
            return false;
        }
        let label = match moving.as_slice() {
            [i] => self.names.get(*i).cloned().unwrap_or_default(),
            many => trn!("{n} layer", "{n} layers", n = many.len()),
        };
        let done = self.structural(|d| {
            let mut old: Vec<Option<zigzag::svg::Shape>> = std::mem::take(&mut d.shapes)
                .into_iter()
                .map(Some)
                .collect();
            d.shapes = order.iter().filter_map(|&i| old[i].take()).collect();
            Ok(())
        });
        if done.is_ok() {
            self.status = tr!("Moved {what} in the sewing order.", what = label);
        }
        done.is_ok()
    }

    pub(crate) fn move_selected(&mut self, delta: isize) {
        if let Some(i) = self.sel_index() {
            let j = i as isize + delta;
            if j >= 0 && (j as usize) < self.doc.shapes.len() {
                let _ = self.structural(|d| {
                    d.shapes.swap(i, j as usize);
                    Ok(())
                });
            }
        }
    }

    /// Add a file's artwork to the document (Illustrator's Place): an SVG,
    /// an image to trace, or a machine file, whose stitches come in as
    /// manual-stitch objects at the size they were digitized.
    pub fn place_svg(&mut self, path: &Path) {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if zigzag::trace::is_image(&ext) {
            self.open_image(path, crate::trace_ui::Target::Place);
            return;
        }
        if zigzag::formats::READABLE_FORMATS.contains(&ext.as_str()) {
            self.place_stitches(path, &ext);
            return;
        }
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                self.status = tr!("Couldn't read {file}: {error}", file = path.display(), error = e);
                return;
            }
        };
        let omitted_images = zigzag::document::references::reference_free_svg(&text)
            .is_ok_and(|clean| clean != text);
        let mut added = Vec::new();
        match self.structural(|d| {
            added = d.add_svg(&text, zigzag::document::Placement::default())?;
            Ok(())
        }) {
            Ok(()) => {
                self.set_selection(&added);
                self.status = trn!(
                    "Placed {file} ({n} object).",
                    "Placed {file} ({n} objects).",
                    n = added.len(),
                    file = path.display()
                );
                if let Some(s) = self.fit_to_hoop(true) {
                    self.status = tr!(
                        "Placed {file}. It was bigger than the hoop, so it's scaled to {percent}%. Undo puts it back to full size.",
                        file = path.display(),
                        percent = format!("{:.0}", s * 100.0)
                    );
                }
                if omitted_images {
                    self.status = tr!(
                        "Placed the vector artwork. Open the SVG to keep its reference images."
                    )
                    .into();
                }
            }
            Err(e) => {
                self.status = tr!(
                    "Couldn't place {file}: {error}",
                    file = path.display(),
                    error = format!("{e:#}")
                )
            }
        }
    }
}

impl Studio {
    /// Place a machine file: its stitches come in as manual stitches at the
    /// size they were digitized (scaled, they'd be longer or shorter than
    /// they were made to be), in one group named after the file, selected.
    fn place_stitches(&mut self, path: &Path, ext: &str) {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.status = tr!("Couldn't read {file}: {error}", file = path.display(), error = e);
                return;
            }
        };
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut added = Vec::new();
        match self.structural(|d| {
            added =
                d.place_stitch_file(&bytes, ext, &name, zigzag::document::Placement::default())?;
            Ok(())
        }) {
            Ok(()) => {
                self.set_selection(&added);
                self.status = trn!(
                    "Placed {file} ({n} object).",
                    "Placed {file} ({n} objects).",
                    n = added.len(),
                    file = path.display()
                );
            }
            // (Not a file of the kind its name says, or one with no stitches.)
            Err(e) => {
                self.status = tr!(
                    "Couldn't read {file}: {error}",
                    file = path.display(),
                    error = format!("{e:#}")
                )
            }
        }
    }
}

impl eframe::App for Studio {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_file_dialog();
        if let Some(c) = &mut self.capture {
            c.frame(ctx);
        }
        let calls_done = self.handle_mcp(Some(ctx));
        let handed_done = self.take_handed_over(ctx);
        if !(calls_done && handed_done) {
            // Calls (or files from another launch) may be waiting on a
            // gesture or a dialog: look again soon (their arrival was the
            // only wake-up).
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if let Some(mut m) = self.native_menu.take() {
            for a in m.poll() {
                if !self.previewing() {
                    self.run_action(a);
                }
            }
            // The menu bar's enabled / checked states, ten times a second at
            // most (not every frame: each item asks about the selection).
            let now = ctx.input(|i| i.time);
            if now - self.menu_synced >= 0.1 || now < self.menu_synced {
                // While typing (a field, or text on the canvas), the Edit
                // menu's keys belong to the text.
                let typing = ctx.egui_wants_keyboard_input() || self.lettering.typing.is_some();
                m.sync(self, typing);
                self.menu_synced = now;
            }
            self.native_menu = Some(m);
        }
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        immediate_scrolling(&mut raw_input.events);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // A launch from now on opens a window of its own once this one is
        // gone, rather than handing it files that would never open.
        if let Some(i) = &self.inbox {
            i.close();
        }
        // Agents still working stop with the app (they'd go on editing
        // nothing, holding their chats).
        self.agent.stop();
        for t in &mut self.tabs.list {
            if t.chat.running() {
                self.agent.stop_parked(&mut t.chat);
            }
        }
        // Quitting from the menu bar ends the app without a closing frame.
        self.flush_session();
        if let Some(g) = &self.gpu {
            g.borrow_mut().destroy();
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        crate::app_icon::sync(ui.ctx());
        crate::lights::sync(crate::chrome::bars(ui.ctx()).titlebar);
        crate::profile::whole_frame(frame.info().cpu_usage);
        if let Some(mut b) = self.render_bench.take() {
            b.tick(self, ui.ctx(), frame.info().cpu_usage);
            self.render_bench = Some(b);
        }
        self.frame(ui);
        // A copy from a panel button, this frame.
        self.flush_system_clipboard(ui.ctx());
        if crate::profile::enabled() {
            // Profiling: frame after frame, for steady readings.
            ui.ctx().request_repaint();
        }
    }
}

/// An MCP call made, its answer waiting for the worker's plan (see
/// [`Studio::handle_mcp`]): the answer so far, the design problems before
/// it, and the document it was made in.
pub(crate) struct WaitingCall {
    call: crate::mcp::Call,
    at: Instant,
    result: crate::mcp::ToolResult,
    before: Vec<(Option<String>, String)>,
    tab: usize,
    rec: u32,
}

impl Studio {
    /// Answer queued MCP tool calls (on the UI thread, between frames).
    /// False when they have to wait.
    ///
    /// With `ctx` (the app; tests may pass none), a big design's edit
    /// asked for a short answer is made here and its stitches planned on
    /// the worker, as the person's own edits are: the answer goes once the
    /// plan is back (it says what the edit broke), and the next call waits
    /// for it, so each still starts from the stitches as they are. The
    /// window keeps drawing meanwhile, where planning here would freeze it.
    pub fn handle_mcp(&mut self, ctx: Option<&egui::Context>) -> bool {
        if self.mcp.is_none() {
            return true;
        }
        // (An agent's call doesn't wait out a pause in editing.)
        if self.mcp.as_ref().is_some_and(|s| s.has_pending()) {
            self.hurry_plan();
        }
        if self.mcp_waiting.is_some() || self.planner.pending {
            // (The worker wakes the window when it's done.)
            self.take_plan();
            if self.planner.pending {
                return true;
            }
            if let Some(w) = self.mcp_waiting.take() {
                // The plan it waited for never came (set aside for a look
                // at another tab, or the worker failed): planned here, so
                // the answer isn't about the stitches from before the edit.
                if self.dirty && (self.tabs.active, self.session.rec) == (w.tab, w.rec) {
                    self.replan();
                }
                self.answer_waiting(w);
            }
        }
        if self.mid_gesture() {
            return !self.mcp.as_ref().is_some_and(|s| s.has_pending());
        }
        // One at a time: a call that leaves its answer waiting on the
        // worker holds the rest back, in order.
        while let Some(call) = self.mcp.as_ref().and_then(|s| s.try_recv()) {
            let at = Instant::now();
            // Its client gave up waiting (a dialog was open): it was told
            // the call failed, so running it now would surprise it.
            if at > call.deadline {
                continue;
            }
            // The panel's agent was stopped (Stop, Send Now, its time up)
            // while this call of its waited here, for a drag or a plan:
            // it's not run after all, on whatever document is in front, or
            // as part of the next turn.
            if call.panel
                && (self.agent_tab().is_none()
                    || crate::agent::run_ended_at().is_some_and(|ended| call.sent() <= ended))
            {
                let _ = call.reply.send(crate::mcp::ToolResult::error("That turn has ended."));
                continue;
            }
            if let Some(ctx) = ctx
                && self.plans_later(&call)
            {
                let before = self.problems();
                let (tab, rec) = (self.tabs.active, self.session.rec);
                self.batching = true;
                let result = self.answer_call(&call.name, &call.args, call.panel);
                self.batching = false;
                if self.undo.len() > UNDO_STEPS {
                    let extra = self.undo.len() - UNDO_STEPS;
                    self.undo.drain(..extra);
                }
                let w = WaitingCall {
                    call,
                    at,
                    result,
                    before,
                    tab,
                    rec,
                };
                if w.result.is_error || !(self.dirty || self.dirty_needs_plan()) {
                    // (A call that changed something and then failed: the
                    // next starts from the stitches as they are.)
                    if self.dirty || self.dirty_needs_plan() {
                        self.replan();
                    }
                    self.answer_waiting(w);
                    continue;
                }
                self.plan_changes(ctx);
                if self.planner.pending {
                    self.mcp_waiting = Some(w);
                    return true;
                }
                // (Planned here after all.)
                self.answer_waiting(w);
                continue;
            }
            let result = self.answer_call(&call.name, &call.args, call.panel);
            self.mcp_ui.note(&call.name, &call.args, at, &result);
            self.log_call(&call.name, &call.args, at, &result);
            let _ = call.reply.send(result);
        }
        true
    }

    /// Whether `call` is one [`handle_mcp`] answers once the worker has
    /// planned what it changed: a short answer asked for, on a design big
    /// enough to plan on the worker, in the document in front, by a tool
    /// that edits without reading the stitches (or switching documents).
    fn plans_later(&self, call: &crate::mcp::Call) -> bool {
        let tool = call.name.as_str();
        self.planner.slow
            && call.args.get("terse").and_then(serde_json::Value::as_bool) == Some(true)
            && !crate::tools::reads_stitches(tool)
            && !matches!(tool, "batch" | "trace_image" | "undo" | "redo")
            && !changes_tabs(tool, &call.args)
            && self
                .agent_tab()
                .filter(|_| call.panel)
                .is_none_or(|chat| {
                    self.agent.follow.and_then(|rec| self.tab_of(rec)).unwrap_or(chat)
                        == self.tabs.active
                })
    }

    /// Send a waiting call's answer, with the design problems its edit
    /// made (unless the document in front changed while it waited).
    fn answer_waiting(&mut self, w: WaitingCall) {
        let mut result = w.result;
        if !result.is_error
            && (self.tabs.active, self.session.rec) == (w.tab, w.rec)
            && let Some(crate::mcp::Content::Text(text)) = result.content.first_mut()
            && let Ok(mut v @ serde_json::Value::Object(_)) =
                serde_json::from_str::<serde_json::Value>(text)
        {
            if self.planner.failed {
                // (No plan of the edit to check: said, not passed off as
                // nothing new being wrong.)
                v["plan_failed"] = "The stitches couldn't be planned after this edit, so its problems aren't known. Undo it, or change the object and try again.".into();
            } else {
                v["new_problems"] = serde_json::Value::Array(self.new_problems(&w.before));
            }
            *text = v.to_string();
        }
        let call = w.call;
        self.mcp_ui.note(&call.name, &call.args, w.at, &result);
        self.log_call(&call.name, &call.args, w.at, &result);
        let _ = call.reply.send(result);
    }

    /// A dialog previews into the document, or something is dragged: an
    /// agent's call or another launch's file waits (the drag works from the
    /// document as it was when it began, and would drop an edit made under
    /// it).
    pub(crate) fn mid_gesture(&self) -> bool {
        self.previewing()
            || self.file_dialog_open()
            || self.drag.is_some()
            || self.path_edit.drag.is_some()
            || self.lettering.bracket.is_some()
            || self.tabs.asking
    }

    /// Open what later launches of ZigZag handed over, and the files the
    /// Mac asked to open (`open_documents`), each file in a tab, and bring
    /// the window to the front. False when they have to wait.
    pub(crate) fn take_handed_over(&mut self, ctx: &egui::Context) -> bool {
        use egui::ViewportCommand;
        if std::mem::take(&mut self.focus_again) {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if self.mid_gesture() {
            let pending = self.inbox.as_ref().is_some_and(|i| i.has_pending())
                || crate::open_documents::has_pending()
                || crate::link::has_pending();
            return !pending;
        }
        self.take_links(ctx);
        let mut requests = match &self.inbox {
            Some(i) => i.take(),
            None => Vec::new(),
        };
        let finder = crate::open_documents::take();
        if !finder.is_empty() {
            requests.push(crate::instance::Request {
                files: finder,
                select: None,
                links: Vec::new(),
            });
        }
        if requests.is_empty() {
            return true;
        }
        for r in &requests {
            self.open_handed_over(r);
        }
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        self.focus_again = true;
        ctx.request_repaint();
        true
    }

    /// What `zigzag://` links brought (see `link`): a downloaded design
    /// opens in a tab, in front, like a file opened with ZigZag.
    pub(crate) fn take_links(&mut self, ctx: &egui::Context) {
        use crate::link::Event;
        let mut opened = false;
        for e in crate::link::take() {
            match e {
                Event::Started(name) => self.status = tr!("Downloading {name}…", name = name),
                Event::Failed(why) => self.status = why,
                Event::Ready(path) => {
                    self.load(&path);
                    opened = true;
                }
            }
        }
        if opened {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.focus_again = true;
            ctx.request_repaint();
        }
    }

    /// Another launch's files, as if they'd been opened here.
    pub(crate) fn open_handed_over(&mut self, r: &crate::instance::Request) {
        for l in &r.links {
            crate::link::open(l);
        }
        for f in &r.files {
            self.load(f);
        }
        if !r.files.is_empty()
            && let Some(i) = r.select.filter(|&i| i < self.doc.shapes.len())
        {
            self.select_index(Some(i));
        }
    }

    /// One UI frame. Separate from `eframe::App::ui` so tests can drive it with plain egui.
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.poll_images(&ctx);
        // Settings that follow you, while signed in (see `sync`).
        self.take_account_news();
        self.sync_tick(&ctx);
        crate::units::set_current(self.dock.units);
        // (What's drawn without the studio to hand asks the frame's layout.)
        crate::theme::set_compact(&ctx, self.prefs.compact);
        // A finger is blunter than a pointer: on a touch screen, a touch that
        // lands near a control (within 10 points, twice egui's own
        // allowance) is a touch on it.
        if crate::dock::touch_screen(&ctx) && ctx.global_style().interaction.interact_radius < 10.0 {
            ctx.all_styles_mut(|s| s.interaction.interact_radius = 10.0);
        }
        crate::profile::begin();
        self.sync_ui_scale(&ctx);

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        // Images dropped on the Agent panel go with the prompt (where it
        // was last frame: it's drawn again below).
        let agent_at = self.agent.panel_rect.take();
        let on_agent = agent_at.is_some_and(|r| {
            ctx.input(|i| i.pointer.latest_pos())
                .is_some_and(|p| r.contains(p))
        });
        let dropped: Vec<PathBuf> = if on_agent {
            let (images, rest): (Vec<PathBuf>, Vec<PathBuf>) = dropped.into_iter().partition(|p| {
                p.extension().is_some_and(|e| {
                    zigzag::trace::is_image(&e.to_string_lossy().to_ascii_lowercase())
                })
            });
            for p in images {
                if !self.attach_file(&p) {
                    self.status = tr!("Couldn't attach {file}.", file = p.display());
                }
            }
            rest
        } else {
            dropped
        };
        let openable = |e: &std::ffi::OsStr| {
            let e = e.to_string_lossy().to_ascii_lowercase();
            e == "svg"
                || zigzag::formats::READABLE_FORMATS.contains(&e.as_str())
                || zigzag::trace::is_image(&e)
        };
        if let Some(p) = dropped
            .into_iter()
            .find(|p| p.extension().is_some_and(openable))
        {
            self.load(&p);
        }

        self.flush_system_clipboard(&ctx);
        self.shortcuts(&ctx);
        self.apply_tab_op(&ctx);
        self.tidy_isolation();
        if let Some(h) = self.pending_history.take() {
            self.apply_history(h);
        }
        self.tick_fonts(&ctx);
        self.take_plan();
        crate::profile::mark("input");
        // (A file opened, or a tab come to the front, set up for another
        // machine than the app's: see `follow_app_machine`.)
        self.follow_app_machine();
        // (A design just opened waits a moment for fonts it's downloading,
        // rather than being planned in a stand-in first.)
        if self.dirty && !self.fonts_hold_plan() {
            self.plan_changes(&ctx);
        }
        self.tick_held_plan(&ctx);
        crate::profile::mark("plan");
        self.tick_player(&ctx);
        self.agent_tick(&ctx);
        self.update_title(&ctx);

        if !self
            .snap_memo
            .as_ref()
            .is_some_and(|m| snap_matches(&self.doc, m))
        {
            self.snap_memo = Some(snapshot_of(&self.doc));
        }
        crate::profile::mark("snapshot");

        let pal = crate::theme::pal(&ctx);
        let bars = crate::chrome::bars(&ctx);
        egui::Panel::top("titlebar")
            .exact_size(bars.titlebar)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(pal.toolbar)
                    .inner_margin(egui::Margin::symmetric(crate::chrome::TITLEBAR_PAD, 0)),
            )
            .show(ui, |ui| self.titlebar(ui));
        egui::Panel::bottom("statusbar")
            .exact_size(bars.statusbar)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(pal.toolbar)
                    .inner_margin(egui::Margin::symmetric(10, 0)),
            )
            .show(ui, |ui| self.status_bar(ui));
        egui::Panel::left("tools")
            .exact_size(bars.tools)
            .resizable(false)
            .frame(egui::Frame::new().fill(pal.dock))
            .show(ui, |ui| self.tool_strip(ui));
        // The docks: full panels, or collapsed to a strip of icons.
        self.tidy_agent_dock();
        use crate::dock::Place;
        // The docks' resizable edges, for their grabbers (painted after the
        // canvas, which would cover the half of each over it).
        let mut grabbers = Vec::new();
        // Window › Reset Panels: the docks back to the widths they start
        // at, in both layouts (egui keeps each as it was left, by its id).
        if std::mem::take(&mut self.dock_ui.reset_widths) {
            for id in ["left-dock", "left-dock-compact", "right-dock", "right-dock-compact"] {
                let id = ui.scope_id().with(id);
                ctx.data_mut(|d| d.remove::<egui::PanelState>(id));
            }
        }
        for side in [Place::Left, Place::Right] {
            if !self.dock_shown(side) {
                continue;
            }
            // Separate ids so each mode, and each layout, keeps its own
            // width.
            let compact = self.prefs.compact;
            let id = match (side, self.dock_iconic(side), compact) {
                (Place::Left, false, false) => "left-dock",
                (Place::Left, false, true) => "left-dock-compact",
                (Place::Left, true, _) => "left-dock-icons",
                (_, false, false) => "right-dock",
                (_, false, true) => "right-dock-compact",
                (_, true, _) => "right-dock-icons",
            };
            let mut panel = if side == Place::Left {
                egui::Panel::left(id)
            } else {
                egui::Panel::right(id)
            };
            let resizable = !self.dock_iconic(side);
            panel = if !resizable {
                panel.exact_size(bars.icon_strip).resizable(false)
            } else if side == Place::Left {
                let start = if compact { 240.0 } else { 340.0 };
                panel.default_size(start).min_size(240.0).max_size(560.0)
            } else if compact {
                // (Starts at its narrowest, its panels fitted to it: see
                // `theme::narrow`.)
                panel
                    .default_size(RIGHT_DOCK_NARROWEST)
                    .min_size(RIGHT_DOCK_NARROWEST)
                    .max_size(460.0)
            } else {
                // (The stitch types in one row, those that don't fit
                // under its "…"; wider, there's room for them all and for
                // the Transform panel's rows side by side.)
                panel
                    .default_size(RIGHT_DOCK_START)
                    .min_size(RIGHT_DOCK_NARROWEST)
                    .max_size(460.0)
            };
            // A wider band to take hold of the edge in (a finger's, on a
            // touch screen) than egui's few points; the contents keep theirs.
            let grab = ui.style().interaction.resize_grab_radius_side;
            ui.style_mut().interaction.resize_grab_radius_side =
                crate::dock::grab_radius(&ctx, grab);
            let shown = panel
                .frame(egui::Frame::new().fill(pal.dock))
                .show(ui, |ui| {
                    ui.style_mut().interaction.resize_grab_radius_side = grab;
                    // The dock is as wide as it's been made, and what's in it
                    // is laid out in that width. (Not left to widen it: egui
                    // keeps a panel as wide as its contents have ever been,
                    // so a wider row, shown once, would widen it for good.)
                    let rect = ui.max_rect();
                    let mut inner =
                        ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(*ui.layout()));
                    inner.set_clip_rect(rect.intersect(ui.clip_rect()));
                    self.dock_column(&mut inner, side);
                    ui.advance_cursor_after_rect(rect);
                });
            ui.style_mut().interaction.resize_grab_radius_side = grab;
            if resizable {
                let r = shown.response.rect;
                let edge = if side == Place::Left {
                    r.right()
                } else {
                    r.left()
                };
                // (egui's id for the panel's resize handle.)
                let handle = ui.scope_id().with(id).with("__resize");
                grabbers.push((edge, r.y_range(), handle));
            }
        }
        crate::profile::mark("chrome+docks");
        // The open documents' tabs, over the canvas between the docks.
        egui::Panel::top("doc-tabs")
            .exact_size(crate::tabs::STRIP_H)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(pal.dock))
            .show(ui, |ui| self.doc_tabs(ui));
        egui::CentralPanel::no_frame().show(ui, |ui| {
            if self.review.showing.is_some() {
                self.review_canvas(ui);
            } else {
                self.canvas(ui);
            }
        });
        for (x, ys, handle) in grabbers {
            crate::dock::paint_grabber(ui, x, ys, handle);
        }
        crate::profile::mark("canvas");
        self.floating_panels(&ctx);
        self.torn_toolbars(&ctx);
        self.panel_drag(&ctx);
        self.text_window(&ctx);
        self.typing_box(&ctx, self.canvas_rect);
        self.note_editor(&ctx);
        self.annotation_bar(&ctx);
        crate::profile::mark("typing_box");
        self.offset_window(&ctx);
        self.corner_window(&ctx);
        self.simplify_window(&ctx);
        self.design_window(&ctx);
        self.machine_window(&ctx);
        self.wlan_window(&ctx);
        self.cleanup_window(&ctx);
        self.swatch_window(&ctx);
        self.share_window(&ctx);
        self.library_window(&ctx);
        self.shape_window(&ctx);
        self.rotate_window(&ctx);
        self.trace_window(&ctx);
        self.close_prompt(&ctx);
        self.quit_prompt(&ctx);
        self.settings_window(&ctx);
        self.update_tick(&ctx);
        self.update_window(&ctx);
        self.crash_window(&ctx);
        self.about_window(&ctx);
        self.support_window(&ctx);
        self.font_warning_window(&ctx);

        // (Not on every frame of dragging a panel or a divider: when it's let go.)
        if self.dock != self.dock_saved && !ctx.input(|i| i.pointer.any_down()) {
            self.dock.save();
            self.dock_saved = self.dock.clone();
        }

        // Coalesce a slider drag (or any burst of edits) into one undo step.
        let changed_this_frame = !self
            .snap_memo
            .as_ref()
            .is_some_and(|m| snap_matches(&self.doc, m));
        if changed_this_frame {
            self.snap_memo = Some(snapshot_of(&self.doc));
        }
        let differs_stable = (changed_this_frame || self.review.annotating)
            && !docs_snap_eq(&self.doc, &self.stable);
        // Structural edits (delete, move, paste…) push their own undo step and
        // update `stable`; only in-place edits are coalesced here. (Not a
        // dialog's preview: that isn't an edit until it's kept.)
        let edited = changed_this_frame
            && differs_stable
            && self.drag.is_none()
            && !self.previewing();
        if edited {
            if !self.editing {
                self.push_undo(self.stable.clone());
                self.redo.clear();
                self.editing = true;
            }
            self.dirty = true;
            self.modified = true;
            ctx.request_repaint();
        } else if self.editing && !ctx.input(|i| i.pointer.any_down()) {
            self.editing = false;
            self.stable = self.doc.clone();
        }
        self.keep_session(&ctx);
        // Pinning comments ends with another tool or an edit of one's own.
        // (Settings changed in place don't make a new revision: those are
        // told by what the last undo step left.)
        let edited = edited || (self.review.annotating && differs_stable);
        self.watch_annotating(edited);
        crate::profile::mark("undo+session");
        crate::profile::end();
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let name = if self.doc.name.is_empty() {
            tr("untitled")
        } else {
            &self.doc.name
        };
        let title = format!("{}{} — ZigZag", if self.modified { "• " } else { "" }, name);
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if (self.picker.is_some()
            || self.layout.offset_dialog.is_some()
            || self.previewing()
            || self.layout.cleanup_dialog.is_some()
            || self.shapes.dialog.is_some()
            || self.trace.is_some()
            || self.dock_ui.flyout.is_some())
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.close_picker();
            self.layout.offset_dialog = None;
            // Cancel any preview.
            self.cancel_previews();
            self.layout.cleanup_dialog = None;
            self.shapes.dialog = None;
            if self.trace.take().is_some() {
                self.status = tr("Trace canceled.").into();
            }
            self.dock_ui.flyout = None;
            return;
        }
        // A modal dialog with a live preview takes no other commands.
        if self.previewing() {
            return;
        }
        // Typing with the Type tool: every key is text (Escape ends it in
        // the typing box).
        if self.lettering.typing.is_some() {
            return;
        }
        // Reviewing an agent's work: its own keys (and while something
        // covers the canvas, nothing else).
        if self.review_keys(ctx) {
            return;
        }
        if self.pen_keys(ctx)
            || self.curvature_keys(ctx)
            || self.lasso_keys(ctx)
            || self.build_keys(ctx)
            || self.direct_keys(ctx)
            || self.shape_keys(ctx)
            || self.rotate_keys(ctx)
        {
            return;
        }
        self.action_shortcuts(ctx);
        self.layout_shortcuts(ctx);
        if !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            // A point, corner or path-text bracket being dragged: Escape calls it off.
            if self.path_edit.drag.is_some() {
                self.cancel_point_drag();
                return;
            }
            if self.lettering.bracket.is_some() {
                self.call_off_bracket();
                return;
            }
            if self.tool == Tool::Select && self.exit_group() {
                return;
            }
            self.set_selection(&[]);
            self.tool = Tool::Select;
            self.view_tools.measure = None;
        }
    }

    pub(crate) fn toggle_play(&mut self) {
        if self.playing {
            self.playing = false;
        } else {
            // (From the Shapes view, it's of the design as it is now.)
            self.hurry_plan();
            let total = self.design.stitch_count();
            if self.player.is_none_or(|p| p >= total) {
                self.player = Some(0);
            }
            self.playing = true;
        }
    }

    fn tick_player(&mut self, ctx: &egui::Context) {
        if !self.playing {
            return;
        }
        let total = self.design.stitch_count();
        self.player_acc += self.speed * ctx.input(|i| i.stable_dt).min(0.1);
        let step = self.player_acc.floor() as usize;
        self.player_acc -= step as f32;
        let p = (self.player.unwrap_or(0) + step).min(total);
        // (At the end it's the whole design again, not a stitch count that
        // the next edit's stitches would be past.)
        self.player = (p < total).then_some(p);
        if p >= total {
            self.playing = false;
        }
        ctx.request_repaint();
    }
}

// ---------------------------------------------------------------- canvas

impl Studio {
    /// Open or close the window that sends to the document's machine
    /// (File › Send to Machine, and the toolbar's Send button): Send to
    /// Machine for one on the network or that reads a USB drive, else the
    /// Skitch window, connecting when it opens.
    pub fn send_action(&mut self) {
        if self.sends_by_window() {
            self.toggle_wlan_window();
        } else {
            self.toggle_machine_window();
        }
    }

    /// The object under `p`: inside the entered group first, then anywhere.
    /// (Not a locked or hidden one: the pointer goes through those to what's
    /// under them.)
    ///
    /// A shape's outline is part of the shape: over it, the object is the
    /// shape (whose task bar has the outline's row), so there's one way to
    /// pick the two on the canvas. The outline by itself is picked from
    /// its row in Layers.
    pub(crate) fn pick(&self, p: P, tol: f64) -> Option<usize> {
        if self.scope().is_some()
            && let Some(i) = canvas::hit_test_where(&self.doc.shapes, p, tol, |i| {
                self.in_scope(i) && self.free(i)
            })
        {
            return Some(self.shape_of(i));
        }
        canvas::hit_test_where(&self.doc.shapes, p, tol, |i| self.free(i)).map(|i| self.shape_of(i))
    }

    /// The shape that object `i` is the outline of, or `i` itself: for
    /// anything else, and for an outline whose shape can't be picked
    /// (locked or hidden), which is then all there is to pick.
    pub(crate) fn shape_of(&self, i: usize) -> usize {
        let Some(s) = self.doc.shapes.get(i).filter(|s| s.outline) else {
            return i;
        };
        self.doc
            .shapes
            .iter()
            .position(|f| f.id == s.id && f.part == zigzag::svg::Part::Fill)
            .filter(|&f| self.free(f) && self.in_scope(f) == self.in_scope(i))
            .unwrap_or(i)
    }

    /// The objects a selection box from `a` to `b` touches: any part of
    /// their outline or fill inside it, among those that can be selected
    /// (in the entered group, if one is; not locked, not hidden).
    pub(crate) fn in_box(&self, a: P, b: P) -> Vec<usize> {
        let (lo, hi) = (
            P::new(a.x.min(b.x), a.y.min(b.y)),
            P::new(a.x.max(b.x), a.y.max(b.y)),
        );
        (0..self.doc.shapes.len())
            .filter(|&i| {
                self.in_scope(i) && self.free(i) && touches_box(&self.doc.shapes[i], lo, hi)
            })
            .collect()
    }

    /// Whether object `i` can be selected and moved: not locked, not
    /// hidden.
    pub(crate) fn free(&self, i: usize) -> bool {
        self.doc
            .shapes
            .get(i)
            .is_some_and(|s| !s.params.locked() && !s.params.hidden())
    }

    /// The gaps Connect sews across in the open, lit up while its bar is
    /// in hand: these are the stitches that will show.
    /// The thread's connections between objects, to see and reshape like
    /// a path, with the Selection or Direct Selection tool. One under the
    /// pointer lights up yellow; a click on it takes it in hand, and it
    /// stays yellow with its points until something else on the canvas is
    /// clicked or something else is selected (or Escape): the panels can
    /// be used meanwhile, to find it in Layers. So does the route of an object that's selected. In hand:
    /// drag a point to move it, drag the small dot in the middle of a
    /// stretch to add a point there, double-click a point (or right-click
    /// it) to take it out. The design changes only when the way does (one
    /// undo step each time): a connection the planner made becomes the
    /// object's own route with the first change to it.
    fn route_handles(&mut self, ui: &mut egui::Ui, painter: &egui::Painter, rect: Rect) {
        let [r, g, b] = crate::tools::ROUTE_RGB;
        let yellow = Color32::from_rgb(r, g, b);
        let edge = Color32::from_rgba_unmultiplied(0, 0, 0, 150);
        self.route_hover = None;
        let editing = matches!(self.tool, Tool::Select | Tool::Direct)
            && !self.review.annotating
            && self.drag.is_none()
            && self.path_edit.drag.is_none();
        if !editing {
            self.route_drag = None;
            self.route_active = None;
            return;
        }
        if ui.input(|i| i.key_pressed(Key::Escape))
            || (self.route_active.is_some() && self.route_with != self.selected_uids())
        {
            self.route_active = None;
            self.route_drag = None;
        }
        // (Whether the pointer is on any of it: a press anywhere else on
        // the canvas lets go of the one in hand.)
        let mut on_it = false;
        // (What's to be done, once they've been gone through.)
        let mut set: Option<(usize, Vec<(f64, f64)>)> = None;
        let ways = self.connections();
        // (The one in hand may have been taken away since, as by a cut
        // asked for in Layers.)
        if self.route_active.is_some_and(|uid| ways.iter().all(|c| c.uid != uid)) {
            self.let_go_of_route();
        }
        // One under the pointer: lit, and a click takes it in hand.
        if self.route_drag.is_none()
            && let Some(at) = ui.ctx().pointer_hover_pos().filter(|p| rect.contains(*p))
            && let Some(c) = self.connector_at(rect, at, &ways)
            && self.route_active != Some(c.uid)
        {
            self.route_hover = Some(c.uid);
            let pts: Vec<Pos2> = c
                .way
                .iter()
                .map(|&q| self.view.to_screen(rect, q))
                .collect();
            painter.add(egui::Shape::line(pts.clone(), egui::Stroke::new(4.0, edge)));
            painter.add(egui::Shape::line(pts, egui::Stroke::new(2.0, yellow)));
            let resp = ui
                .interact(
                    Rect::from_center_size(at, Vec2::splat(16.0)),
                    ui.make_persistent_id("route-connector"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tr("Click to reshape how the thread gets here"));
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Reshape this connection"))
            });
            on_it |= resp.hovered();
            if resp.clicked() {
                self.take_route(c.uid);
            }
        }
        // The ones in hand: clicked, or their object selected.
        let selected: std::collections::HashSet<usize> = self
            .sel_indices()
            .iter()
            .filter_map(|&i| self.doc.shapes.get(i).map(|s| s.uid))
            .collect();
        for c in ways.iter() {
            let shown = self.route_active == Some(c.uid) || (c.kept && selected.contains(&c.uid));
            if !shown {
                continue;
            }
            let uid = c.uid;
            // The way as it is (a kept route's own points; one the planner
            // made, in as few as go the same way), or as the drag in hand
            // has it.
            let base = if c.kept {
                c.way.clone()
            } else {
                crate::tools::simplified(&c.way, 1.5)
            };
            let mut way = base.clone();
            let mut held = None;
            if let Some(d) = self.route_drag.filter(|d| d.uid == uid) {
                if d.insert {
                    way.insert((d.k + 1).min(way.len() - 1), d.at);
                } else if let Some(q) = way.get_mut(d.k + 1) {
                    *q = d.at;
                }
                held = Some(d.k + 1);
            }
            let pts: Vec<Pos2> = way.iter().map(|&q| self.view.to_screen(rect, q)).collect();
            painter.add(egui::Shape::line(pts.clone(), egui::Stroke::new(3.0, edge)));
            painter.extend(egui::Shape::dashed_line(
                &pts,
                egui::Stroke::new(1.5, yellow),
                6.0,
                3.0,
            ));
            let as_via = |way: &[P]| -> Vec<(f64, f64)> {
                way[1..way.len() - 1]
                    .iter()
                    .map(|q| ((q.x).round() / 10.0, (q.y).round() / 10.0))
                    .collect()
            };
            // Its points.
            for k in 0..way.len() - 2 {
                let at = pts[k + 1];
                let mut hot = held == Some(k + 1);
                let resp = ui
                    .interact(
                        Rect::from_center_size(at, Vec2::splat(14.0)),
                        ui.make_persistent_id(("route-point", uid, k)),
                        Sense::click_and_drag(),
                    )
                    .on_hover_cursor(egui::CursorIcon::Grab);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        tr!("Thread route point {n}", n = k + 1),
                    )
                });
                hot |= resp.hovered();
                on_it |= resp.hovered() || resp.dragged();
                if resp.double_clicked() || resp.secondary_clicked() {
                    let mut left = base.clone();
                    left.remove(k + 1);
                    set = Some((uid, as_via(&left)));
                } else if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
                    self.route_drag = Some(RouteDrag {
                        uid,
                        k,
                        insert: false,
                        at: self.view.to_design(rect, p),
                    });
                } else if resp.drag_stopped()
                    && self
                        .route_drag
                        .is_some_and(|d| d.uid == uid && !d.insert && d.k == k)
                {
                    set = Some((uid, as_via(&way)));
                }
                painter.circle_filled(at, if hot { 6.0 } else { 4.5 }, edge);
                painter.circle_filled(at, if hot { 5.0 } else { 3.5 }, yellow);
            }
            // And, in the middle of each stretch, where one can be added.
            if held.is_none() {
                for k in 0..base.len() - 1 {
                    let (a, b) = (pts[k], pts[k + 1]);
                    if a.distance(b) < 36.0 {
                        continue;
                    }
                    let at = a + (b - a) * 0.5;
                    let resp = ui
                        .interact(
                            Rect::from_center_size(at, Vec2::splat(12.0)),
                            ui.make_persistent_id(("route-add", uid, k)),
                            Sense::drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::Grab)
                        .on_hover_text(tr("Drag to add a point to the thread's route"));
                    on_it |= resp.hovered() || resp.dragged();
                    if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
                        self.route_drag = Some(RouteDrag {
                            uid,
                            k,
                            insert: true,
                            at: self.view.to_design(rect, p),
                        });
                    }
                    let big = resp.hovered();
                    painter.circle_filled(at, if big { 4.5 } else { 3.0 }, edge);
                    painter.circle_filled(at, if big { 3.5 } else { 2.0 }, Color32::WHITE);
                }
            } else if let Some(d) = self.route_drag.filter(|d| d.uid == uid && d.insert) {
                // (The new point is held by the dot it was pulled out of.)
                let resp = ui.interact(
                    Rect::from_center_size(pts[(d.k + 1).min(pts.len() - 1)], Vec2::splat(12.0)),
                    ui.make_persistent_id(("route-add", uid, d.k)),
                    Sense::drag(),
                );
                on_it = true;
                if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
                    self.route_drag = Some(RouteDrag {
                        at: self.view.to_design(rect, p),
                        ..d
                    });
                } else if !ui.input(|i| i.pointer.primary_down()) {
                    set = Some((uid, as_via(&way)));
                }
            }
        }
        if self.route_drag.is_some() {
            ui.ctx().request_repaint();
        } else if !on_it
            && ui.input(|i| i.pointer.primary_pressed())
            && let Some(at) = ui.input(|i| i.pointer.interact_pos())
            && rect.contains(at)
            && ui.ctx().layer_id_at(at).is_none_or(|l| l == ui.layer_id())
        {
            // A press on anything else on the canvas (not in a panel, a
            // menu or a bar, over it or beside it): it's let go.
            self.route_active = None;
        }
        if let Some((uid, via)) = set {
            self.route_drag = None;
            self.take_route(uid);
            self.set_route(uid, via);
        }
    }

    /// Take the connection to object `uid` in hand.
    fn take_route(&mut self, uid: usize) {
        self.route_active = Some(uid);
        self.route_with = self.selected_uids();
    }

    /// Let go of the connection in hand, and of any point of it. (Its
    /// objects are known by their uids, which another document has too.)
    pub(crate) fn let_go_of_route(&mut self) {
        self.route_drag = None;
        self.route_active = None;
        self.route_hover = None;
        self.route_ends = None;
    }

    /// What's selected, by uid, in no order.
    fn selected_uids(&self) -> Vec<usize> {
        let mut uids: Vec<usize> = self
            .sel_indices()
            .iter()
            .filter_map(|&i| self.doc.shapes.get(i).map(|s| s.uid))
            .collect();
        uids.sort_unstable();
        uids
    }

    /// Which objects the connection lit on the canvas goes between, for
    /// the lists. While a plan is behind the document, as they were.
    fn light_route_ends(&mut self) {
        match self.route_hover.or(self.route_active) {
            None => self.route_ends = None,
            Some(uid) if self.plan_is_current() => {
                let ways = self.connections();
                self.route_ends = ways.iter().find(|c| c.uid == uid).map(|c| (c.from, uid));
            }
            Some(_) => {}
        }
    }

    /// The thread's connections from one object to another, each with the
    /// object it leads to: the routes kept with objects (as sewn), and
    /// the ones the planner made by itself.
    pub(crate) fn connections(&self) -> std::rc::Rc<[Connection]> {
        let key = (self.replans, self.doc.rev(), self.doc.shapes.len());
        if let Some((k, ways)) = self.connections_memo.borrow().as_ref()
            && *k == key
        {
            return std::rc::Rc::clone(ways);
        }
        use zigzag::design::TravelHow;
        let d = &self.design;
        // What's sewn just before each object a route leads to begins.
        let mut before: std::collections::HashMap<usize, Option<usize>> =
            std::collections::HashMap::new();
        if !d.routes.is_empty() {
            for block in &d.stitch_shapes {
                let mut last = None;
                for &(_, i) in block.iter().flatten() {
                    if last != Some(i) {
                        before.entry(i).or_insert(last);
                        last = Some(i);
                    }
                }
            }
        }
        let uid_of = |i: usize| self.doc.shapes.get(i).map(|s| s.uid);
        let mut seen = std::collections::HashSet::with_capacity(d.routes.len() + d.travels.len());
        let mut out: Vec<Connection> = d
            .routes
            .iter()
            .filter_map(|(si, way)| {
                let s = self.doc.shapes.get(*si)?;
                // (A plan a step behind the document is left for next frame.)
                (s.params.via.as_ref()?.len() + 2 == way.len()).then(|| {
                    seen.insert(s.uid);
                    Connection {
                        uid: s.uid,
                        from: before.get(si).copied().flatten().and_then(uid_of),
                        way: way.clone(),
                        kept: true,
                        open: true,
                    }
                })
            })
            .collect();
        for t in &d.travels {
            if t.how == TravelHow::Routed {
                continue;
            }
            let Some(pts) = d
                .blocks
                .get(t.block)
                .and_then(|b| b.runs.get(t.run))
                .map(|r| &r.pts)
            else {
                continue;
            };
            let (from, to) = (t.from, t.to.min(pts.len().saturating_sub(1)));
            if to <= from {
                continue;
            }
            // Between two objects: the stitch it leaves isn't the same
            // object's as the one it comes to.
            let whose = |k: usize| {
                d.stitch_shapes
                    .get(t.block)
                    .and_then(|b| b.get(t.run))
                    .and_then(|spans| spans.iter().rev().find(|s| s.0 <= k))
                    .map(|s| s.1)
            };
            let leaves = whose(from);
            if leaves == Some(t.shape) {
                continue;
            }
            let Some(shape) = self.doc.shapes.get(t.shape) else {
                continue;
            };
            if shape.params.via.is_some() || !seen.insert(shape.uid) {
                continue;
            }
            out.push(Connection {
                uid: shape.uid,
                from: leaves.and_then(uid_of),
                way: pts[from..=to].to_vec(),
                kept: false,
                open: matches!(t.how, TravelHow::Open | TravelHow::Blend),
            });
        }
        let ways: std::rc::Rc<[Connection]> = out.into();
        *self.connections_memo.borrow_mut() = Some((key, std::rc::Rc::clone(&ways)));
        ways
    }

    /// The connection under screen point `at`, if one is. One sewn in
    /// the open (a kept route, or the document's Connect or Blend) with
    /// either selection tool; one out of sight under stitches with Direct
    /// Selection alone, where a click isn't taken from what's over it.
    pub(crate) fn connector_at(
        &self,
        rect: Rect,
        at: Pos2,
        ways: &[Connection],
    ) -> Option<Connection> {
        ways.iter()
            .find(|c| {
                (c.open || self.tool == Tool::Direct)
                    && c.way.windows(2).any(|w| {
                        let (a, b) = (
                            self.view.to_screen(rect, w[0]),
                            self.view.to_screen(rect, w[1]),
                        );
                        let ab = b - a;
                        let t = if ab.length_sq() > 0.0 {
                            ((at - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        (a + ab * t).distance(at) <= 5.0
                    })
            })
            .cloned()
    }

    /// Give the object `uid` the thread route `via` (mm): one undo step.
    pub(crate) fn set_route(&mut self, uid: usize, via: Vec<(f64, f64)>) {
        let Some(i) = self.doc.shapes.iter().position(|s| s.uid == uid) else {
            return;
        };
        if self.doc.shapes[i].params.via.as_ref() == Some(&via) {
            return;
        }
        if self
            .structural(|d| {
                d.shapes[i].params.via = Some(via);
                Ok(())
            })
            .is_ok()
        {
            // (Planned with the next frame, on the worker if this design's
            // plans are slow: not here, holding the drag up.)
            self.names = self.doc.object_names();
        }
    }

    fn draw_bridges(&mut self, painter: &egui::Painter, rect: Rect) {
        let Some(until) = self.bridges_peek else {
            return;
        };
        let now = Instant::now();
        if now >= until {
            self.bridges_peek = None;
            return;
        }
        painter.ctx().request_repaint_after(until - now);
        let p = crate::theme::pal(painter.ctx());
        // Over any thread color: a dark edge, then the highlight.
        let edge = Color32::from_rgba_unmultiplied(0, 0, 0, 170);
        // (What shows, in the warning's color; what blends in, the accent.)
        let all = self
            .design
            .bridges
            .iter()
            .map(|&(a, b)| (vec![a, b], p.warning))
            .chain(self.design.blends.iter().map(|g| (g.clone(), p.accent)));
        for (way, color) in all {
            let pts: Vec<Pos2> = way.iter().map(|&q| self.view.to_screen(rect, q)).collect();
            let Some((&a, &b)) = pts.first().zip(pts.last()) else {
                continue;
            };
            painter.add(egui::Shape::line(pts.clone(), egui::Stroke::new(5.0, edge)));
            painter.add(egui::Shape::line(pts, egui::Stroke::new(2.5, color)));
            for q in [a, b] {
                painter.circle_filled(q, 4.5, edge);
                painter.circle_filled(q, 3.0, color);
            }
        }
    }

    /// Dim everything outside the entered group.
    fn draw_isolation(&self, painter: &egui::Painter, rect: Rect) {
        let Some(g) = self.scope() else {
            return;
        };
        let members = self.group_members(g);
        let mut b = Bounds::empty();
        for &i in &members {
            let sb = shape_bounds(&self.doc.shapes[i]);
            if !sb.is_empty() {
                b.add(sb.min);
                b.add(sb.max);
            }
        }
        if b.is_empty() {
            return;
        }
        let a = self.view.to_screen(rect, b.min);
        let z = self.view.to_screen(rect, b.max);
        let spot = Rect::from_two_pos(a, z).expand(10.0);
        let desk = crate::theme::pal(painter.ctx()).desk;
        let wash = Color32::from_rgba_unmultiplied(desk.r(), desk.g(), desk.b(), 185);
        for r in [
            Rect::from_min_max(rect.min, egui::pos2(rect.max.x, spot.min.y)),
            Rect::from_min_max(egui::pos2(rect.min.x, spot.max.y), rect.max),
            Rect::from_min_max(
                egui::pos2(rect.min.x, spot.min.y),
                egui::pos2(spot.min.x, spot.max.y),
            ),
            Rect::from_min_max(
                egui::pos2(spot.max.x, spot.min.y),
                egui::pos2(rect.max.x, spot.max.y),
            ),
        ] {
            let r = r.intersect(rect);
            if r.is_positive() {
                painter.rect_filled(r, 0.0, wash);
            }
        }
        painter.rect_stroke(
            spot,
            4.0,
            Stroke::new(1.0, Color32::from_gray(128).gamma_multiply(0.6)),
            egui::StrokeKind::Outside,
        );
    }

    /// The breadcrumb shown while inside a group: Document › flower › petals.
    fn isolation_bar(&mut self, ctx: &egui::Context, id: egui::Id, rect: Rect) {
        if self.layout.isolated.is_empty() {
            return;
        }
        let mut go_to: Option<usize> = None;
        egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(rect.left_top() + Vec2::new(12.0, 10.0))
            .constrain_to(rect)
            .show(ctx, |ui| {
                ui.set_max_width(crate::theme::canvas_bar_width(rect));
                let p = crate::theme::pal_ui(ui);
                egui::Frame::new()
                    .fill(p.toolbar)
                    .stroke(Stroke::new(1.0, p.separator))
                    .corner_radius(7.0)
                    .inner_margin(egui::Margin::symmetric(
                        crate::theme::space::S as i8,
                        crate::theme::space::XS as i8,
                    ))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = crate::theme::space::XS;
                            if ui
                                .add(egui::Button::new(tr("Exit Group")).small())
                                .on_hover_text(tr("Leave this group (Esc)"))
                                .clicked()
                            {
                                go_to = Some(self.layout.isolated.len() - 1);
                            }
                            ui.add_space(crate::theme::space::XS);
                            let n = self.layout.isolated.len();
                            let crumbs: Vec<String> = std::iter::once(tr("Document").to_string())
                                .chain(self.layout.isolated.iter().map(|g| self.group_label(g)))
                                .collect();
                            for (k, name) in crumbs.iter().enumerate() {
                                if k > 0 {
                                    let (r, _) =
                                        ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                                    crate::icons::paint(
                                        ui.painter(),
                                        r,
                                        crate::icons::Icon::ChevronRight,
                                        p.tertiary,
                                    );
                                }
                                let last = k == n;
                                let text = egui::RichText::new(name).size(12.0).color(if last {
                                    p.text
                                } else {
                                    p.secondary
                                });
                                if last {
                                    ui.label(text.strong());
                                } else if ui.add(egui::Button::new(text).frame(false)).clicked() {
                                    go_to = Some(k);
                                }
                            }
                        });
                    });
            });
        if let Some(k) = go_to {
            while self.layout.isolated.len() > k {
                self.exit_group();
            }
        }
    }

    /// Put the floating Agent panel away (its menu's Auto-Hide):
    /// when the canvas is clicked or another tool picked.
    pub(crate) fn auto_hide_agent(&mut self) {
        use crate::dock::{PanelId, Place};
        let p = PanelId::Agent;
        if self.dock.agent_auto_hide
            && self.dock.place_of(p) == Place::Float
            && self.dock.visible(p)
        {
            self.dock.toggle(p);
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let (mut resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        // (Two fingers on a touch screen move the view, and the tools see
        // none of it.)
        self.touch_navigate(ui.ctx(), &mut resp);
        let rect = resp.rect;
        // Working on the canvas puts a floating Agent panel away, if that's
        // asked for (not while pinning notes for it).
        if !self.review.annotating && (resp.clicked() || resp.drag_started()) {
            self.auto_hide_agent();
        }
        // Pinning notes: clicks and drags are for that, not the tools
        // (this sits over the canvas, so the tools' response sees none).
        let notes = self.review.annotating.then(|| {
            ui.interact(
                rect,
                ui.make_persistent_id("pin-notes"),
                Sense::click_and_drag(),
            )
        });
        let pointer = resp
            .hover_pos()
            .or_else(|| notes.as_ref().and_then(|n| n.hover_pos()));
        // (The panels beside the canvas find their widths over the first
        // frame or two: a fit made before then is made again.)
        let settled = self.canvas_rect == rect;
        self.canvas_rect = rect;
        let ctx = ui.ctx().clone();
        let pal = crate::theme::pal(&ctx);
        painter.rect_filled(rect, 0.0, pal.desk);

        let (hw, hh) = self.hoop_dims();
        if self.fit_pending && rect.width() > 10.0 {
            let mut b = self.design_bounds();
            // (Not planned yet, its first plan still with the worker: fitted
            // to the artwork, which is where its stitches will be.)
            if b.is_empty() && !self.doc.shapes.is_empty() {
                let all: Vec<usize> = (0..self.doc.shapes.len()).collect();
                b = self.art_bounds(&all);
            }
            if b.is_empty() {
                self.view.fit(rect, P::default(), hw, hh);
            } else {
                self.view.fit(
                    rect,
                    b.center(),
                    (b.width() / 10.0).max(20.0),
                    (b.height() / 10.0).max(20.0),
                );
            }
            // (Closer in, for a script's screenshots: ZIGZAG_CAPTURE_ZOOM.)
            if self.capture.is_some()
                && let Some(z) = std::env::var("ZIGZAG_CAPTURE_ZOOM")
                    .ok()
                    .and_then(|v| v.parse::<f32>().ok())
            {
                self.view.scale *= z;
            }
            self.fit_pending = !settled;
            if !settled {
                ctx.request_repaint();
            }
        }

        // Zoom: a mouse's wheel, a pinch, or ⌘ and a scroll. Pan: a
        // trackpad's two-finger scroll (as in Illustrator), the Hand tool,
        // Space and a drag, or a middle or right drag. (Dragging the
        // Selection tool over empty canvas is its selection box.)
        if let Some(hover) = pointer {
            let (scroll, zoom) = ctx.input(|i| {
                for e in &i.events {
                    if let egui::Event::MouseWheel { unit, .. } = e {
                        self.wheel = !matches!(unit, egui::MouseWheelUnit::Point);
                    }
                }
                (i.smooth_scroll_delta, i.zoom_delta())
            });
            let factor = if self.wheel {
                zoom * (scroll.y * 0.0015).exp()
            } else {
                zoom
            };
            if (factor - 1.0).abs() > 1e-4 {
                self.view.zoom_at(rect, hover, factor);
            }
            if !self.wheel && scroll != Vec2::ZERO {
                self.view.center = self.view.center
                    - P::new(scroll.x as f64, scroll.y as f64) * (10.0 / self.view.scale as f64);
            }
        }
        let tol = 6.0 * 10.0 / self.view.scale as f64;
        self.hovered = resp.hover_pos().and_then(|h| {
            let p = self.view.to_design(rect, h);
            self.pick(p, tol).or_else(|| {
                // Selecting: text is picked anywhere in its box, gaps
                // between the letters included.
                (self.tool == Tool::Select)
                    .then(|| self.text_at(p, tol))
                    .flatten()
            })
        });
        crate::profile::mark("c:pick");
        let (shift, alt) = ctx.input(|i| (i.modifiers.shift, i.modifiers.alt));

        // Space: hold and drag to pan (any tool); tap to play the stitch-out.
        // (Nor while text is being typed on the canvas: there Space is a
        // space, and it neither pans nor plays.)
        let typing = ctx.egui_wants_keyboard_input() || self.lettering.typing.is_some();
        let space_down = !typing && ctx.input(|i| i.key_down(Key::Space));
        // (Not while the pen is placing a point: there Space moves the point.)
        if space_down
            && self.space_pan.is_none()
            && self.drag.is_none()
            && self.path_edit.drag.is_none()
            && self.view_tools.pen_press.is_none()
        {
            self.space_pan = Some(false);
        }
        if !space_down {
            if !typing
                && self.space_pan == Some(false)
                && self.action_enabled(crate::commands::Action::PlayPause)
            {
                self.toggle_play();
            }
            self.space_pan = None;
        }
        let space = self.space_pan.is_some();
        if space {
            ctx.set_cursor_icon(if resp.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
            if resp.dragged_by(egui::PointerButton::Primary) {
                self.space_pan = Some(true);
            }
        }

        // Text on a path's brackets take the pointer before anything else.
        let bracket_busy = !space && self.path_text_canvas(&ctx, &resp, rect);
        if self.tool == Tool::Direct && !space && !bracket_busy {
            let mods = crate::layout::DragMods {
                shift,
                alt,
                snap: self.prefs.smart_guides,
                tol,
            };
            self.direct_canvas(&ctx, &resp, rect, tol, mods);
        }
        if self.tool == Tool::Anchor && !space {
            let mods = crate::layout::DragMods {
                shift,
                alt,
                snap: self.prefs.smart_guides,
                tol,
            };
            self.anchor_canvas(&ctx, &resp, rect, tol, mods);
        }
        if matches!(self.tool, Tool::AddAnchor | Tool::DeleteAnchor) && !space {
            self.point_tool_canvas(&ctx, &resp, rect, tol, alt);
        }
        let marker_busy =
            bracket_busy || (!space && self.markers_canvas(&ctx, &resp, rect));
        if self.tool == Tool::Rotate && !space && !marker_busy {
            let mods = crate::layout::DragMods {
                shift,
                alt,
                snap: false,
                tol,
            };
            self.rotate_canvas(&ctx, &resp, rect, mods);
        }
        // A corner's widget takes the pointer before the selection box's
        // handles and the shape under it.
        let corner_busy = !space && !marker_busy && {
            let mods = crate::layout::DragMods {
                shift,
                alt,
                snap: false,
                tol,
            };
            self.corners_canvas(&ctx, &resp, rect, mods)
        };
        if self.tool == Tool::Select && !space && !marker_busy && !corner_busy {
            if self.drag.is_none()
                && let Some(hp) = resp.hover_pos()
                && let Some(h) = self.handle_at(rect, hp)
            {
                match h {
                    // A curved arrow facing out from the corner.
                    crate::layout::Handle::Rotate => {
                        let c = self.view.to_screen(rect, self.selection_bounds().center());
                        let d = hp - c;
                        self.want_cursor(crate::cursors::Glyph::Rotate(d.y.atan2(d.x)));
                    }
                    _ => ctx.set_cursor_icon(Self::handle_cursor(h)),
                }
            }
            if let Some(d) = &self.drag
                && let crate::layout::DragMode::Rotate { center } = d.mode
                && let Some(hp) = resp.interact_pointer_pos()
            {
                let v = hp - self.view.to_screen(rect, center);
                self.want_cursor(crate::cursors::Glyph::Rotate(v.y.atan2(v.x)));
            }
            // Option over something that can be dragged: a drag from here
            // takes a copy of it (Illustrator's doubled arrow says so).
            if alt
                && self.drag.is_none()
                && self.marquee.is_none()
                && self.hovered.is_some()
                && resp
                    .hover_pos()
                    .is_some_and(|hp| self.handle_at(rect, hp).is_none())
            {
                self.want_cursor(crate::cursors::Glyph::Copy);
            }
            if resp.drag_started_by(egui::PointerButton::Primary) {
                let start = ctx
                    .input(|i| i.pointer.press_origin())
                    .or(resp.interact_pointer_pos())
                    .unwrap_or(rect.center());
                let p = self.view.to_design(rect, start);
                let handle = self.handle_at(rect, start);
                if handle.is_some() {
                    self.begin_drag(handle, p);
                } else if let Some(i) = self.pick(p, tol).or_else(|| self.text_at(p, tol)) {
                    if !self.sel_indices().contains(&i) {
                        let direct = ctx.input(|inp| inp.modifiers.command);
                        self.click_select(i, shift, direct);
                    }
                    self.begin_drag(None, p);
                } else if let Some(id) = self.pick_image(p) {
                    if !self.layout.images.contains(&id) {
                        self.select_image(id, shift);
                    }
                    self.begin_drag(None, p);
                } else {
                    // Over nothing: a box to select with.
                    self.marquee = Some((p, p));
                }
            }
            if let Some((_, to)) = &mut self.marquee
                && resp.dragged_by(egui::PointerButton::Primary)
                && let Some(pos) = resp.interact_pointer_pos()
            {
                *to = self.view.to_design(rect, pos);
                ctx.request_repaint();
            }
            if self.drag.is_some()
                && resp.dragged_by(egui::PointerButton::Primary)
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let mods = crate::layout::DragMods {
                    shift,
                    alt,
                    snap: self.prefs.smart_guides,
                    tol,
                };
                self.update_drag(self.view.to_design(rect, pos), mods);
                if self.drag.as_ref().is_some_and(|d| d.copy) {
                    self.want_cursor(crate::cursors::Glyph::Copy);
                }
                ctx.request_repaint();
            }
            if resp.drag_stopped() {
                self.end_drag();
                self.panning = false;
                if let Some((a, b)) = self.marquee.take() {
                    // Everything the box touches that can be selected;
                    // with Shift, as well as what already is.
                    let mut hit: Vec<usize> = if shift {
                        self.sel_indices()
                    } else {
                        Vec::new()
                    };
                    for i in self.in_box(a, b) {
                        if !hit.contains(&i) {
                            hit.push(i);
                        }
                    }
                    use crate::layout::SelectionId;
                    let mut ids: Vec<_> = hit
                        .into_iter()
                        .map(|i| SelectionId::Shape(self.doc.shapes[i].uid))
                        .collect();
                    let (lo, hi) = (
                        P::new(a.x.min(b.x), a.y.min(b.y)),
                        P::new(a.x.max(b.x), a.y.max(b.y)),
                    );
                    ids.extend(
                        self.image_placements()
                            .into_iter()
                            .filter(|i| {
                                let bounds = i.bounds();
                                self.image_selectable_on_canvas(i)
                                    && bounds.min.x <= hi.x
                                    && bounds.max.x >= lo.x
                                    && bounds.min.y <= hi.y
                                    && bounds.max.y >= lo.y
                            })
                            .map(|i| SelectionId::Image(i.id)),
                    );
                    if shift {
                        for id in self.selection_ids() {
                            if !ids.contains(&id) {
                                ids.push(id);
                            }
                        }
                    }
                    self.set_selection_ids(&ids);
                }
            }
            let text_under = self.hovered.filter(|&i| self.doc.lettering(i).is_some());
            if let Some(i) = text_under
                && (resp.double_clicked() || resp.triple_clicked())
            {
                // Double-click on text edits the text (the Type tool, caret
                // at the click), as in Illustrator.
                let p = resp
                    .interact_pointer_pos()
                    .map(|hp| self.view.to_design(rect, hp))
                    .unwrap_or_default();
                self.edit_text_at(i, p);
            } else if resp.double_clicked() {
                // Double-click goes into the group (Illustrator's isolation
                // mode); on empty canvas it comes back out.
                match self.hovered {
                    Some(i) => self.enter_group(i),
                    None => self.exit_isolation(),
                }
            } else if resp.clicked() {
                let direct = ctx.input(|inp| inp.modifiers.command);
                match self.hovered {
                    Some(i) => self.click_select(i, shift, direct),
                    None => {
                        let image = resp
                            .interact_pointer_pos()
                            .and_then(|p| self.pick_image(self.view.to_design(rect, p)));
                        if let Some(id) = image {
                            self.select_image(id, shift);
                        } else {
                            self.set_selection(&[]);
                        }
                    }
                }
            }
        }
        if resp.secondary_clicked()
            && let Some(i) = self.hovered
            && !self.sel_indices().contains(&i)
        {
            self.click_select(i, false, false);
        }
        let pan = resp.dragged_by(egui::PointerButton::Middle)
            || resp.dragged_by(egui::PointerButton::Secondary)
            || (resp.dragged_by(egui::PointerButton::Primary)
                && (self.panning || self.tool == Tool::Hand || space));
        if self.tool == Tool::Hand {
            ctx.set_cursor_icon(if resp.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
        }
        if pan {
            let d = resp.drag_delta();
            self.view.center =
                self.view.center - P::new(d.x as f64, d.y as f64) * (10.0 / self.view.scale as f64);
        }

        if self.tool == Tool::Angle {
            self.want_cursor(crate::cursors::Glyph::Cross(Some(
                crate::icons::Icon::Angle,
            )));
            if resp.drag_started_by(egui::PointerButton::Primary) {
                if self.selected_fill().is_none() {
                    // (One of the selection comes first in it; any other is
                    // selected alone, so the drag turns nothing else.)
                    let mut sel = self.sel_indices();
                    match self.hovered {
                        Some(h) if sel.contains(&h) => {
                            sel.retain(|&j| j != h);
                            sel.insert(0, h);
                        }
                        h => sel = h.into_iter().collect(),
                    }
                    self.set_selection(&sel);
                }
                self.angle_drag = resp.interact_pointer_pos();
            }
            if let (Some(a), Some(b), Some(i)) = (
                self.angle_drag,
                resp.interact_pointer_pos(),
                self.selected_fill(),
            ) {
                let d = b - a;
                if d.length() > 8.0 {
                    let deg = normalize_angle(d.y.atan2(d.x).to_degrees() as f64);
                    let snap = ctx.input(|i| i.modifiers.shift);
                    let deg = if snap {
                        (deg / 15.0).round() * 15.0
                    } else {
                        deg.round()
                    };
                    self.doc.shapes[i].params.angle = Some(deg);
                    for j in self.sewn_alike(i) {
                        self.doc.shapes[j].params.angle = Some(deg);
                    }
                    let accent = Color32::from_rgb(255, 200, 60);
                    painter.arrow(a, d, Stroke::new(2.0, accent));
                    painter.text(
                        b + Vec2::new(10.0, -10.0),
                        egui::Align2::LEFT_BOTTOM,
                        format!("{deg:.0}°"),
                        egui::FontId::proportional(14.0),
                        accent,
                    );
                }
            }
            if resp.drag_stopped() {
                self.angle_drag = None;
            }
        }

        resp.context_menu(|ui| {
            ui.set_min_width(240.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            if self.has_selection() {
                self.object_menu_items(ui);
            } else {
                use crate::commands::Action as A;
                use crate::flyout::RowIcon;
                use crate::icons::Icon;
                for (a, label, icon) in [
                    (A::Paste, tr("Paste"), RowIcon::None),
                    (A::SelectAll, tr("Select All"), RowIcon::Icon(Icon::Select)),
                    (A::AddText, tr("Add Text…"), RowIcon::Icon(Icon::Text)),
                    (A::Place, tr("Place…"), RowIcon::Icon(Icon::Plus)),
                    (A::ZoomFit, tr("Zoom to Fit"), RowIcon::Icon(Icon::ZoomFit)),
                ] {
                    self.action_row(ui, a, label, icon);
                }
            }
        });

        crate::profile::mark("c:tools");
        // Draw.
        let over = self.design_over_hoop();
        canvas::draw_hoop(
            &painter,
            rect,
            &self.view,
            hw,
            hh,
            &self.hoop_label_shown(),
            over,
            crate::cloth_view::Ground::of(&self.doc.settings),
        );
        if self.view_tools.grid {
            crate::view_tools::draw_grid(&painter, rect, &self.view);
        }
        self.paint_images(&painter, rect);
        let opts = DrawOptions {
            show_jumps: self.prefs.show_jumps && self.drag.is_none() && !self.plan_cut,
            limit: self.player.unwrap_or(usize::MAX),
            thread_mm: 0.4,
            view: self.view_tools.stitch_view.of_stitches(),
            background: self.doc.settings.cloth,
            hidden: self.hidden_text(),
            // (Text being typed needs nothing special: its block's mesh is
            // keyed by its stitches, so a keystroke re-tessellates just
            // that block, once, and the frames between keystrokes reuse it.)
            moving: self.moving_blocks(),
            copy: self.drag.as_ref().is_some_and(|d| d.copy),
        };
        // While the Skitch sews: the design as sent, faded, and what's
        // sewn so far over it.
        let sewing = self.sewing_view();
        let needle = if let Some((sent, sewn)) = &sewing {
            let d = &sent.design;
            let generation = self
                .machine
                .sent
                .as_ref()
                .map(|s| u64::from_le_bytes(s.uuid[..8].try_into().unwrap_or([0; 8])))
                .unwrap_or(0);
            let full = DrawOptions {
                limit: usize::MAX,
                moving: None,
                hidden: None,
                ..opts.clone()
            };
            self.paint_stitches(&painter, rect, d, &full, 1, generation);
            let b = sent.bounds;
            let r = Rect::from_two_pos(
                self.view.to_screen(rect, b.min),
                self.view.to_screen(rect, b.max),
            )
            .expand(6.0);
            crate::sew::fade_rect(&painter, r, self.doc.settings.cloth);
            let sewn_opts = DrawOptions {
                limit: (*sewn).max(1),
                moving: None,
                hidden: None,
                ..opts.clone()
            };
            self.paint_stitches(&painter, rect, d, &sewn_opts, 1, generation)
        } else if self.shows_shapes() {
            self.backing = None;
            self.draw_shapes(&painter, rect);
            None
        } else {
            // (Under the stitches: the color of what a moved object was over.)
            self.draw_backing(&painter, rect);
            self.paint_stitches(&painter, rect, &self.design, &opts, 0, self.replans)
        };
        crate::profile::mark("c:stitches");
        // What a Sequence row's command place is about, while it's
        // pointed at: the way the thread goes on (yellow), or where it's
        // cut (a red point).
        if let Some(link) = self.dock_ui.link_shown.take()
            && self.plan_is_current()
        {
            let p = crate::theme::pal(painter.ctx());
            let edge = Color32::from_rgba_unmultiplied(0, 0, 0, 170);
            match link {
                crate::dock::Link::Cut(at) => {
                    let q = self.view.to_screen(rect, at);
                    painter.circle_filled(q, 7.0, edge);
                    painter.circle_filled(q, 5.0, p.error);
                }
                crate::dock::Link::Way(way) => {
                    let pts: Vec<Pos2> = way.iter().map(|&q| self.view.to_screen(rect, q)).collect();
                    if let Some((&a, &b)) = pts.first().zip(pts.last()) {
                        painter.add(egui::Shape::line(pts.clone(), egui::Stroke::new(5.0, edge)));
                        painter.add(egui::Shape::line(pts, egui::Stroke::new(2.5, p.warning)));
                        for q in [a, b] {
                            painter.circle_filled(q, 4.5, edge);
                            painter.circle_filled(q, 3.0, p.warning);
                        }
                    }
                }
            }
        }
        if sewing.is_none() && self.plan_is_current() && self.drag.is_none() {
            self.draw_bridges(&painter, rect);
            self.route_handles(ui, &painter, rect);
        } else {
            self.route_hover = None;
        }
        self.light_route_ends();
        self.draw_isolation(&painter, rect);
        if self.view_tools.density {
            self.density_map().draw(&painter, rect, &self.view);
        }
        if self.view_tools.order_labels {
            self.draw_order_labels(&painter, rect);
        }
        if self.view_tools.points {
            crate::view_tools::draw_points(&painter, rect, &self.view, &self.design, opts.limit);
        }
        // (One that's still there: an edit can take the hovered object
        // away before the pointer next moves.)
        if let Some(shape) = self
            .hovered
            .filter(|&h| Some(h) != self.sel_index())
            .and_then(|i| self.doc.shapes.get(i))
        {
            canvas::draw_outline(
                &painter,
                rect,
                &self.view,
                shape,
                Stroke::new(1.0, Color32::from_gray(60)),
            );
        }
        for j in self.sel_indices().into_iter().skip(1) {
            canvas::draw_outline(
                &painter,
                rect,
                &self.view,
                &self.doc.shapes[j],
                Stroke::new(1.2, pal.accent),
            );
        }
        if self.tool == Tool::Select && !self.playing {
            self.draw_selection_box(&painter, rect);
            self.draw_guides(&painter, rect);
        }
        // The selection box being dragged out, and what it would select.
        if let Some((a, b)) = self.marquee {
            for i in self.in_box(a, b) {
                canvas::draw_outline(
                    &painter,
                    rect,
                    &self.view,
                    &self.doc.shapes[i],
                    Stroke::new(1.2, pal.accent),
                );
            }
            let r = Rect::from_two_pos(self.view.to_screen(rect, a), self.view.to_screen(rect, b));
            painter.rect_filled(r, 0.0, pal.accent.gamma_multiply(0.12));
            painter.rect_stroke(
                r,
                0.0,
                Stroke::new(1.0, pal.accent),
                egui::StrokeKind::Inside,
            );
        }
        if let (Some(label), Some(pos)) = (self.drag_label(), resp.interact_pointer_pos()) {
            let galley =
                painter.layout_no_wrap(label, egui::FontId::proportional(12.0), Color32::WHITE);
            let bg = Rect::from_min_size(
                pos + Vec2::new(14.0, 14.0),
                galley.size() + Vec2::new(10.0, 6.0),
            );
            painter.rect_filled(bg, 4.0, Color32::from_black_alpha(190));
            painter.galley(bg.min + Vec2::new(5.0, 3.0), galley, Color32::WHITE);
        }
        // The Selection tool shows the selected paths' points too (filled,
        // like Illustrator's and VectorCraft's), not while they're moving.
        crate::profile::mark("c:overlays");
        if self.tool == Tool::Select && self.drag.is_none() && self.path_edit.drag.is_none() {
            self.draw_selected_points(&painter, rect, pal.accent);
        }
        crate::profile::mark("c:sel_points");
        if let Some(i) = self.sel_index()
            && self.hidden_text() != Some(i)
        {
            let s = &self.doc.shapes[i];
            canvas::draw_outline(&painter, rect, &self.view, s, Stroke::new(1.5, pal.accent));
            match s.params.kind.unwrap_or(Kind::Fill) {
                Kind::Fill if matches!(s.geometry, Geometry::Fill { .. }) => {
                    self.draw_angle_indicator(&painter, rect, i)
                }
                // (Not while typing into it: the rails of every letter
                // would be found again at each keystroke.)
                Kind::Satin if !self.typing_into(i) => {
                    if let Some(info) = self.satin_info_shown(i) {
                        canvas::draw_rails(&painter, rect, &self.view, &info);
                    }
                }
                _ => {}
            }
        }
        crate::profile::mark("c:selected");
        if self.ai() {
            self.draw_agent_work(&painter, rect);
            if let Some(n) = &notes {
                self.annotate_canvas(&ctx, n, &painter, rect);
            }
            self.draw_notes(&painter, rect, pointer);
        }
        if matches!(
            self.tool,
            Tool::Direct | Tool::Lasso | Tool::Anchor | Tool::AddAnchor | Tool::DeleteAnchor
        ) || (self.tool == Tool::Pen && self.view_tools.pen.is_empty())
        {
            self.draw_path_edit(&painter, rect);
        } else if self.tool == Tool::Select {
            self.draw_select_corners(&painter, rect);
        }
        if matches!(self.tool, Tool::AddAnchor | Tool::DeleteAnchor) {
            let add = (self.tool == Tool::AddAnchor) != ctx.input(|i| i.modifiers.alt);
            self.hud(
                &painter,
                rect,
                match (self.sel_index().is_some(), add) {
                    (_, true) => {
                        tr("Click a path's outline to add a point · Option deletes points instead")
                    }
                    (_, false) => tr("Click a point to delete it · Option adds points instead"),
                },
            );
        }
        if self.tool == Tool::Anchor {
            self.hud(
                &painter,
                rect,
                if self.sel_index().is_none() {
                    tr("Click a shape to edit its points")
                } else {
                    tr("Click a smooth point for a corner · drag from a point for smooth handles · drag a handle to move it alone, click its end to take it in · drag a curve to bend it")
                },
            );
        }
        if self.tool == Tool::Direct {
            self.draw_guides(&painter, rect);
            // Lettering can't be edited point by point: say so (no hint otherwise).
            if self.sel_index().is_some() && !self.has_editable_path() {
                self.hud(
                    &painter,
                    rect,
                    tr("Lettering is edited with its text settings, not point by point."),
                );
            }
        }
        if self.view_tools.grid {
            crate::view_tools::draw_grid_labels(&painter, rect, &self.view);
        }
        self.view_tools_canvas(ui, &resp, &painter, rect);
        self.draw_path_brackets(&painter, rect);
        self.draw_markers(&painter, rect);
        self.draw_snap(&painter, rect);
        self.isolation_bar(&ctx, ui.make_persistent_id("isolation-bar"), rect);
        self.task_bar(&ctx, ui.make_persistent_id("task-bar"), rect);
        if !space {
            self.paint_cursor(&ctx, &resp);
        }
        if (self.player.is_some() || sewing.is_some())
            && let Some(n) = needle
        {
            painter.circle_stroke(n, 6.0, Stroke::new(2.0, Color32::from_rgb(255, 60, 60)));
            painter.circle_filled(n, 2.0, Color32::from_rgb(255, 60, 60));
        }
        if self.tool == Tool::Angle {
            let msg = if self.selected_fill().is_some() {
                tr("Drag across the fill to set the stitch direction · Shift snaps to 15° · Esc to finish")
            } else {
                tr("Select a Fill object, then drag to set its stitch direction")
            };
            self.hud(&painter, rect, msg);
        }
        // (What was under the pointer when the frame began may be gone by
        // now: a tool has cut it up, or joined it to another.)
        if let Some(i) = self.hovered
            && let Some(shape) = self.doc.shapes.get(i)
            && self.angle_drag.is_none()
            && self.drag.is_none()
        {
            resp.on_hover_text_at_pointer(format!(
                "{} · {}",
                self.names.get(i).cloned().unwrap_or_default(),
                kind_name(shape.params.kind.unwrap_or(Kind::Fill))
            ));
        }
    }

    fn selected_fill(&self) -> Option<usize> {
        self.sel_index().filter(|&i| {
            self.doc.shapes[i].params.kind.unwrap_or(Kind::Fill) == Kind::Fill
                && matches!(self.doc.shapes[i].geometry, Geometry::Fill { .. })
        })
    }

    /// Double-headed line through the shape showing its fill direction.
    fn draw_angle_indicator(&self, painter: &egui::Painter, rect: Rect, i: usize) {
        let b = shape_bounds(&self.doc.shapes[i]);
        let c = self.view.to_screen(rect, b.center());
        let len = ((b.width().hypot(b.height()) / 10.0) as f32 * self.view.scale * 0.3)
            .clamp(24.0, 160.0);
        let a = self.doc.shapes[i].params.fill_angle().to_radians() as f32;
        let d = Vec2::new(a.cos(), a.sin()) * len;
        let col = Color32::from_rgb(255, 200, 60);
        let s = Stroke::new(2.0, col);
        painter.line_segment([c - d, c + d], s);
        painter.arrow(c, d, s);
        painter.arrow(c, -d, s);
        painter.circle_filled(c, 3.0, col);
    }
}

/// Native image edits change the SVG revision, but leave the stitch inputs alone.
pub(crate) fn plan_changed(a: &Document, b: &Document) -> bool {
    a.plan_rev() != b.plan_rev()
        || a.offset != b.offset
        || a.name != b.name
        || !docs_snap_eq(a, b)
        || (a.shapes.iter().zip(&b.shapes).any(|(x, y)| x.label != y.label)
            && a.object_names() != b.object_names())
}

pub(crate) fn snapshot_of(d: &Document) -> Snap {
    (
        d.shapes
            .iter()
            .map(|s| (s.uid, s.params.clone(), s.color))
            .collect(),
        d.settings.clone(),
    )
}

/// Zero-allocation comparison between a live `Document` and a previously captured `Snap`.
pub(crate) fn snap_matches(d: &Document, snap: &Snap) -> bool {
    d.settings == snap.1
        && d.shapes.len() == snap.0.len()
        && d.shapes
            .iter()
            .zip(&snap.0)
            .all(|(s, (uid, params, color))| {
                s.uid == *uid && s.color == *color && s.params == *params
            })
}

/// Zero-allocation snapshot-level equality between two `Document`s.
pub(crate) fn docs_snap_eq(a: &Document, b: &Document) -> bool {
    a.settings == b.settings
        && a.shapes.len() == b.shapes.len()
        && a.shapes
            .iter()
            .zip(&b.shapes)
            .all(|(x, y)| x.uid == y.uid && x.color == y.color && x.params == y.params)
}

/// `src`'s stitch type and settings onto `shape` (the type only if a shape
/// like it can be sewn that way). It keeps its own thread, its place in
/// the sewing order, where it starts and ends, its trim and stop, and
/// whether it's locked or hidden (which say nothing of how it's sewn).
pub(crate) fn give_settings(shape: &mut Shape, src: &Params) {
    let own = shape.params.clone();
    let kind = src
        .kind
        .filter(|k| allowed_kinds(shape).contains(k))
        .or(own.kind);
    shape.params = Params {
        kind,
        thread: own.thread,
        order: own.order,
        start: own.start,
        end: own.end,
        trim: own.trim,
        trim_before: own.trim_before,
        stop: own.stop,
        keep: own.keep,
        lock: own.lock,
        hide: own.hide,
        ..src.clone()
    };
}

/// A setting of how an object is stitched, as the Stitch panel has it:
/// what's one there can be kept in more than one field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Setting {
    Angle,
    Spacing,
    Len,
    Pull,
    Repeats,
    ShortStitches,
    Split,
    Lean,
    Even,
    Spiral,
    Style,
    Colors,
    Sett,
    Cell,
    Fade,
    Underlay,
    Border,
    Overlap,
    Corners,
    Width,
    Motif,
    Tile,
    Layout,
}

impl Setting {
    pub(crate) const ALL: [Setting; 23] = [
        Setting::Angle,
        Setting::Spacing,
        Setting::Len,
        Setting::Pull,
        Setting::Repeats,
        Setting::ShortStitches,
        Setting::Split,
        Setting::Lean,
        Setting::Even,
        Setting::Spiral,
        Setting::Style,
        Setting::Colors,
        Setting::Sett,
        Setting::Cell,
        Setting::Fade,
        Setting::Underlay,
        Setting::Border,
        Setting::Overlap,
        Setting::Corners,
        Setting::Width,
        Setting::Motif,
        Setting::Tile,
        Setting::Layout,
    ];

    /// Whether `a` and `b`, of one stitch type, are sewn with different
    /// values of it: one that's said and the same one by default aren't,
    /// nor is one that either hasn't got.
    pub(crate) fn differs(self, a: &Shape, b: &Shape, f: &zigzag::params::Fabric) -> bool {
        use zigzag::params::defaults;
        let (p, q) = (&a.params, &b.params);
        let kind = p.kind.unwrap_or(Kind::Fill);
        let filled = |s: &Shape| matches!(s.geometry, Geometry::Fill { .. });
        let both = |has: &dyn Fn(&Shape) -> bool| has(a) && has(b);
        // (A satin's spacing unless it's said goes by how wide it is.)
        let spacing = match kind {
            Kind::Fill | Kind::Tartan => Some(f.fill_spacing),
            Kind::Contour => Some(defaults::CONTOUR_SPACING),
            Kind::Blanket => Some(defaults::BLANKET_SPACING),
            Kind::Meander => Some(defaults::MEANDER_SPACING),
            Kind::Ripple => Some(defaults::RIPPLE_SPACING),
            _ => None,
        };
        let width = |s: &Shape| {
            s.params.width.unwrap_or(match kind {
                Kind::Blanket => defaults::BLANKET_WIDTH,
                Kind::Applique => defaults::APPLIQUE_WIDTH,
                _ => design::default_satin_width(s),
            })
        };
        let (len, pull) = match kind {
            Kind::Fill => (f.fill_len, f.fill_pull),
            _ => (f.run_len, f.satin_pull),
        };
        // (As it's set: the fabric's and the same passes picked are two
        // settings, but off is off, however it's said.)
        let underlay = |p: &Params| match kind {
            _ if !p.underlay_on() => Some(0),
            Kind::Satin => p.satin_underlay,
            Kind::Fill => p.fill_underlay,
            _ => None,
        };
        match self {
            Setting::Angle => p.fill_angle() != q.fill_angle(),
            Setting::Spacing => p.spacing.or(spacing) != q.spacing.or(spacing),
            Setting::Len => p.len.unwrap_or(len) != q.len.unwrap_or(len),
            Setting::Pull => p.pull.unwrap_or(pull) != q.pull.unwrap_or(pull),
            Setting::Repeats => p.run_repeats() != q.run_repeats(),
            Setting::ShortStitches => p.short_stitches_on() != q.short_stitches_on(),
            Setting::Split => p.satin_split() != q.satin_split(),
            Setting::Lean => p.satin_lean() != q.satin_lean(),
            Setting::Even => p.satin_even() != q.satin_even(),
            Setting::Spiral => (p.spiral == Some(true)) != (q.spiral == Some(true)),
            Setting::Style => p.satin_style() != q.satin_style(),
            Setting::Colors => p.colors != q.colors,
            Setting::Sett => {
                kind == Kind::Tartan && p.tartan_sett(a.color) != q.tartan_sett(b.color)
            }
            Setting::Cell => {
                let cell = defaults::CROSS_CELL;
                p.cell.unwrap_or(cell) != q.cell.unwrap_or(cell)
            }
            Setting::Fade => p.fill_fade() != q.fill_fade(),
            Setting::Underlay => underlay(p) != underlay(q),
            Setting::Border => both(&filled) && p.is_border() != q.is_border(),
            Setting::Overlap => both(&filled) && p.satin_overlap() != q.satin_overlap(),
            Setting::Corners => {
                let cut = |p: &Params| (p.satin_cut(), p.satin_mitred());
                both(&|s| filled(s) && !s.params.is_border() && !s.params.satin_overlap())
                    && cut(p) != cut(q)
            }
            // (A filled satin's columns are as wide as the shape.)
            Setting::Width => {
                both(&|s| kind != Kind::Satin || !filled(s) || s.params.is_border())
                    && width(a) != width(b)
            }
            Setting::Motif => p.motif != q.motif,
            Setting::Tile => both(&|s| s.params.motif.is_some()) && p.tile != q.tile,
            Setting::Layout => {
                both(&|s| s.params.motif.is_some())
                    && p.layout.unwrap_or_default() != q.layout.unwrap_or_default()
            }
        }
    }
}

/// The settings that several objects of one stitch type have different
/// values of, and the one of those that's being set.
#[derive(Default)]
pub(crate) struct Mixed {
    settings: Vec<Setting>,
    set: std::cell::Cell<Option<Setting>>,
    tile_w_mixed: bool,
    tile_h_mixed: bool,
    tile_axis: std::cell::Cell<Option<u8>>,
}

impl Mixed {
    /// Of `first` and `rest`. (Each is settled by the first that differs.)
    pub(crate) fn of(first: &Shape, rest: &[&Shape], f: &zigzag::params::Fabric) -> Mixed {
        let settings = Setting::ALL
            .into_iter()
            .filter(|s| rest.iter().any(|other| s.differs(first, other, f)))
            .collect();
        let has_motif = first.params.motif.is_some();
        let tile_w_mixed = has_motif
            && rest.iter().any(|o| {
                o.params.motif.is_some()
                    && first.params.tile.map(|t| t.0) != o.params.tile.map(|t| t.0)
            });
        let tile_h_mixed = has_motif
            && rest.iter().any(|o| {
                o.params.motif.is_some()
                    && first.params.tile.map(|t| t.1) != o.params.tile.map(|t| t.1)
            });
        Mixed {
            settings,
            set: Default::default(),
            tile_w_mixed,
            tile_h_mixed,
            tile_axis: Default::default(),
        }
    }

    pub(crate) fn has(&self, s: Setting) -> bool {
        self.settings.contains(&s)
    }

    pub(crate) fn tile_w_mixed(&self) -> bool {
        self.tile_w_mixed
    }

    pub(crate) fn tile_h_mixed(&self) -> bool {
        self.tile_h_mixed
    }

    pub(crate) fn set_tile_axis(&self, axis: u8) {
        self.tile_axis.set(Some(axis));
        self.set(Setting::Tile, true);
    }

    pub(crate) fn tile_axis(&self) -> Option<u8> {
        self.tile_axis.get()
    }

    /// It's been set, where `it` says: for all of them, the first too
    /// having had that value or not.
    pub(crate) fn set(&self, s: Setting, it: bool) {
        if it && self.has(s) {
            self.set.set(Some(s));
        }
    }

    pub(crate) fn was_set(&self) -> Option<Setting> {
        self.set.get()
    }
}

/// What changed of how an object is stitched, from `was` to `now`, and
/// what was `set` whether or not it changed, made of `shape` too: an
/// object of the same stitch type, whose other settings stay its own. Only
/// settings it has: see the Stitch panel's rows.
#[cfg(test)]
pub(crate) fn share_changes(
    shape: &mut Shape,
    was: &Params,
    now: &Params,
    set: Option<Setting>,
) {
    share_changes_with(shape, was, now, set, None);
}

/// Like [`share_changes`], optionally limiting a `Tile` edit to a single
/// axis (`Some(0)` = width, `Some(1)` = height) so the other axis on each
/// selected object stays its own.
pub(crate) fn share_changes_with(
    shape: &mut Shape,
    was: &Params,
    now: &Params,
    set: Option<Setting>,
    tile_axis: Option<u8>,
) {
    let filled = matches!(shape.geometry, Geometry::Fill { .. });
    let satin = shape.params.kind == Some(Kind::Satin);
    let p = &mut shape.params;
    macro_rules! share {
        ($($field:ident: $setting:ident),+) => {
            $(if now.$field != was.$field || set == Some(Setting::$setting) {
                p.$field = now.$field.clone();
            })+
        };
    }
    share!(
        angle: Angle, spacing: Spacing, len: Len, pull: Pull, repeats: Repeats,
        short_stitches: ShortStitches, split: Split, lean: Lean, even: Even, spiral: Spiral,
        style: Style, colors: Colors, sett: Sett, cell: Cell, fade: Fade
    );
    // Settings kept in more than one field go together: half of one would
    // say something else beside the other half it has.
    // (And only its own stitch type's: what it has for the others stays.)
    let passes = |p: &Params| (p.underlay, p.satin_underlay, p.fill_underlay);
    if passes(now) != passes(was) || set == Some(Setting::Underlay) {
        p.underlay = now.underlay;
        match p.kind.unwrap_or(Kind::Fill) {
            Kind::Satin => p.satin_underlay = now.satin_underlay,
            Kind::Fill => p.fill_underlay = now.fill_underlay,
            _ => {}
        }
    }
    if filled {
        share!(border: Border, overlap: Overlap);
        if !p.is_border()
            && !p.satin_overlap()
            && ((now.cut, now.mitred) != (was.cut, was.mitred) || set == Some(Setting::Corners))
        {
            p.cut = now.cut;
            p.mitred = now.mitred;
        }
    }
    // (A filled satin's columns are as wide as the shape.)
    if !satin || !filled || p.is_border() {
        share!(width: Width);
    }
    if now.motif.is_none() && (was.motif.is_some() || set == Some(Setting::Motif)) {
        p.motif = None;
        p.tile = None;
        p.layout = None;
    } else if now.motif != was.motif {
        // Sized, its lines and tile with it: the same motif is, and
        // another's own lines are left as they were drawn.
        if p.motif == was.motif {
            share!(motif: Motif, tile: Tile);
        }
    } else if p.motif.is_some() {
        if let (Some(axis), Some((nw, nh))) = (tile_axis, now.tile) {
            let (cw, ch) = p
                .tile
                .or_else(|| design::shape_motif(p).map(|m| (m.w / 10.0, m.h / 10.0)))
                .unwrap_or((nw, nh));
            p.tile = Some(if axis == 0 { (nw, ch) } else { (cw, nh) });
            share!(layout: Layout);
        } else {
            share!(tile: Tile, layout: Layout);
        }
    }
}

/// How `shape` is stitched, back to its stitch type's defaults. What else
/// is kept with that stays: its thread, its place in the order, whether
/// it's locked or hidden, a satin's rails, and what its thread does.
pub(crate) fn reset_settings(shape: &mut Shape) {
    let own = shape.params.clone();
    shape.params = Params {
        kind: own.kind,
        thread: own.thread,
        order: own.order,
        rails: own.rails,
        start: own.start,
        end: own.end,
        via: own.via,
        trim: own.trim,
        join: own.join,
        agent_set: own.agent_set,
        letters: own.letters,
        trim_before: own.trim_before,
        hide: own.hide,
        lock: own.lock,
        stop: own.stop,
        keep: own.keep,
        ..Params::default()
    };
}

/// How wide the right dock starts (until its edge is dragged: then it's as
/// it was left): just wide enough for eight stitch types in the Stitch
/// panel's row and its "…" (nine 30 point buttons 4 apart, within the
/// panel's margins), with no more room after the "…" than before the first.
pub const RIGHT_DOCK_START: f32 = 329.0;

/// The right dock at its narrowest, and where it starts in the Compact
/// layout: its panels fitted to it (see `theme::narrow`).
pub const RIGHT_DOCK_NARROWEST: f32 = 190.0;

/// Whether any of a shape is inside the box from `lo` to `hi`: a stretch of
/// its outline, or (the box being inside a filled shape) its fill.
pub fn touches_box(s: &Shape, lo: P, hi: P) -> bool {
    let b = shape_bounds(s);
    if b.is_empty() || b.max.x < lo.x || b.min.x > hi.x || b.max.y < lo.y || b.min.y > hi.y {
        return false;
    }
    let corners = [lo, P::new(hi.x, lo.y), hi, P::new(lo.x, hi.y)];
    let side = |a: P, b: P, c: P| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let within = |q: P, by: f64| {
        q.x >= lo.x - by && q.x <= hi.x + by && q.y >= lo.y - by && q.y <= hi.y + by
    };
    // (A line as wide as `by` reaches that much further.)
    let crosses = |a: P, b: P, by: f64| {
        within(a, by)
            || within(b, by)
            || (0..4).any(|k| {
                let (c, d) = (corners[k], corners[(k + 1) % 4]);
                side(a, b, c) * side(a, b, d) <= 0.0 && side(c, d, a) * side(c, d, b) <= 0.0
            })
    };
    match &s.geometry {
        Geometry::Fill { rings, rule } => {
            rings
                .iter()
                .any(|r| (0..r.len()).any(|k| crosses(r[k], r[(k + 1) % r.len()], 0.0)))
                || zigzag::geom::point_inside(rings, *rule, lo)
        }
        Geometry::Stroke { lines, width } => lines
            .iter()
            .any(|(l, _)| l.windows(2).any(|w| crosses(w[0], w[1], width / 2.0))),
    }
}

pub fn shape_bounds(s: &Shape) -> Bounds {
    let mut b = Bounds::empty();
    match &s.geometry {
        Geometry::Fill { rings, .. } => rings.iter().flatten().for_each(|&p| b.add(p)),
        Geometry::Stroke { lines, .. } => lines.iter().flat_map(|(l, _)| l).for_each(|&p| b.add(p)),
    }
    b
}

/// A satin's rails (as found for planning), the rungs drawn between them,
/// and its mean column width (mm).
pub struct SatinInfo {
    pub rails: Vec<(Vec<P>, Vec<P>)>,
    pub rungs: Vec<(P, P)>,
    pub mean_width: f64,
}

impl SatinInfo {
    /// The same columns moved, turned or scaled by `m`.
    fn through(&self, m: zigzag::geom::Affine) -> SatinInfo {
        let at = |p: &P| zigzag::geom::affine_apply(m, *p);
        SatinInfo {
            rails: self
                .rails
                .iter()
                .map(|(a, b)| (a.iter().map(at).collect(), b.iter().map(at).collect()))
                .collect(),
            rungs: self.rungs.iter().map(|(a, b)| (at(a), at(b))).collect(),
            mean_width: self.mean_width * (m[0] * m[3] - m[1] * m[2]).abs().sqrt(),
        }
    }
}

impl Studio {
    /// Object `i`'s [`SatinInfo`] for showing (its rails on the canvas,
    /// its width in the Stitch panel), unless the stitches for the
    /// document as it is are still to come. Finding a satin's columns is
    /// most of the work of planning it (seconds, for a line of text in an
    /// ornate font), and the plan finds them too, on the worker when it's
    /// slow, and keeps what it finds where this looks first: so this waits
    /// for the plan, and then costs next to nothing, rather than stop the
    /// window to find them before it.
    pub fn satin_info_shown(&self, i: usize) -> Option<std::rc::Rc<SatinInfo>> {
        (!self.dirty && !self.planner.pending).then(|| self.satin_info(i))
    }

    /// Object `i`'s [`SatinInfo`], from the memo when it hasn't changed.
    ///
    /// An object a gesture is carrying has the columns it had when the
    /// gesture began, gone through the gesture's transform, as its
    /// stitches have (see `Studio::update_drag`): found again for where
    /// the pointer has taken it, a line of text would stop the window at
    /// every frame of the drag. They're found for where it lands when
    /// it's dropped and planned.
    pub fn satin_info(&self, i: usize) -> std::rc::Rc<SatinInfo> {
        let carried = self.drag.as_ref().filter(|d| {
            d.carried.contains(&i)
                && d.base
                    .shapes
                    .get(i)
                    .is_some_and(|b| b.uid == self.doc.shapes[i].uid)
        });
        match carried {
            Some(d) => {
                let was = self.satin_info_of(&d.base.shapes[i], d.base.rev());
                if d.m == zigzag::geom::IDENTITY {
                    was
                } else {
                    std::rc::Rc::new(was.through(d.m))
                }
            }
            None => self.satin_info_of(&self.doc.shapes[i], self.doc.rev()),
        }
    }

    /// [`SatinInfo`] for `s`, an object of the document at revision `rev`.
    fn satin_info_of(&self, s: &Shape, rev: u64) -> std::rc::Rc<SatinInfo> {
        use std::hash::{Hash, Hasher};
        let key = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (s.uid, rev).hash(&mut h);
            format!("{:?}", s.params).hash(&mut h);
            // Moved without the SVG changing (a drag): the first point says so.
            let first = match &s.geometry {
                Geometry::Fill { rings, .. } => rings.first().and_then(|r| r.first()).copied(),
                Geometry::Stroke { lines, .. } => lines.first().and_then(|l| l.0.first()).copied(),
            };
            first.map(|p| (p.x.to_bits(), p.y.to_bits())).hash(&mut h);
            h.finish()
        };
        if let Some((k, v)) = &*self.satin_memo.borrow()
            && *k == key
        {
            return v.clone();
        }
        let mut rails = Vec::new();
        let mut rungs = Vec::new();
        let mut widths = Vec::new();
        for r in design::satin_rails(s)
            .iter()
            .filter_map(|r| r.as_ref().ok())
        {
            rails.push((r.a.clone(), r.b.clone()));
            rungs.extend(zigzag::stitch::satin::pairs(r, 25.0));
            widths.extend(
                zigzag::stitch::satin::pairs(r, 10.0)
                    .into_iter()
                    .map(|(a, b)| a.dist(b)),
            );
        }
        let mean_width = if widths.is_empty() {
            0.0
        } else {
            widths.iter().sum::<f64>() / widths.len() as f64 / 10.0
        };
        let info = std::rc::Rc::new(SatinInfo {
            rails,
            rungs,
            mean_width,
        });
        *self.satin_memo.borrow_mut() = Some((key, info.clone()));
        info
    }
}

/// Average satin column width (mm) for a shape, for the automatic underlay choice.
pub fn mean_satin_width(s: &Shape) -> f64 {
    let ws: Vec<f64> = design::satin_rails(s)
        .iter()
        .filter_map(|r| r.as_ref().ok())
        .flat_map(|r| {
            zigzag::stitch::satin::pairs(r, 10.0)
                .into_iter()
                .map(|(a, b)| a.dist(b))
        })
        .collect();
    if ws.is_empty() {
        0.0
    } else {
        ws.iter().sum::<f64>() / ws.len() as f64 / 10.0
    }
}

/// Precise scrolling (a trackpad, its momentum after the fingers lift, a
/// Magic Mouse) moves the content at once, as the system's own apps do.
/// egui eases a step of 8 points or more in over a tenth of a second,
/// which is right for a wheel's big notches but makes a trackpad's quick
/// flicks and its momentum lag and float: those steps are split into
/// pieces under that, which egui applies in the frame they come in. (A
/// wheel's notches, in lines, keep their easing.)
pub(crate) fn immediate_scrolling(events: &mut Vec<egui::Event>) {
    /// Under egui's threshold for easing (8 points).
    const PIECE: f32 = 7.5;
    if !events.iter().any(|e| {
        matches!(e, egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } if delta.length() >= PIECE)
    }) {
        return;
    }
    let mut out = Vec::with_capacity(events.len() + 8);
    for e in events.drain(..) {
        match e {
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta,
                phase: egui::TouchPhase::Move,
                source,
                modifiers,
            } if delta.length() >= PIECE => {
                let n = (delta.length() / PIECE).ceil();
                for _ in 0..n as usize {
                    out.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: delta / n,
                        phase: egui::TouchPhase::Move,
                        source,
                        modifiers,
                    });
                }
            }
            e => out.push(e),
        }
    }
    *events = out;
}

impl Studio {
    /// Answer one of the panel agent's tool calls (see [`Studio::answer_call`]).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn answer_mcp_call(
        &mut self,
        name: &str,
        args: &serde_json::Value,
    ) -> crate::mcp::ToolResult {
        self.answer_call(name, args, true)
    }

    /// Answer one tool call. The panel's agent's (`panel`) go to the
    /// document it's working on, in front or not: the one its prompt was
    /// sent from, or one it has opened or switched to since. An agent
    /// connected from outside works on the one in front.
    pub(crate) fn answer_call(
        &mut self,
        name: &str,
        args: &serde_json::Value,
        panel: bool,
    ) -> crate::mcp::ToolResult {
        let Some(chat) = self.agent_tab().filter(|_| panel) else {
            return self.run_mcp_call(name, args);
        };
        let (mut result, looked) = self.answer_panel(chat, name, args);
        // (Its chat's tab may have moved along, if it opened another.)
        if let Some(i) = self.agent_tab()
            && let Some(note) = self.turn_note(i, name, args, &result, looked)
        {
            result.content.push(crate::mcp::Content::Text(note));
        }
        result
    }

    /// What there is to tell the panel's agent, whose chat is tab `i`'s,
    /// with the answer to this call: that it can't solve what it's on, or
    /// is taking too long (see `agent_turn`).
    fn turn_note(
        &mut self,
        i: usize,
        name: &str,
        args: &serde_json::Value,
        result: &crate::mcp::ToolResult,
        looked: Option<crate::agent_turn::Checked>,
    ) -> Option<String> {
        let (turn, elapsed) = if i == self.tabs.active {
            let elapsed = self.agent.elapsed();
            (&mut self.agent.turn, elapsed)
        } else {
            self.tabs.list[i].chat.turn()
        };
        // (A batch that failed may have made its first changes, unless
        // it's all or nothing, as it is when it doesn't say.)
        let kept_part = name == "batch" && args["atomic"].as_bool() == Some(false);
        if crate::agent_turn::changes(name, args) && (!result.is_error || kept_part) {
            turn.changed();
        }
        let stuck = looked.and_then(|c| turn.checked(c));
        let notes: Vec<String> = stuck.into_iter().chain(turn.time_note(elapsed)).collect();
        (!notes.is_empty()).then(|| format!("Note from ZigZag: {}", notes.join("\n")))
    }

    /// Run a call of the panel's agent in the document in front, and note
    /// the problems it was told of, if it asked.
    fn run_panel_call(
        &mut self,
        name: &str,
        args: &serde_json::Value,
    ) -> (crate::mcp::ToolResult, Option<crate::agent_turn::Checked>) {
        let result = self.run_mcp_call(name, args);
        let looked = crate::agent_turn::checks(name, args)
            .filter(|_| !result.is_error)
            .map(|review| crate::agent_turn::Checked {
                rec: self.session.rec,
                problems: self.problems(),
                review,
                version: self.review.turns.iter().any(|t| t.collecting && t.tab == self.session.rec),
            });
        (result, looked)
    }

    /// Answer a call of the panel's agent, whose chat is tab `chat`'s.
    fn answer_panel(
        &mut self,
        chat: usize,
        name: &str,
        args: &serde_json::Value,
    ) -> (crate::mcp::ToolResult, Option<crate::agent_turn::Checked>) {
        let target = self
            .agent
            .follow
            .and_then(|rec| self.tab_of(rec))
            .unwrap_or(chat);
        let moves = changes_tabs(name, args);
        if target != self.tabs.active && moves {
            let no = crate::mcp::ToolResult::error(
                "The person is looking at another document while you work on this one: open, switch or make documents when they're back on it.",
            );
            return (no, None);
        }
        if !moves {
            return self.visit(target, |s| s.run_panel_call(name, args));
        }
        // It opens, makes or switches documents itself: the one that
        // comes forward is the one it's working on from here (its chat
        // stays with the document it was asked in).
        let (before, asked_in) = (self.session.rec, self.tab_infos()[chat].name.clone());
        let r = self.run_panel_call(name, args);
        if self.session.rec != before {
            self.agent.follow = Some(self.session.rec);
            if !self.agent.running() {
                self.agent.log.push(crate::agent::Entry::Info(tr!(
                    "{agent} is working here, from the chat in “{document}”.",
                    agent = self.agent.kind.name(),
                    document = asked_in
                )));
            }
        }
        r
    }
}

/// A tool call that opens, makes or brings forward a document (in a batch
/// too), which can't be done on one that isn't in front.
fn changes_tabs(name: &str, args: &serde_json::Value) -> bool {
    const TABS: [&str; 3] = ["open_file", "new_document", "switch_document"];
    TABS.contains(&name)
        || (name == "batch"
            && args["steps"].as_array().is_some_and(|steps| {
                steps
                    .iter()
                    .any(|st| st["tool"].as_str().is_some_and(|t| TABS.contains(&t)))
            }))
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_connection_the_planner_made_is_clicked_into_a_route() {
        use serde_json::json;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 900.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20">
            <rect id="left" x="0" y="0" width="10" height="10" fill="#aa0000"/>
            <rect id="right" x="16" y="0" width="10" height="10" fill="#aa0000"/></svg>"##;
        let s = h.state_mut();
        assert!(
            !s.run_tool("add_svg", &json!({ "svg": svg, "replace": true }))
                .is_error
        );
        // Sewn across the 6 mm between them by the document's Connect.
        assert!(
            !s.run_tool("set_document", &json!({ "connect_mm": 20 }))
                .is_error
        );
        s.set_tool(Tool::Select);
        h.run_steps(4);
        assert_eq!(h.state().design.bridges.len(), 1);
        let (a, b) = h.state().design.bridges[0];
        let right = h.state().names.iter().position(|n| n == "right").unwrap();
        assert!(h.state().doc.shapes[right].params.via.is_none());
        // A click on it takes it in hand: yellow, with a dot to pull a
        // point out of, and the design as it was.
        let at = h
            .state()
            .view
            .to_screen(h.state().canvas_rect, a.lerp(b, 0.25));
        let (cuts, undo) = (h.state().design.trim_count(), h.state().undo.len());
        h.hover_at(at);
        h.run_steps(2);
        h.get_by_label("Reshape this connection").click();
        h.run_steps(3);
        let uid = h.state().doc.shapes[right].uid;
        assert_eq!(h.state().route_active, Some(uid));
        assert!(
            h.state().doc.shapes[right].params.via.is_none(),
            "not changed yet"
        );
        assert_eq!(h.state().undo.len(), undo);
        // Reshaped (a point pulled out of its middle): the object's own
        // route from here, in one step.
        let mid = h
            .state()
            .view
            .to_screen(h.state().canvas_rect, a.lerp(b, 0.5));
        h.hover_at(mid);
        h.run_steps(1);
        h.drag_at(mid);
        h.run_steps(1);
        h.hover_at(mid + Vec2::new(0.0, 15.0));
        h.run_steps(1);
        h.hover_at(mid + Vec2::new(0.0, 30.0));
        h.run_steps(1);
        h.drop_at(mid + Vec2::new(0.0, 30.0));
        h.run_steps(3);
        let s = h.state();
        let right = s.names.iter().position(|n| n == "right").unwrap();
        assert_eq!(
            s.doc.shapes[right].params.via.as_ref().map(Vec::len),
            Some(1)
        );
        assert_eq!(s.undo.len(), undo + 1);
        assert_eq!(s.design.routes.len(), 1);
        assert_eq!(s.design.trim_count(), cuts);
        // A press somewhere else lets it go: no yellow left behind.
        let away = s.canvas_rect.left_top() + Vec2::new(30.0, 30.0);
        h.hover_at(away);
        h.run_steps(1);
        h.drag_at(away);
        h.run_steps(1);
        h.drop_at(away);
        h.run_steps(2);
        assert_eq!(h.state().route_active, None);
        assert!(h.query_by_label("Thread route point 1").is_none());
    }

    /// A design with a route from an object in the closed group "pair"
    /// (the last row in Layers) to "right", and a group of more layers
    /// than the list has room for (open, if `long`); the route clicked on
    /// the canvas, which leaves the list as it was, as selecting a layer
    /// there does.
    #[cfg(test)]
    fn with_a_route_in_hand(
        float: bool,
        front: crate::dock::PanelId,
        long: bool,
    ) -> (egui_kittest::Harness<'static, Studio>, usize, usize) {
        use crate::dock::{PanelId, Place};
        use egui_kittest::kittest::Queryable;
        let mut h = egui_kittest::Harness::builder()
            .with_size(Vec2::new(1400.0, 900.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        let others: String = (0..40)
            .map(|k| {
                let (x, y) = (k % 10 * 8, 40 + k / 10 * 8);
                format!(r##"<rect id="other{k}" x="{x}" y="{y}" width="5" height="5" fill="#0000aa"/>"##)
            })
            .collect();
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="80mm" viewBox="0 0 80 80">
            <g id="pair"><rect id="mate" x="0" y="14" width="10" height="10" fill="#aa0000"/>
            <rect id="left_keep=1" x="0" y="0" width="10" height="10" fill="#aa0000"/></g>
            <rect id="right_keep=1_via=0:-20" x="60" y="0" width="10" height="10" fill="#aa0000"/>
            <g id="rest">{others}</g></svg>"##
        );
        let s = h.state_mut();
        s.set_document(zigzag::document::Document::from_svg(&svg, "route", None).unwrap());
        s.layout.expanded.clear();
        if long {
            s.layout.expanded.insert("rest".into());
        }
        s.dock.reveal(PanelId::Objects);
        s.dock.active[PanelId::Objects.index()] = Some(front);
        if float {
            s.dock.move_panel(PanelId::Objects, Place::Float, None);
        }
        s.set_tool(Tool::Select);
        for _ in 0..200 {
            h.run_steps(1);
            if h.state().plan_is_current() && !h.state().design.routes.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run_steps(4);
        // (Sequence's color blocks closed, as the group is in Layers.)
        h.state_mut().sequence_fold(true);
        h.run_steps(2);
        let way = h.state().design.routes[0].1.clone();
        let at = h
            .state()
            .view
            .to_screen(h.state().canvas_rect, way[1].lerp(way[2], 0.3));
        h.hover_at(at);
        h.run_steps(2);
        let (from, to) = h.state().route_ends.expect("lit under the pointer");
        let from = from.expect("and where it comes from");
        let name = |h: &egui_kittest::Harness<'_, Studio>, uid| {
            let s = h.state();
            let i = s.doc.shapes.iter().position(|x| x.uid == uid).unwrap();
            s.names[i].clone()
        };
        assert_eq!(name(&h, to), "right");
        assert!(["left", "mate"].contains(&name(&h, from).as_str()));
        let before = rows_in_view(&h);
        assert!(!before.is_empty());
        h.get_by_label("Reshape this connection").click();
        h.run_steps(20);
        assert_eq!(h.state().route_active, Some(to));
        assert_eq!(rows_in_view(&h), before, "nothing opened or scrolled");
        (h, from, to)
    }

    /// Press and let go at `at`.
    #[cfg(test)]
    fn press(h: &mut egui_kittest::Harness<'_, Studio>, at: Pos2) {
        h.hover_at(at);
        h.run_steps(1);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(3);
    }

    /// The rows in view in Layers or Sequence, and where each is.
    #[cfg(test)]
    fn rows_in_view(h: &egui_kittest::Harness<'_, Studio>) -> Vec<(Option<String>, Rect)> {
        use egui_kittest::kittest::{By, NodeT, Queryable};
        h.query_all(By::new().role(egui::accesskit::Role::ListItem))
            .map(|n| (n.accesskit_node().label(), n.rect()))
            .collect()
    }

    /// The row in Layers of the object `uid`, if it's in view.
    #[cfg(test)]
    fn row_of(h: &egui_kittest::Harness<'_, Studio>, uid: usize) -> Option<Rect> {
        use egui_kittest::kittest::Queryable;
        let s = h.state();
        let i = s.doc.shapes.iter().position(|x| x.uid == uid)?;
        h.query_all_by_role_and_label(egui::accesskit::Role::ListItem, &s.names[i])
            .map(|n| n.rect())
            .next()
    }

    #[test]
    fn a_connection_in_hand_stays_while_the_panels_are_used() {
        use crate::dock::PanelId;
        // (The panel over the canvas too, where a press is within it.)
        for float in [false, true] {
            let (mut h, from, to) = with_a_route_in_hand(float, PanelId::Objects, false);
            assert!(row_of(&h, from).is_none(), "in a closed group");
            // Its group opened by its arrow, to look for it.
            let group = egui_kittest::kittest::Queryable::query_all_by_role_and_label(
                &h,
                egui::accesskit::Role::ListItem,
                "pair",
            )
            .map(|n| n.rect())
            .next()
            .expect("the group's row");
            let arrow = crate::dock::group_arrow(&h.ctx, group);
            assert_eq!(h.state().canvas_rect.contains(arrow), float);
            press(&mut h, arrow);
            assert_eq!(h.state().route_active, Some(to), "float: {float}");
            assert_eq!(h.state().route_ends, Some((Some(from), to)));
            assert!(h.state().run_open("pair", 0), "the press was the arrow's");
            let row = row_of(&h, from).expect("its row");
            assert!(row.top() > group.top());
            // Another layer selected: let go.
            let other = h.state().names.iter().position(|n| n == "other3").unwrap();
            h.state_mut().set_selection(&[other]);
            h.run_steps(2);
            assert_eq!(h.state().route_active, None);
            assert_eq!(h.state().route_ends, None);
        }
    }

    #[test]
    fn a_connection_clicked_leaves_the_lists_as_they_are() {
        use crate::dock::PanelId;
        use egui_kittest::kittest::Queryable;
        // Sequence in front, its color blocks closed: they stay so (see
        // `with_a_route_in_hand`).
        let (mut h, from, to) = with_a_route_in_hand(false, PanelId::Sequence, true);
        assert!(row_of(&h, from).is_none() && row_of(&h, to).is_none());
        // Then to Layers, by its tab: still in hand, and the list is at
        // its top, its group closed.
        let tab = h.get_by_label("Layers tab").rect().center();
        press(&mut h, tab);
        h.run_steps(20);
        assert_eq!(
            h.state().dock.active[PanelId::Objects.index()],
            Some(PanelId::Objects)
        );
        assert_eq!(h.state().route_active, Some(to));
        assert!(!h.state().run_open("pair", 0));
        let top = h.state().names.iter().position(|n| n == "other39").unwrap();
        let top = h.state().doc.shapes[top].uid;
        assert!(row_of(&h, top).is_some(), "not scrolled");
        assert!(row_of(&h, to).is_none(), "further down");
        // Layers in front when it's clicked: the same.
        let (mut h, _, to) = with_a_route_in_hand(false, PanelId::Objects, true);
        assert!(row_of(&h, to).is_none());
        // A press elsewhere on the canvas lets it go, and the marks.
        let away = h.state().canvas_rect.left_top() + Vec2::new(30.0, 30.0);
        press(&mut h, away);
        assert_eq!(h.state().route_active, None);
        assert_eq!(h.state().route_ends, None);
    }

    #[test]
    fn a_connection_in_hand_is_let_go_with_its_document_and_when_its_gone() {
        use crate::dock::PanelId;
        // Another tab, whose objects have the same uids.
        let (mut h, _, _) = with_a_route_in_hand(false, PanelId::Objects, false);
        h.state_mut().new_tab();
        assert_eq!(h.state().route_active, None);
        assert_eq!(h.state().route_ends, None);
        // Another document in this one.
        let (mut h, _, _) = with_a_route_in_hand(false, PanelId::Objects, false);
        let doc = h.state().blank_document();
        h.state_mut().set_document(doc);
        assert_eq!(h.state().route_active, None);
        // Cut, as from its row in Layers: there's no connection to have.
        let (mut h, from, _) = with_a_route_in_hand(false, PanelId::Objects, false);
        let i = h
            .state()
            .doc
            .shapes
            .iter()
            .position(|s| s.uid == from)
            .unwrap();
        h.state_mut()
            .structural(|d| {
                d.shapes[i].params.trim = Some(true);
                Ok(())
            })
            .unwrap();
        for _ in 0..200 {
            h.run_steps(1);
            if h.state().plan_is_current() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run_steps(3);
        assert!(h.state().plan_is_current());
        assert_eq!(h.state().route_active, None);
        assert_eq!(h.state().route_ends, None);
    }

    #[test]
    fn a_pending_plan_keeps_the_route_in_hand() {
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 900.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="30mm" viewBox="0 0 80 30">
            <rect id="left" x="0" y="0" width="10" height="10" fill="#aa0000"/>
            <rect id="right_via=0:20" x="60" y="0" width="10" height="10" fill="#aa0000"/>
        </svg>"##;
        h.state_mut()
            .set_document(zigzag::document::Document::from_svg(svg, "route", None).unwrap());
        h.state_mut().set_tool(Tool::Select);
        h.run_steps(4);
        let uid = h.state().doc.shapes[1].uid;
        assert_eq!(h.state().design.routes.len(), 1);
        let drag = RouteDrag {
            uid,
            k: 0,
            insert: false,
            at: P::new(0.0, 200.0),
        };
        let s = h.state_mut();
        s.route_active = Some(uid);
        s.route_drag = Some(drag);
        // Hold the pending flag for a frame, independent of worker timing.
        s.planner.pending = true;
        h.run_steps(1);
        assert!(!h.state().plan_is_current());
        assert_eq!(h.state().route_active, Some(uid));
        assert_eq!(h.state().route_drag, Some(drag));
        assert!(h.query_by_label("Thread route point 1").is_none());
    }

    #[test]
    fn a_thread_route_is_reshaped_by_its_points_on_the_canvas() {
        use serde_json::json;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 900.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="20mm" viewBox="0 0 80 20">
            <rect id="left" x="0" y="0" width="10" height="10" fill="#aa0000"/>
            <rect id="right" x="60" y="0" width="10" height="10" fill="#aa0000"/></svg>"##;
        let s = h.state_mut();
        assert!(
            !s.run_tool("add_svg", &json!({ "svg": svg, "replace": true }))
                .is_error
        );
        assert!(
            !s.run_tool(
                "set_object",
                &json!({ "object": "right", "route_mm": [[0.0, 20.0]] })
            )
            .is_error
        );
        s.set_tool(Tool::Select);
        h.run_steps(4);
        // Nothing in hand: no points to take hold of. Its object selected:
        // there they are.
        assert!(h.query_by_label("Thread route point 1").is_none());
        let right = h.state().names.iter().position(|n| n == "right").unwrap();
        h.state_mut().set_selection(&[right]);
        h.run_steps(2);
        h.get_by_label("Thread route point 1");
        let via = |h: &Harness<'_, Studio>| {
            let s = h.state();
            let i = s.names.iter().position(|n| n == "right").unwrap();
            s.doc.shapes[i].params.via.clone().unwrap()
        };
        let screen =
            |h: &Harness<'_, Studio>, q: P| h.state().view.to_screen(h.state().canvas_rect, q);
        // Its one point, dragged 10 mm down: the route goes through there.
        let at = screen(&h, P::new(0.0, 200.0));
        let undo = h.state().undo.len();
        h.hover_at(at);
        h.run_steps(1);
        h.drag_at(at);
        h.run_steps(1);
        let to = screen(&h, P::new(0.0, 300.0));
        h.hover_at(at + (to - at) * 0.5);
        h.run_steps(1);
        h.hover_at(to);
        h.run_steps(1);
        h.drop_at(to);
        h.run_steps(3);
        let v = via(&h);
        assert_eq!(v.len(), 1);
        assert!((v[0].0).abs() < 0.3 && (v[0].1 - 30.0).abs() < 0.3, "{v:?}");
        assert_eq!(h.state().undo.len(), undo + 1, "one step");
        // The dot in the middle of a stretch, pulled out: a point more.
        let (_, way) = h.state().design.routes[0].clone();
        let mid = way[1].lerp(way[2], 0.5);
        let at = screen(&h, mid);
        h.hover_at(at);
        h.run_steps(1);
        h.drag_at(at);
        h.run_steps(1);
        let to = at + Vec2::new(0.0, 40.0);
        h.hover_at(at + Vec2::new(0.0, 20.0));
        h.run_steps(1);
        h.hover_at(to);
        h.run_steps(1);
        h.drop_at(to);
        h.run_steps(3);
        assert_eq!(via(&h).len(), 2, "{:?}", via(&h));
        // And a point right-clicked goes.
        h.get_by_label("Thread route point 1").click_secondary();
        h.run_steps(3);
        assert_eq!(via(&h).len(), 1);
    }
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    #[test]
    fn a_trackpad_flick_moves_the_content_in_the_frame_it_comes_in() {
        use egui::{Event, MouseWheelSource, MouseWheelUnit, TouchPhase};
        let wheel = |unit, dy: f32| Event::MouseWheel {
            unit,
            delta: egui::vec2(0.0, dy),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        };
        // How far egui scrolls in the frame a flick comes in.
        let first_frame = |events: Vec<Event>| {
            let ctx = egui::Context::default();
            let mut moved = egui::Vec2::ZERO;
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| moved = ui.input(|i| i.smooth_scroll_delta));
            out.textures_delta.clear();
            moved.y
        };
        let flick = vec![wheel(MouseWheelUnit::Point, 30.0)];
        let mut split = flick.clone();
        immediate_scrolling(&mut split);
        assert!(first_frame(flick) < 29.0, "egui on its own eases it in");
        assert!(
            (first_frame(split.clone()) - 30.0).abs() < 1e-3,
            "all of it, at once"
        );
        assert!(split.len() >= 4);
        // A wheel's notch keeps its easing; a small step is left as it is.
        let mut other = vec![
            wheel(MouseWheelUnit::Line, 1.0),
            wheel(MouseWheelUnit::Point, 5.0),
        ];
        immediate_scrolling(&mut other);
        assert_eq!(other.len(), 2);
    }

    fn studio(select: Option<usize>) -> Harness<'static, Studio> {
        let path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1500.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(Some(path), select),
            );
        h.run_steps(4);
        h
    }

    fn index_of(h: &Harness<'_, Studio>, name: &str) -> usize {
        h.state()
            .names
            .iter()
            .position(|n| n == name)
            .unwrap_or_else(|| panic!("{name} not in {:?}", h.state().names))
    }

    fn kind(h: &Harness<'_, Studio>, i: usize) -> Option<Kind> {
        h.state().doc.shapes[i].params.kind
    }

    #[test]
    fn selecting_does_not_create_undo_steps() {
        for sel in 0..4 {
            let h = studio(Some(sel));
            assert!(
                h.state().undo.is_empty(),
                "selecting shape {sel} registered an edit"
            );
            assert!(!h.state().modified);
        }
    }

    #[test]
    fn type_buttons_change_stitch_type_and_undo_restores() {
        let mut h = studio(None);
        let sun = index_of(&h, "sun");
        h.state_mut().select_index(Some(sun));
        h.run_steps(2);
        assert_eq!(kind(&h, sun), Some(Kind::Fill));
        let before = h.state().design.stitch_count();

        h.get_by_label("Run").click();
        h.run_steps(3);
        assert_eq!(kind(&h, sun), Some(Kind::Run));
        assert_ne!(
            h.state().design.stitch_count(),
            before,
            "design was re-planned"
        );
        assert!(h.state().modified);

        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
        h.run_steps(3);
        assert_eq!(kind(&h, sun), Some(Kind::Fill));
        assert_eq!(h.state().design.stitch_count(), before);

        h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z);
        h.run_steps(3);
        assert_eq!(kind(&h, sun), Some(Kind::Run));

        // An 11 mm disc is too wide for a satin column: it's filled, and the
        // checks say why.
        h.get_by_label("Satin").click();
        h.run_steps(3);
        assert_eq!(kind(&h, sun), Some(Kind::Satin));
        assert!(
            h.state()
                .issues
                .iter()
                .any(|x| x.shape == Some(sun)
                    && x.level == Level::Warning
                    && x.message.starts_with(zigzag::checks::SAID_FILLED))
        );
        // And the panel says so under the stitch types.
        h.get_by_label_contains(zigzag::checks::SAID_FILLED);
    }

    #[test]
    fn a_text_too_wide_for_satin_says_its_filled_once() {
        // Big bold letters, several of them too wide for satin: one warning
        // under the stitch types, which opens to what's said of each.
        use zigzag::checks::SAID_FILLED;
        let mut h = studio(None);
        let _ = h.state_mut().run_tool(
            "add_text",
            &serde_json::json!({ "text": "CAMP", "size_mm": 60.0, "bold": true }),
        );
        let text = h.state().doc.shapes.len() - 1;
        h.state_mut().set_selection(&[text]);
        h.state_mut().set_kind_selected(Kind::Satin);
        h.run_steps(6);
        let said: std::collections::BTreeSet<String> = h
            .state()
            .issues
            .iter()
            .filter(|x| x.shape == Some(text) && x.message.starts_with(SAID_FILLED))
            .map(|x| x.message.clone())
            .collect();
        assert!(said.len() > 1, "{said:?}");
        h.get_by_label(SAID_FILLED).click();
        h.run_steps(4);
        let all = said.iter().map(String::as_str).collect::<Vec<_>>();
        assert!(h.query_by_label(SAID_FILLED).is_none(), "it's open");
        let open = h.query_all_by_label_contains(all[0]);
        assert_eq!(open.count(), 1);
        for s in all {
            h.get_by_label_contains(s);
        }
    }

    #[test]
    fn keyboard_shortcuts_set_type() {
        let mut h = studio(None);
        let swoosh = index_of(&h, "swoosh");
        h.state_mut().select_index(Some(swoosh));
        h.run_steps(1);
        let (undo, stitches) = (h.state().undo.len(), h.state().design.stitch_count());
        h.key_press(Key::R);
        h.run_steps(2);
        assert_eq!(kind(&h, swoosh), Some(Kind::Run));
        // An edit like any other: undoable, unsaved, and re-planned.
        assert_eq!(h.state().undo.len(), undo + 1);
        assert!(h.state().modified);
        assert_ne!(h.state().design.stitch_count(), stitches);
        // Fill isn't offered for open strokes, so F does nothing.
        h.key_press(Key::F);
        h.run_steps(2);
        assert_eq!(kind(&h, swoosh), Some(Kind::Run));
    }

    #[test]
    fn list_and_canvas_clicks_select_objects() {
        let mut h = studio(None);
        h.get_by_label("swoosh").click();
        h.run_steps(2);
        assert_eq!(h.state().sel_index(), Some(index_of(&h, "swoosh")));

        let sun = index_of(&h, "sun");
        let c = shape_bounds(&h.state().doc.shapes[sun]).center();
        let at = h.state().view.to_screen(h.state().canvas_rect, c);
        h.hover_at(at);
        h.run_steps(1);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(2);
        assert_eq!(h.state().sel_index(), Some(sun));
    }

    #[test]
    fn angle_tool_drag_sets_fill_angle() {
        let mut h = studio(None);
        let sun = index_of(&h, "sun");
        h.state_mut().select_index(Some(sun));
        h.state_mut().tool = Tool::Angle;
        h.run_steps(2);
        let c = shape_bounds(&h.state().doc.shapes[sun]).center();
        let a = h.state().view.to_screen(h.state().canvas_rect, c);
        let steps = [a, a + Vec2::new(20.0, 20.0), a + Vec2::new(60.0, 60.0)];
        h.hover_at(steps[0]);
        h.run_steps(1);
        h.drag_at(steps[0]);
        h.run_steps(1);
        for &p in &steps[1..] {
            h.hover_at(p);
            h.run_steps(1);
        }
        h.drop_at(steps[2]);
        h.run_steps(3);
        assert_eq!(h.state().doc.shapes[sun].params.angle, Some(45.0));
        assert_eq!(h.state().undo.len(), 1, "one drag = one undo step");
    }

    #[test]
    fn clicks_select_whole_groups_and_command_click_one_object() {
        let path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/groups.svg"));
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1500.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(Some(path), None),
            );
        // (Layers in front, as this is about its list.)
        h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
        h.run_steps(4);
        assert_eq!(h.state().doc.shapes.len(), 7);
        let petal = 0;
        let flower = h.state().group_members("flower");
        assert_eq!(flower.len(), 5);
        let at = h.state().view.to_screen(
            h.state().canvas_rect,
            shape_bounds(&h.state().doc.shapes[petal]).center(),
        );
        h.hover_at(at);
        h.run_steps(1);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(2);
        let mut sel = h.state().sel_indices();
        sel.sort_unstable();
        assert_eq!(
            sel, flower,
            "a click selects the outermost group, not the whole layer"
        );

        h.key_down(Key::Escape);
        h.run_steps(1);
        h.state_mut().click_select(petal, false, true);
        h.run_steps(1);
        assert_eq!(
            h.state().sel_indices(),
            vec![petal],
            "⌘-click picks one object"
        );

        // The Layers panel lists the groups.
        h.get_by_label("flower");
        h.get_by_label("Group");
    }

    fn groups_studio() -> Harness<'static, Studio> {
        let path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/groups.svg"));
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1500.0))
            // Real frame times, so two clicks make a double-click.
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(Some(path), None),
            );
        h.run_steps(4);
        h
    }

    fn screen_center(h: &Harness<'_, Studio>, i: usize) -> Pos2 {
        h.state().view.to_screen(
            h.state().canvas_rect,
            shape_bounds(&h.state().doc.shapes[i]).center(),
        )
    }

    fn drag_by(h: &mut Harness<'_, Studio>, from: Pos2, by: Vec2) {
        h.hover_at(from);
        h.run_steps(1);
        h.drag_at(from);
        h.run_steps(1);
        for k in 1..=4 {
            h.hover_at(from + by * (k as f32 / 4.0));
            h.run_steps(1);
        }
        h.drop_at(from + by);
        h.run_steps(3);
    }

    fn double_click(h: &mut Harness<'_, Studio>, at: Pos2) {
        h.hover_at(at);
        // Long enough after any earlier click not to make a triple-click.
        h.run_steps(30);
        for _ in 0..2 {
            h.drag_at(at);
            h.run_steps(1);
            h.drop_at(at);
            h.run_steps(1);
        }
        h.run_steps(2);
    }

    fn sorted_sel(h: &Harness<'_, Studio>) -> Vec<usize> {
        let mut v = h.state().sel_indices();
        v.sort_unstable();
        v
    }

    #[test]
    fn dragging_moves_the_whole_group_until_you_go_into_it() {
        let mut h = groups_studio();
        // Clicks here land on art the task bar would cover.
        h.state_mut().dock.task_bar = false;
        let petal = 0;
        let flower = h.state().group_members("flower");
        let petals = h.state().group_members("petals");
        let center_of =
            |h: &Harness<'_, Studio>, i: usize| shape_bounds(&h.state().doc.shapes[i]).center();
        let before: Vec<P> = (0..7).map(|i| center_of(&h, i)).collect();

        // A plain drag on a petal moves the whole flower.
        let at = screen_center(&h, petal);
        drag_by(&mut h, at, Vec2::new(60.0, 0.0));
        assert_eq!(sorted_sel(&h), flower);
        for (i, b) in before.iter().enumerate() {
            let moved = (center_of(&h, i) - *b).len() > 1.0;
            assert_eq!(moved, flower.contains(&i), "object {i}");
        }
        assert_eq!(h.state().undo.len(), 1);

        // Double-click goes into the flower: a click now picks the petals group.
        let at = screen_center(&h, petal);
        double_click(&mut h, at);
        assert_eq!(h.state().layout.isolated, vec!["flower".to_string()]);
        assert_eq!(sorted_sel(&h), petals);
        h.get_by_label("Exit Group");

        // Again: into the petals, and a drag moves one petal.
        let at = screen_center(&h, petal);
        double_click(&mut h, at);
        assert_eq!(
            h.state().layout.isolated,
            vec!["flower".to_string(), "petals".to_string()]
        );
        assert_eq!(sorted_sel(&h), vec![petal]);
        let other = center_of(&h, 1);
        let mine = center_of(&h, petal);
        let at = screen_center(&h, petal);
        drag_by(&mut h, at, Vec2::new(0.0, 50.0));
        assert!((center_of(&h, petal) - mine).len() > 1.0, "the petal moved");
        assert!(
            (center_of(&h, 1) - other).len() < 1e-6,
            "its neighbour didn't"
        );

        // Esc backs out one level at a time, selecting the group it left.
        h.key_press(Key::Escape);
        h.run_steps(2);
        assert_eq!(h.state().layout.isolated, vec!["flower".to_string()]);
        assert_eq!(sorted_sel(&h), petals);
        h.key_press(Key::Escape);
        h.run_steps(2);
        assert!(h.state().layout.isolated.is_empty());
        assert_eq!(sorted_sel(&h), flower);

        // Select All inside a group means the group.
        let at = screen_center(&h, petal);
        double_click(&mut h, at);
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        h.run_steps(2);
        assert_eq!(sorted_sel(&h), flower);

        // Clicking art outside the group leaves it.
        let line = 5;
        assert!(!flower.contains(&line));
        let at = screen_center(&h, line);
        drag_by(&mut h, at, Vec2::ZERO);
        assert!(h.state().layout.isolated.is_empty());
        let lines = h
            .state()
            .group_members(&h.state().doc.shapes[line].groups[0]);
        assert_eq!(sorted_sel(&h), lines);
    }

    /// Every machine format on the Export menu also opens, and places into
    /// another design, with every stitch where the file has it.
    #[test]
    fn machine_files_open_and_place_stitch_for_stitch() {
        use std::collections::HashSet;
        use zigzag::formats::read::read_stitch_file;
        use zigzag::geom::Bounds;
        let dir = std::env::temp_dir().join(format!("tl-machine-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let badge = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
        let mut source = Studio::with_file(Some(badge.clone()), None);
        let bounds = |pts: &[P]| {
            let mut b = Bounds::empty();
            pts.iter().for_each(|p| b.add(*p));
            b
        };
        // Every stitch of the file is in the plan, the whole design moved
        // by one shift (a file's origin isn't the hoop's center).
        let same_stitches = |s: &mut Studio, file: &[P], what: &str| {
            s.plan_now();
            let plan: Vec<P> = s
                .design
                .blocks
                .iter()
                .flat_map(|b| b.runs.iter().flat_map(|r| r.pts.iter().copied()))
                .collect();
            let shift = bounds(&plan).min - bounds(file).min;
            let have: HashSet<(i64, i64)> = plan
                .iter()
                .map(|q| {
                    let q = *q - shift;
                    assert!(
                        (q.x - q.x.round()).abs() < 0.01 && (q.y - q.y.round()).abs() < 0.01,
                        "{what}: {q:?} is off the file's 0.1 mm grid"
                    );
                    (q.x.round() as i64, q.y.round() as i64)
                })
                .collect();
            for p in file {
                assert!(
                    have.contains(&(p.x.round() as i64, p.y.round() as i64)),
                    "{what}: the stitch at {p:?} moved or went missing"
                );
            }
        };
        for ext in ["pes", "dst", "exp", "jef", "vp3"] {
            let path = dir.join(format!("badge.{ext}"));
            source.export_to(ext, &path).unwrap();
            let file = read_stitch_file(&std::fs::read(&path).unwrap(), ext).unwrap();
            let runs: usize = file.blocks.iter().map(|b| b.runs.len()).sum();
            let pts: Vec<P> = file
                .blocks
                .iter()
                .flat_map(|b| b.runs.iter().flatten().copied())
                .collect();
            assert!(pts.len() > 1000, "{ext}: {} stitches read", pts.len());
            let size = bounds(&pts);
            let manual = |s: &Studio, idx: &[usize]| {
                idx.iter()
                    .all(|&i| s.doc.shapes[i].params.kind == Some(Kind::Manual))
            };

            // Open.
            let mut s = Studio::with_file(Some(path.clone()), None);
            assert!(s.status.starts_with("Opened"), "{ext}: {}", s.status);
            let all: Vec<usize> = (0..s.doc.shapes.len()).collect();
            assert_eq!(all.len(), runs, "{ext}: an object for each run");
            assert!(manual(&s, &all), "{ext}: opened as manual stitches");
            assert!(s.doc.path.is_none(), "{ext}: never saved over as SVG");
            same_stitches(&mut s, &pts, &format!("open {ext}"));

            // Place, into an empty design.
            let mut s = Studio::with_file(None, None);
            s.place_svg(&path);
            assert!(s.status.starts_with("Placed"), "{ext}: {}", s.status);
            let added = s.sel_indices();
            assert_eq!(added.len(), runs, "{ext}: every run placed and selected");
            assert!(manual(&s, &added), "{ext}: placed as manual stitches");
            same_stitches(&mut s, &pts, &format!("place {ext}"));

            // Place, beside artwork that's already there: at the size it
            // was digitized, the artwork untouched, one undo step.
            let mut s = Studio::with_file(Some(badge.clone()), None);
            let before = s.doc.shapes.len();
            s.place_svg(&path);
            assert!(s.status.starts_with("Placed"), "{ext}: {}", s.status);
            let added = s.sel_indices();
            assert_eq!(s.doc.shapes.len(), before + runs, "{ext}");
            assert!(added.iter().all(|&i| i >= before), "{ext}: {added:?}");
            assert!(manual(&s, &added), "{ext}");
            assert!(
                !manual(&s, &[0]),
                "{ext}: the artwork keeps its stitch type"
            );
            let b = s.art_bounds(&added);
            // (A manual run's 0.4 mm line: 0.2 mm past its points all round.)
            assert!(
                (b.width() - size.width() - 4.0).abs() < 0.5
                    && (b.height() - size.height() - 4.0).abs() < 0.5,
                "{ext}: placed {}x{}, the file is {}x{}",
                b.width(),
                b.height(),
                size.width(),
                size.height()
            );
            assert_eq!(s.undo.len(), 1, "{ext}");
        }
        // A file that isn't what its name says: an error, nothing added.
        let bad = dir.join("bad.vp3");
        std::fs::write(&bad, b"not a vp3").unwrap();
        let mut s = Studio::with_file(None, None);
        let before = s.doc.shapes.len();
        s.place_svg(&bad);
        assert!(s.status.starts_with("Couldn't read"), "{}", s.status);
        assert_eq!(s.doc.shapes.len(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_artwork_is_scaled_to_fit_the_hoop() {
        let dir = std::env::temp_dir().join(format!("tl-fit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.svg");
        std::fs::write(
            &path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="150mm" viewBox="0 0 300 150">
              <rect width="300" height="150" fill="#2f4858"/>
              <circle cx="150" cy="75" r="40" fill="#e76f51"/>
            </svg>"##,
        )
        .unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1500.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(Some(path.clone()), None),
            );
        h.run_steps(4);
        let all: Vec<usize> = (0..h.state().doc.shapes.len()).collect();
        let b = h.state().art_bounds(&all);
        assert!((b.width() - 960.0).abs() < 2.0, "96 mm wide: {}", b.width());
        assert!(b.center().len() < 1.0, "centered");
        assert!(
            h.state().status.contains("scaled to 32%"),
            "{}",
            h.state().status
        );
        assert!(h.state().sel_indices().is_empty(), "nothing left selected");
        assert!(!h.state().design_over_hoop());
        assert_eq!(h.state().undo.len(), 1);

        // ⌘Z: full size again.
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
        h.run_steps(3);
        assert!((h.state().art_bounds(&all).width() - 3000.0).abs() < 2.0);

        // Fit to Hoop works on demand, and grows small art too.
        h.state_mut().set_selection(&[1]);
        assert!(h.state_mut().fit_to_hoop(false).is_some());
        h.run_steps(2);
        let c = h.state().art_bounds(&[1]);
        assert!((c.width() - 960.0).abs() < 2.0, "{}", c.width());

        // Artwork that already fits opens as it is.
        let mut h = groups_studio();
        assert!(h.state().undo.is_empty());
        h.run_steps(1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_and_undo() {
        let mut h = studio(None);
        let n = h.state().doc.shapes.len();
        let sun = index_of(&h, "sun");
        h.state_mut().select_index(Some(sun));
        h.run_steps(1);
        h.key_press(Key::Delete);
        h.run_steps(3);
        assert_eq!(h.state().doc.shapes.len(), n - 1);
        assert!(!h.state().names.contains(&"sun".to_string()));
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
        h.run_steps(3);
        assert_eq!(h.state().doc.shapes.len(), n);
    }

    #[test]
    fn document_toggles_replan_and_are_undoable() {
        let mut h = studio(None);
        h.state_mut().prefs.advanced = true;
        h.run_steps(2);
        let before = h.state().design.stitch_count();
        h.get_by_label("Remove overlaps").click();
        h.run_steps(3);
        assert!(!h.state().doc.settings.remove_overlaps);
        assert_ne!(
            h.state().design.stitch_count(),
            before,
            "re-planned with the hidden stitches back"
        );
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
        h.run_steps(3);
        assert!(h.state().doc.settings.remove_overlaps);
    }

    /// Three fills, a blanket stitch and an open line, with nothing selected.
    fn mixed_studio() -> Harness<'static, Studio> {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="90mm" height="60mm" viewBox="0 0 90 60">
            <rect id="a_fill_angle=10" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="b_fill_angle=20_spacing=0.6" x="25" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="c_fill" x="45" y="5" width="15" height="15" fill="#0000c0"/>
            <rect id="d_blanket_spacing=3" x="65" y="5" width="15" height="15" fill="#0000c0"/>
            <path id="e_run" d="M5 40 L60 40" fill="none" stroke="#00c000" stroke-width="0.5"/>
        </svg>"##;
        let doc = Document::from_svg(svg, "t", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1500.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.state_mut().set_document(doc);
        h.run_steps(4);
        h
    }

    /// Drag the Stitch panel's `label` slider part of the way along.
    fn drag_slider(h: &mut Harness<'_, Studio>, label: &str, to: f32) {
        use egui::accesskit::Role;
        use egui_kittest::kittest::NodeT;
        let r = h
            .query_all_by_label(label)
            .find(|n| {
                let n = n.accesskit_node();
                n.role() == Role::Slider
            })
            .unwrap_or_else(|| panic!("no {label} slider"))
            .rect();
        let at = |t: f32| Pos2::new(r.left() + r.width() * t, r.center().y);
        h.hover_at(at(0.5));
        h.run_steps(1);
        h.drag_at(at(0.5));
        h.run_steps(1);
        for k in 1..=4 {
            h.hover_at(at(0.5 + (to - 0.5) * k as f32 / 4.0));
            h.run_steps(1);
        }
        h.drop_at(at(to));
        h.run_steps(3);
    }

    #[test]
    fn a_setting_changes_for_every_selected_object_of_its_type() {
        let mut h = mixed_studio();
        let all: Vec<Params> = h.state().doc.shapes.iter().map(|s| s.params.clone()).collect();
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(3);
        assert!(h.state().undo.is_empty(), "showing them changes nothing");
        drag_slider(&mut h, "Angle", 0.8);
        let now = |h: &Harness<'_, Studio>, i: usize| h.state().doc.shapes[i].params.clone();
        let angle = now(&h, 0).angle;
        assert_ne!(angle, all[0].angle);
        assert_eq!(now(&h, 1).angle, angle);
        // Only that: its spacing is still its own.
        assert_eq!(now(&h, 1).spacing, Some(0.6));
        assert_eq!(now(&h, 2), all[2], "not selected");
        assert_eq!(now(&h, 3), all[3], "not selected");
        assert_eq!(now(&h, 4), all[4], "not selected");
        assert_eq!(h.state().undo.len(), 1, "one drag = one undo step");

        // (Nor a blanket stitch's, which isn't between rows.)
        drag_slider(&mut h, "Spacing", 0.9);
        let spacing = now(&h, 0).spacing;
        assert!(spacing.is_some() && spacing != Some(0.6));
        assert_eq!(now(&h, 1).spacing, spacing);
        assert_eq!(now(&h, 3).spacing, Some(3.0));

        for _ in 0..2 {
            h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
            h.run_steps(3);
        }
        for (i, was) in all.iter().enumerate() {
            assert_eq!(&now(&h, i), was, "undone");
        }
    }

    /// A slider of a mixed setting goes on being dragged once it's set by
    /// the first of it.
    #[test]
    fn a_mixed_slider_is_dragged_in_one_go() {
        let mut h = mixed_studio();
        // (The same spacing, but for the second.)
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(3);
        let angles = |h: &Harness<'_, Studio>| {
            let s = &h.state().doc.shapes;
            (s[0].params.angle, s[1].params.angle)
        };
        assert_eq!(angles(&h), (Some(10.0), Some(20.0)));
        drag_slider(&mut h, "Angle", 0.95);
        let (a, b) = angles(&h);
        assert!(a == b && a.unwrap() > 60.0, "all the way: {a:?} {b:?}");
        assert_eq!(h.state().undo.len(), 1);
    }

    #[test]
    fn a_shapes_settings_arent_its_own_outlines() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="30mm" viewBox="0 0 60 30">
            <rect id="patch" x="5" y="5" width="20" height="15" fill="#c00000" stroke="#000000" stroke-width="1"/>
            <rect id="other_fill" x="30" y="5" width="20" height="15" fill="#c00000"/>
        </svg>"##;
        let mut h = mixed_studio();
        h.state_mut()
            .set_document(Document::from_svg(svg, "t", None).unwrap());
        h.run_steps(4);
        let part = |h: &Harness<'_, Studio>, want: zigzag::svg::Part| {
            let shapes = &h.state().doc.shapes;
            shapes.iter().position(|s| s.id == "patch" && s.part == want).unwrap()
        };
        let fill = part(&h, zigzag::svg::Part::Fill);
        let outline = part(&h, zigzag::svg::Part::Stroke);
        let other = index_of(&h, "other");
        // (Even sewn the same way, as a list of objects goes.)
        h.state_mut().set_selection(&[fill, outline, other]);
        h.run_steps(2);
        let was = h.state().doc.shapes[outline].params.clone();
        assert_eq!(h.state().sewn_alike(fill), [other]);
        drag_slider(&mut h, "Angle", 0.8);
        let s = &h.state().doc.shapes;
        assert_eq!(s[other].params.angle, s[fill].params.angle);
        assert!(s[fill].params.angle.is_some());
        assert_eq!(s[outline].params, was);
    }

    #[test]
    fn reset_puts_back_how_the_selection_is_stitched_and_no_more() {
        let mut h = mixed_studio();
        for i in [0, 1] {
            let p = &mut h.state_mut().doc.shapes[i].params;
            p.lock = Some(true);
            p.thread = Some([1, 2, 3]);
            p.trim = Some(true);
            p.keep = Some(true);
        }
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(3);
        h.get_by_label("Reset to Defaults").scroll_to_me();
        h.run_steps(6);
        let undo = h.state().undo.len();
        h.get_by_label("Reset to Defaults").click();
        h.run_steps(3);
        assert_eq!(h.state().undo.len(), undo + 1, "one undo step");
        let s = &h.state().doc.shapes;
        for i in [0, 1] {
            let p = &s[i].params;
            assert_eq!((p.kind, p.angle, p.spacing), (Some(Kind::Fill), None, None));
            assert_eq!((p.lock, p.keep), (Some(true), Some(true)));
            assert_eq!(p.thread, Some([1, 2, 3]));
        }
        // (No Sewing rows are shown for several: those stay.)
        assert_eq!(s[0].params.trim, Some(true));
        assert_eq!(s[1].params.trim, Some(true));
        assert_eq!(s[3].params.spacing, Some(3.0), "not selected");
    }

    #[test]
    fn the_angle_tool_turns_the_selected_fills_and_no_others() {
        let mut h = mixed_studio();
        let drag = |h: &mut Harness<'_, Studio>, i: usize| {
            let c = shape_bounds(&h.state().doc.shapes[i]).center();
            let a = h.state().view.to_screen(h.state().canvas_rect, c);
            h.hover_at(a);
            h.run_steps(2);
            h.drag_at(a);
            h.run_steps(1);
            for d in [20.0, 60.0] {
                h.hover_at(a + Vec2::splat(d));
                h.run_steps(1);
            }
            h.drop_at(a + Vec2::splat(60.0));
            h.run_steps(3);
        };
        let angles = |h: &Harness<'_, Studio>| -> Vec<Option<f64>> {
            h.state().doc.shapes.iter().map(|s| s.params.angle).collect()
        };
        h.state_mut().set_selection(&[0, 1, 3]);
        h.state_mut().tool = Tool::Angle;
        h.run_steps(2);
        drag(&mut h, 0);
        assert_eq!(angles(&h), [Some(45.0), Some(45.0), None, None, None]);
        assert_eq!(h.state().undo.len(), 1, "one drag = one undo step");

        // Begun on a fill that isn't selected, with no fill shown: that one
        // alone, not what was selected before.
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
        h.run_steps(3);
        h.state_mut().set_selection(&[4, 0]);
        h.state_mut().tool = Tool::Angle;
        h.run_steps(2);
        drag(&mut h, 2);
        assert_eq!(angles(&h), [Some(10.0), Some(20.0), Some(45.0), None, None]);
        assert_eq!(h.state().sel_indices(), [2]);
    }

    #[test]
    fn only_what_changed_is_shared_and_only_where_it_means_something() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="30mm" viewBox="0 0 60 30">
            <rect id="f_satin" x="5" y="5" width="20" height="3" fill="#c00000"/>
            <path id="l_satin" d="M5 20 L40 20" fill="none" stroke="#c00000" stroke-width="2"/>
        </svg>"##;
        let doc = Document::from_svg(svg, "t", None).unwrap();
        let (filled, line) = (&doc.shapes[0], &doc.shapes[1]);
        let with = |s: &Shape, own: &Params, was: &Params, now: &Params| {
            let mut s = s.clone();
            s.params = own.clone();
            share_changes(&mut s, was, now, None);
            s.params
        };
        let satin = Params {
            kind: Some(Kind::Satin),
            ..Params::default()
        };
        // A border is for a filled shape; a width, for a border or a line.
        let border = Params { border: Some(true), ..satin.clone() };
        assert!(with(filled, &satin, &satin, &border).is_border());
        assert_eq!(with(line, &satin, &satin, &border), satin);
        let wide = Params { width: Some(4.0), ..satin.clone() };
        assert_eq!(with(filled, &satin, &satin, &wide), satin);
        assert_eq!(with(filled, &border, &satin, &wide).width, Some(4.0));
        assert_eq!(with(line, &satin, &satin, &wide).width, Some(4.0));
        // Corners, from Auto to Cut: a mitred one is cut too.
        let auto = Params { cut: Some(false), ..satin.clone() };
        let mitred = Params { mitred: Some(true), ..auto.clone() };
        assert!(mitred.satin_mitred());
        assert!(with(filled, &mitred, &auto, &satin).satin_cut());
        // Underlay turned on, where it was turned off whole.
        let off = Params { underlay: Some(false), ..satin.clone() };
        let center = Params { satin_underlay: Some(1), ..satin.clone() };
        assert_eq!(with(filled, &off, &off, &center), center);
        // One stitch type's passes, and not what it keeps for the other.
        let own = Params { fill_underlay: Some(1), ..off.clone() };
        let shared = with(filled, &own, &off, &Params { fill_underlay: Some(2), ..center.clone() });
        assert_eq!((shared.satin_underlay, shared.fill_underlay), (Some(1), Some(1)));

        // Motifs: sized where it's the same one, never drawn over another;
        // taken off, all of them.
        let motif = |x: f64| Params {
            kind: Some(Kind::Fill),
            motif: Some(vec![vec![(0.0, 0.0), (x, 2.0)]]),
            ..Params::default()
        };
        let (small, big, other) = (motif(2.0), motif(4.0), motif(3.0));
        assert_eq!(with(filled, &small, &small, &big), big);
        assert_eq!(with(filled, &other, &small, &big), other);
        let plain = Params { motif: None, ..small.clone() };
        assert_eq!(with(filled, &other, &small, &plain), plain);
        let tiled = Params { tile: Some((5.0, 5.0)), ..small.clone() };
        assert_eq!(with(filled, &other, &small, &tiled).tile, Some((5.0, 5.0)));
        assert_eq!(with(filled, &plain, &small, &tiled), plain);
        // And what's its own stays so.
        let own = Params { start: Some(0.5), lock: Some(true), ..Params::default() };
        assert_eq!(with(filled, &Params::default(), &Params::default(), &own), Params::default());
    }

    /// Each setting that can be mixed: set, to the first object's own value,
    /// it's the others' too, and nothing else of them changes.
    #[test]
    fn a_mixed_setting_is_set_for_all_and_alone() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="30mm" viewBox="0 0 60 30">
            <rect id="one" x="5" y="5" width="20" height="3" fill="#c00000"/>
        </svg>"##;
        let doc = Document::from_svg(svg, "t", None).unwrap();
        let f = doc.settings.fabric();
        let shape = |p: &Params| Shape { params: p.clone(), ..doc.shapes[0].clone() };
        let of = |kind: Kind| Params { kind: Some(kind), ..Params::default() };
        let line = Some(vec![vec![(0.0, 0.0), (2.0, 2.0)]]);
        let motif = Params { motif: line.clone(), ..of(Kind::Fill) };
        let (fill, satin) = (of(Kind::Fill), of(Kind::Satin));
        let border = Params { border: Some(true), ..satin.clone() };
        use Setting as S;
        let cases = [
            (S::Angle, &fill, Params { angle: Some(30.0), ..fill.clone() }),
            (S::Spacing, &fill, Params { spacing: Some(0.7), ..fill.clone() }),
            (S::Spacing, &satin, Params { spacing: Some(f.satin_spacing), ..satin.clone() }),
            (S::Len, &fill, Params { len: Some(2.2), ..fill.clone() }),
            (S::Pull, &fill, Params { pull: Some(0.55), ..fill.clone() }),
            (S::Fade, &fill, Params { fade: Some(50.0), ..fill.clone() }),
            (S::Underlay, &fill, Params { underlay: Some(false), ..fill.clone() }),
            (S::Underlay, &fill, Params { fill_underlay: Some(1), ..fill.clone() }),
            (S::Underlay, &fill, Params { fill_underlay: Some(0), ..fill.clone() }),
            (S::Underlay, &satin, Params { satin_underlay: Some(1), ..satin.clone() }),
            (S::Underlay, &satin, Params { underlay: Some(false), ..satin.clone() }),
            (S::Motif, &fill, motif.clone()),
            (S::Tile, &motif, Params { tile: Some((5.0, 5.0)), ..motif.clone() }),
            (S::Border, &satin, border.clone()),
            (S::Width, &border, Params { width: Some(5.5), ..border.clone() }),
            (S::Overlap, &satin, Params { overlap: Some(true), ..satin.clone() }),
            (S::Corners, &satin, Params { cut: Some(false), ..satin.clone() }),
            (S::Split, &satin, Params { split: Some(0.0), ..satin.clone() }),
            (S::Lean, &satin, Params { lean: Some(9.0), ..satin.clone() }),
            (S::Even, &satin, Params { even: Some(!satin.satin_even()), ..satin.clone() }),
            (
                S::ShortStitches,
                &satin,
                Params { short_stitches: Some(!satin.short_stitches_on()), ..satin.clone() },
            ),
            (S::Colors, &satin, Params { colors: Some(vec![[1; 3], [2; 3]]), ..satin.clone() }),
            (S::Spiral, &of(Kind::Contour), Params { spiral: Some(true), ..of(Kind::Contour) }),
            (S::Repeats, &of(Kind::Run), Params { repeats: Some(3), ..of(Kind::Run) }),
            (S::Cell, &of(Kind::Cross), Params { cell: Some(4.5), ..of(Kind::Cross) }),
            (
                S::Sett,
                &of(Kind::Tartan),
                Params { sett: Some(vec![([9; 3], 3.0)]), ..of(Kind::Tartan) },
            ),
        ];
        for (s, p, q) in &cases {
            for (first, other) in [(*p, q), (q, *p)] {
                // (Another motif can't be set, only none: see its rows.)
                if *s == S::Motif && first.motif.is_some() {
                    continue;
                }
                // (With a lock and a trim of its own, to be left.)
                let mut b = shape(other);
                b.params.lock = Some(true);
                b.params.trim = Some(true);
                let a = shape(first);
                let mixed = Mixed::of(&a, &[&a, &b], &f);
                assert_eq!(mixed.settings, [*s], "{s:?}: that one, alone");
                mixed.set(*s, false);
                assert_eq!(mixed.was_set(), None);
                mixed.set(*s, true);
                assert_eq!(mixed.was_set(), Some(*s));
                let untouched = b.params.clone();
                share_changes(&mut b, first, first, None);
                assert_eq!(b.params, untouched, "{s:?}: not until it's set");
                share_changes(&mut b, first, first, mixed.was_set());
                assert!(Mixed::of(&a, &[&b], &f).settings.is_empty(), "{s:?}: it's the same now");
                assert_eq!((b.params.lock, b.params.trim), (Some(true), Some(true)));
                // Matching, there's nothing to say was set.
                let same = Mixed::of(&a, &[&b], &f);
                same.set(*s, true);
                assert_eq!(same.was_set(), None);
            }
        }
        let off = Params { underlay: Some(false), ..fill.clone() };
        // Said, and the same by default, aren't different.
        for (p, q) in [
            (&fill, Params { spacing: Some(f.fill_spacing), angle: Some(0.0), ..fill.clone() }),
            (&fill, Params { pull: Some(f.fill_pull), len: Some(f.fill_len), ..fill.clone() }),
            (&satin, Params { short_stitches: Some(satin.short_stitches_on()), ..satin.clone() }),
            (&off, Params { underlay: None, fill_underlay: Some(0), ..off.clone() }),
            (&of(Kind::Run), Params { repeats: Some(1), len: Some(f.run_len), ..of(Kind::Run) }),
        ] {
            assert!(Mixed::of(&shape(p), &[&shape(&q)], &f).settings.is_empty(), "{q:?}");
        }
    }

    #[test]
    fn angles_normalize_to_half_turn() {
        assert_eq!(normalize_angle(135.0), -45.0);
        assert_eq!(normalize_angle(-135.0), 45.0);
        assert_eq!(normalize_angle(90.0), 90.0);
        assert_eq!(normalize_angle(-90.0), 90.0);
        // (However far round: an agent can send anything.)
        assert_eq!(normalize_angle(1e300).abs() <= 90.0, true);
        assert_eq!(normalize_angle(360.0 + 30.0), 30.0);
    }
}
