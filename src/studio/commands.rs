//! Every menu command in one place. The same list drives the macOS menu bar,
//! the in-window menus on other systems, and keyboard shortcuts.

use crate::app::{History, Studio, Tool};
use crate::dock::PanelId;
use crate::shapes::ShapeKind;
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use zigzag::document::Pathfinder;
use zigzag::geom::{rotate_about, scale_about, translation};
use zigzag::i18n::tr;
use zigzag::params::Kind;
use zigzag::tr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// Object › Route Thread Along Path, Edit Thread Route, Clear Thread Route.
    RouteThread,
    /// Object › Use as Motif.
    UseAsMotif,
    EditRoute,
    ClearRoute,
    New,
    Open,
    /// File › Open Recent: the file at this place in the list (see
    /// `recent.rs`), and Clear Menu at its foot.
    OpenRecent(usize),
    ClearRecent,
    /// File › Close: the tab in front (asks first if it has unsaved changes).
    CloseTab,
    NextTab,
    PreviousTab,
    Place,
    ImportReference,
    Save,
    SaveAs,
    Export(&'static str),
    /// File › Print Worksheet: the worksheet opened in the browser, which
    /// prints it or saves it as a PDF.
    PrintWorksheet,
    /// File › Share…: a page for the design at zigzag.diy.
    Share,
    /// File › Open from Cloud…: your designs kept online, in your zigzag.diy account.
    OpenFromCloud,
    /// File › Save to Cloud: the design in front, into it.
    SaveToCloud,
    SendToMachine,
    Undo,
    Redo,
    Copy,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    Deselect,
    Kind(Kind),
    FlipH,
    FlipV,
    RotateLeft,
    RotateRight,
    CenterInHoop,
    FitToHoop,
    BringToFront,
    BringForward,
    SendBackward,
    SendToBack,
    /// Object › Group / Ungroup: a group made of the selection, or the
    /// selection taken out of its group.
    Group,
    Ungroup,
    GroupColors,
    AddText,
    Tool(Tool),
    ToggleGrid,
    ToggleSmartGuides,
    /// Show lengths in this unit (View › Units).
    Units(crate::units::Unit),
    /// The contextual task bar under the selection.
    ToggleTaskBar,
    /// Collapse the right dock to icons (or expand it).
    IconicPanels,
    /// Put every panel back where it started.
    ResetPanels,
    /// Show the prompt bar and put the cursor in it.
    AskAgent,
    /// Open the issues list (in the status bar).
    ShowIssues,
    TransformAgain,
    /// Object › Rotate…: the Rotate tool's window, for an exact angle.
    RotateDialog,
    Pathfinder(zigzag::document::Pathfinder),
    /// Object › Pathfinder › Repeat: the last Pathfinder operation again.
    RepeatPathfinder,
    OffsetPath,
    OutlineStroke,
    /// Object › Path › Add Outline: a stroke along a filled shape's edge,
    /// an object of its own to sew.
    AddOutline,
    /// Object › Path › Remove Outline: a shape's outline, taken off.
    RemoveOutline,
    /// Object › Break into Columns: a satin shape as the columns it's sewn
    /// as, two-rail satins of their own to adjust.
    BreakIntoColumns,
    /// Object › Path › Release Compound Path: one object per separate shape.
    ReleaseCompound,
    SimplifyPath,
    /// Object › Simplify Design…: fewer threads, small details and trims.
    SimplifyDesign,
    RoundCorners,
    /// Edit › Copy / Paste Stitch Settings (Ink/Stitch's Duplicate Params).
    CopySettings,
    PasteSettings,
    /// Edit › Select Same Stitch Type.
    SelectSameKind,
    /// Object › Path › Reverse Direction: sew the selection's paths the
    /// other way (a satin from its other end).
    ReversePath,
    /// Object › Test Swatches….
    TestSwatches,
    /// Type › Create Outlines: lettering into plain paths.
    CreateOutlines,
    /// Type › Convert to Text: outlines made from text back into text.
    ConvertToText,
    /// Type › Change Case.
    ChangeCase(zigzag::document::Case),
    /// Type › Align.
    AlignText(zigzag::document::Align),
    /// Type › Type on a Path: the selected text onto the selected path.
    TypeOnPath,
    CleanUp,
    ToggleShapes,
    ToggleStitchLines,
    TogglePoints,
    ToggleJumps,
    /// Tint where stitches pile up (View › Density Map).
    ToggleDensity,
    /// Number the objects in sewing order on the canvas.
    ToggleOrder,
    /// Draw the stitches on the GPU (off: egui's painter, as before; for
    /// comparing the two, or a GL driver that gets the shader wrong).
    /// ZigZag › Settings… (in Edit where there's no app menu).
    Settings,
    /// Object › Lock, Unlock All, Hide, Show All (Illustrator's, with
    /// its ⌘2 and ⌘3): what's locked can't be selected on the canvas;
    /// what's hidden isn't shown or sewn.
    Lock,
    UnlockAll,
    Hide,
    ShowAll,
    /// ZigZag › Check for Updates… (in Help where there's no app menu).
    CheckForUpdates,
    /// Help › Report an Issue…: a new issue on GitHub, in the browser.
    ReportIssue,
    /// Help › Contact Support…: a message to ZigZag's people, by way of
    /// zigzag.diy (see `support.rs`).
    ContactSupport,
    /// Help › Getting Started: the beginner's guide on zigzag.diy.
    GettingStarted,
    /// Help › What's New in ZigZag: this version's changes.
    WhatsNew,
    /// Help › Tools Glossary: every tool and stitch type, on zigzag.diy.
    ToolsGlossary,
    /// Help › ZigZag on GitHub: its page there, in the browser.
    GitHub,
    /// Help › Show Crash Logs: the folder they're kept in.
    CrashLogs,
    /// About ZigZag (the app menu's on a Mac, Help's elsewhere).
    About,
    /// Quit ZigZag (the app menu's on a Mac, File's elsewhere): asks
    /// about unsaved changes first.
    Quit,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    PlayPause,
    /// View › Previous Stop / Next Stop: the stitch-out's needle to
    /// where a stop begins or ends.
    PrevStop,
    NextStop,
    Panel(PanelId),
    ToggleLeftDock,
    ToggleRightDock,
}

/// A keyboard shortcut. `cmd` is ⌘ on macOS and Ctrl elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sc {
    pub key: Key,
    pub cmd: bool,
    pub shift: bool,
}

const fn cmd(key: Key) -> Option<Sc> {
    Some(Sc {
        key,
        cmd: true,
        shift: false,
    })
}
const fn cmd_shift(key: Key) -> Option<Sc> {
    Some(Sc {
        key,
        cmd: true,
        shift: true,
    })
}
const fn shift(key: Key) -> Option<Sc> {
    Some(Sc {
        key,
        cmd: false,
        shift: true,
    })
}
const fn plain(key: Key) -> Option<Sc> {
    Some(Sc {
        key,
        cmd: false,
        shift: false,
    })
}

impl Sc {
    pub fn egui(&self) -> KeyboardShortcut {
        let mut m = Modifiers::NONE;
        if self.cmd {
            m |= Modifiers::COMMAND;
        }
        if self.shift {
            m |= Modifiers::SHIFT;
        }
        KeyboardShortcut::new(m, self.key)
    }
}

pub enum Entry {
    Item(Action, &'static str, Option<Sc>),
    Sep,
    Sub(&'static str, Vec<Entry>),
    /// File › Open Recent: a submenu of the files in `Studio::recent`,
    /// filled in when it's shown (its labels aren't known here).
    Recent,
}

/// The Open Recent submenu's title, and the item that empties it.
pub const RECENT_TITLE: &str = "Open Recent";
pub const CLEAR_RECENT: &str = "Clear Menu";

use Entry::{Item, Sep, Sub};
use Entry::Recent as RecentMenu;

pub fn menus() -> Vec<(&'static str, Vec<Entry>)> {
    let mut export: Vec<Entry> = zigzag::formats::MACHINE_FORMATS
        .iter()
        .map(|&(ext, label)| Item(Action::Export(ext), label, None))
        .collect();
    export.push(Sep);
    export.push(Item(
        Action::Export("html"),
        "Production Worksheet (HTML)…",
        None,
    ));
    let kinds = vec![
        Item(Action::Kind(Kind::Fill), "Fill", plain(Key::F)),
        Item(Action::Kind(Kind::Satin), "Satin", plain(Key::S)),
        Item(Action::Kind(Kind::Run), "Run", plain(Key::R)),
        Item(Action::Kind(Kind::Contour), "Contour Fill", plain(Key::C)),
        Item(Action::Kind(Kind::Blanket), "Blanket", None),
        Item(Action::Kind(Kind::Applique), "Appliqué", None),
        Item(Action::Kind(Kind::Meander), "Meander Fill", None),
        Item(Action::Kind(Kind::Ripple), "Ripple Fill", None),
        Item(Action::Kind(Kind::Cross), "Cross-Stitch", None),
        Item(Action::Kind(Kind::Tartan), "Tartan", None),
        Item(Action::Kind(Kind::Motif), "Motif Fill", None),
        Item(Action::Kind(Kind::Manual), "Manual Stitches", None),
        Sep,
        Item(Action::Kind(Kind::Skip), "Don't Stitch", plain(Key::X)),
    ];
    let mut all = vec![
        (
            "File",
            vec![
                Item(Action::New, "New", cmd(Key::N)),
                Item(Action::Open, "Open…", cmd(Key::O)),
                RecentMenu,
                Item(Action::Place, "Place…", cmd_shift(Key::P)),
                Item(Action::ImportReference, "Import Reference Image…", None),
                Sep,
                Item(Action::CloseTab, "Close", cmd(Key::W)),
                Item(Action::Save, "Save", cmd(Key::S)),
                Item(Action::SaveAs, "Save As…", cmd_shift(Key::S)),
                Sep,
                Item(Action::OpenFromCloud, "Open from Cloud…", None),
                Item(Action::SaveToCloud, "Save to Cloud", None),
                Item(Action::Share, "Share…", None),
                Sub("Export", export),
                Item(Action::PrintWorksheet, "Print Worksheet…", cmd(Key::P)),
                Item(Action::SendToMachine, "Send to Machine…", None),
            ]
            .into_iter()
            // (On a Mac, Quit is in the ZigZag menu: see `native_menu`.)
            .chain(if cfg!(target_os = "macos") {
                vec![]
            } else {
                vec![Sep, QUIT_ITEM]
            })
            .collect(),
        ),
        (
            "Edit",
            vec![
                Item(Action::Undo, "Undo", cmd(Key::Z)),
                Item(Action::Redo, "Redo", cmd_shift(Key::Z)),
                Sep,
                Item(Action::Copy, "Copy", cmd(Key::C)),
                Item(Action::Paste, "Paste", cmd(Key::V)),
                Item(Action::Duplicate, "Duplicate", None),
                Item(Action::Delete, "Delete", plain(Key::Backspace)),
                Sep,
                Item(Action::CopySettings, "Copy Stitch Settings", None),
                Item(Action::PasteSettings, "Paste Stitch Settings", None),
                Sep,
                Item(Action::SelectAll, "Select All", cmd(Key::A)),
                Item(Action::Deselect, "Deselect All", cmd_shift(Key::A)),
                Item(Action::SelectSameKind, "Select Same Stitch Type", None),
            ]
            .into_iter()
            // (On a Mac, Settings is in the ZigZag menu: see `native_menu`.)
            .chain(if cfg!(target_os = "macos") {
                vec![]
            } else {
                vec![Sep, SETTINGS_ITEM]
            })
            .collect(),
        ),
        (
            "Object",
            vec![
                Sub("Stitch Type", kinds),
                Sep,
                Item(Action::TransformAgain, "Transform Again", cmd(Key::D)),
                // (R alone is the Run stitch.)
                Item(Action::Tool(Tool::Rotate), "Rotate Tool", shift(Key::R)),
                Item(Action::RotateDialog, "Rotate…", None),
                Item(Action::FlipH, "Flip Horizontal", None),
                Item(Action::FlipV, "Flip Vertical", None),
                Item(Action::RotateLeft, "Rotate Left 90°", None),
                Item(Action::RotateRight, "Rotate Right 90°", None),
                Item(Action::CenterInHoop, "Center in Hoop", None),
                Item(Action::FitToHoop, "Fit to Hoop", None),
                Sep,
                Item(Action::Lock, "Lock", cmd(Key::Num2)),
                Item(Action::UnlockAll, "Unlock All", None),
                Item(Action::Hide, "Hide", cmd(Key::Num3)),
                Item(Action::ShowAll, "Show All", None),
                Sep,
                Item(Action::BreakIntoColumns, "Break into Columns", None),
                Item(Action::UseAsMotif, "Use as Motif", None),
                Sub(
                    "Path",
                    vec![
                        Item(Action::OffsetPath, "Offset Path…", None),
                        Item(Action::AddOutline, "Add Outline", None),
                        Item(Action::RemoveOutline, "Remove Outline", None),
                        Item(Action::OutlineStroke, "Outline Stroke", None),
                        Item(Action::ReleaseCompound, "Release Compound Path", None),
                        Item(Action::SimplifyPath, "Simplify…", None),
                        Item(Action::RoundCorners, "Round Corners…", None),
                        Item(Action::ReversePath, "Reverse Direction", None),
                        Sep,
                        Item(Action::CleanUp, "Clean Up…", None),
                    ],
                ),
                Sub(
                    "Pathfinder",
                    Pathfinder::SHAPE_MODES
                        .iter()
                        .map(|&op| Item(Action::Pathfinder(op), op.label(), None))
                        .chain([Sep])
                        .chain(
                            Pathfinder::PATHFINDERS
                                .iter()
                                .map(|&op| Item(Action::Pathfinder(op), op.label(), None)),
                        )
                        .chain([
                            Sep,
                            Item(
                                Action::RepeatPathfinder,
                                "Repeat Pathfinder",
                                cmd(Key::Num4),
                            ),
                        ])
                        .collect(),
                ),
                Sep,
                Item(Action::Group, "Group", cmd(Key::G)),
                Item(Action::Ungroup, "Ungroup", cmd_shift(Key::G)),
                Sep,
                Sub(
                    "Sewing Order",
                    vec![
                        Item(
                            Action::BringToFront,
                            "Sew Last (on Top)",
                            cmd_shift(Key::CloseBracket),
                        ),
                        Item(Action::BringForward, "Sew Later", cmd(Key::CloseBracket)),
                        Item(Action::SendBackward, "Sew Earlier", cmd(Key::OpenBracket)),
                        Item(Action::SendToBack, "Sew First", cmd_shift(Key::OpenBracket)),
                        Sep,
                        Item(Action::GroupColors, "Group Colors", None),
                    ],
                ),
                Sub(
                    "Thread Route",
                    vec![
                        Item(Action::RouteThread, "Route Thread Along Path", None),
                        Item(Action::EditRoute, "Edit Thread Route as Path", None),
                        Item(Action::ClearRoute, "Clear Thread Route", None),
                    ],
                ),
                Item(Action::SimplifyDesign, "Simplify Design…", None),
                Sep,
                Item(Action::TestSwatches, "Test Swatches…", None),
            ],
        ),
        (
            "Type",
            vec![
                Item(Action::AddText, "Add Text…", None),
                Item(Action::TypeOnPath, "Type on a Path", None),
                Sep,
                Sub(
                    "Change Case",
                    vec![
                        Item(
                            Action::ChangeCase(zigzag::document::Case::Upper),
                            "UPPERCASE",
                            None,
                        ),
                        Item(
                            Action::ChangeCase(zigzag::document::Case::Lower),
                            "lowercase",
                            None,
                        ),
                        Item(
                            Action::ChangeCase(zigzag::document::Case::Title),
                            "Title Case",
                            None,
                        ),
                        Item(
                            Action::ChangeCase(zigzag::document::Case::AsTyped),
                            "As Typed",
                            None,
                        ),
                    ],
                ),
                Sub(
                    "Align",
                    vec![
                        Item(
                            Action::AlignText(zigzag::document::Align::Left),
                            "Left",
                            None,
                        ),
                        Item(
                            Action::AlignText(zigzag::document::Align::Center),
                            "Center",
                            None,
                        ),
                        Item(
                            Action::AlignText(zigzag::document::Align::Right),
                            "Right",
                            None,
                        ),
                    ],
                ),
                Sep,
                Item(Action::CreateOutlines, "Create Outlines", cmd_shift(Key::O)),
                Item(Action::ConvertToText, "Convert to Text", None),
            ],
        ),
        (
            "View",
            vec![
                Item(Action::ZoomIn, "Zoom In", cmd(Key::Equals)),
                Item(Action::ZoomOut, "Zoom Out", cmd(Key::Minus)),
                Item(Action::ZoomFit, "Zoom to Fit", cmd(Key::Num0)),
                Sep,
                Item(Action::ToggleShapes, "Shapes", None),
                Item(Action::ToggleStitchLines, "Stitch Lines", cmd(Key::Y)),
                Item(Action::ToggleGrid, "Grid", cmd(Key::Quote)),
                Item(Action::ToggleSmartGuides, "Smart Guides", cmd(Key::U)),
                Sub(
                    "Units",
                    crate::units::Unit::ALL
                        .iter()
                        .map(|&u| Item(Action::Units(u), u.label(), None))
                        .collect(),
                ),
                Item(Action::ToggleTaskBar, "Contextual Task Bar", None),
                Item(Action::TogglePoints, "Needle Points", None),
                Item(Action::ToggleJumps, "Jump Stitches", None),
                Item(Action::ToggleDensity, "Density Map", None),
                Item(Action::ToggleOrder, "Sewing Order", None),
                Sep,
                Item(Action::PlayPause, "Play Stitch-Out", plain(Key::Space)),
                Item(Action::PrevStop, "Previous Stop", plain(Key::Comma)),
                Item(Action::NextStop, "Next Stop", plain(Key::Period)),
            ],
        ),
        (
            "Window",
            vec![
                Item(Action::ToggleLeftDock, "Left Dock", None),
                Item(Action::ToggleRightDock, "Panels", None),
                Item(Action::IconicPanels, "Collapse Panels to Icons", None),
                Item(Action::ResetPanels, "Reset Panels", None),
                Item(Action::AskAgent, "Ask Agent…", cmd(Key::K)),
                Sep,
                // (Also ⌃Tab and ⌃⇧Tab.)
                Item(Action::NextTab, "Next Document", None),
                Item(Action::PreviousTab, "Previous Document", None),
                Sep,
                Item(Action::Panel(PanelId::Objects), "Layers", None),
                Item(Action::Panel(PanelId::Sequence), "Sequence", None),
                Item(Action::ShowIssues, "Issues", None),
                Item(Action::Panel(PanelId::Stitch), "Stitch", None),
                Item(Action::Panel(PanelId::Transform), "Transform", None),
                Item(Action::Panel(PanelId::Lettering), "Lettering", None),
                Item(Action::Panel(PanelId::Threads), "Threads", None),
                Item(Action::Panel(PanelId::Document), "Document", None),
                Item(Action::Panel(PanelId::Agent), "Agent", None),
            ],
        ),
        (
            "Help",
            // (On a Mac, Check for Updates is in the ZigZag menu: see
            // `native_menu`.)
            {
                let mut help = if cfg!(target_os = "macos") {
                    Vec::new()
                } else {
                    vec![UPDATES_ITEM, Sep]
                };
                help.extend([
                    Item(Action::WhatsNew, "What's New in ZigZag", None),
                    Item(Action::GettingStarted, "Getting Started", None),
                    Item(Action::ToolsGlossary, "Tools Glossary", None),
                    Sep,
                    Item(Action::GitHub, "ZigZag on GitHub", None),
                    Item(Action::ReportIssue, "Report an Issue…", None),
                    Item(Action::ContactSupport, "Contact Support…", None),
                    Item(Action::CrashLogs, "Show Crash Logs", None),
                ]);
                // (On a Mac, About is in the ZigZag menu too.)
                if !cfg!(target_os = "macos") {
                    help.extend([Sep, ABOUT_ITEM]);
                }
                help
            },
        ),
    ];
    // Only what this kind of device has.
    for (_, entries) in &mut all {
        keep_only(entries, offered);
    }
    all
}

/// Whether a command is one of the AI features' (see `ai`).
pub fn of_ai(a: Action) -> bool {
    matches!(a, Action::AskAgent | Action::Panel(PanelId::Agent))
}

/// Take out of a menu the commands `keep` says no to, and any rule left
/// with nothing on one side of it.
fn keep_only(entries: &mut Vec<Entry>, keep: impl Fn(Action) -> bool) {
    entries.retain(|e| !matches!(e, Item(a, ..) if !keep(*a)));
    entries.dedup_by(|b, a| matches!((a, b), (Sep, Sep)));
    while matches!(entries.first(), Some(Sep)) {
        entries.remove(0);
    }
    while matches!(entries.last(), Some(Sep)) {
        entries.pop();
    }
}

/// Whether a command is one this kind of device has (see `platform`):
/// the agent where agents can run, Check for Updates where ZigZag updates
/// itself, Quit and the crash logs where an app is quit.
pub fn offered(a: Action) -> bool {
    match a {
        a if of_ai(a) => crate::platform::PROGRAMS,
        Action::CheckForUpdates => crate::platform::UPDATES,
        Action::Quit | Action::CrashLogs => crate::platform::QUITS,
        _ => true,
    }
}

/// Where Help › Report an Issue… goes: a new issue on GitHub, started with
/// headings to write under and which ZigZag on what this is (the two
/// things every report gets asked for).
pub fn issue_url() -> String {
    let body = format!(
        "**What happened**\n\n\n**What you expected**\n\n\n**Steps, and the design if you can share it**\n\n\n---\nZigZag {} on {} ({})\n",
        env!("CARGO_PKG_VERSION"),
        match std::env::consts::OS {
            "macos" => "macOS",
            "windows" => "Windows",
            "linux" => "Linux",
            other => other,
        },
        std::env::consts::ARCH,
    );
    let mut url = String::from("https://github.com/simpsoka/zigzag/issues/new?body=");
    for b in body.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                url.push(b as char)
            }
            _ => url.push_str(&format!("%{b:02X}")),
        }
    }
    url
}

/// Tools, with their single-key shortcuts (handled with the rest). The
/// names are translated where they're shown, as `trc("tool", name)` (the
/// tool "Type" isn't the menu "Type").
pub const TOOLS: [(Tool, &str, Key); 12] = [
    (Tool::Select, "Select", Key::V),
    (Tool::Direct, "Direct Selection", Key::A),
    (Tool::Hand, "Hand", Key::H),
    (Tool::Pen, "Pen", Key::P),
    (Tool::Brush, "Brush", Key::B),
    (Tool::Shape, "Shape", Key::M),
    (Tool::Angle, "Fill Angle", Key::G),
    (Tool::Measure, "Measure", Key::I),
    (Tool::Text, "Type", Key::T),
    // (In groups: the tool strip shows them in their group's slot.)
    (Tool::Lasso, "Lasso", Key::Q),
    (Tool::Knife, "Knife", Key::K),
    (Tool::Eyedropper, "Eyedropper", Key::E),
];

fn walk(entries: &[Entry], out: &mut Vec<(Action, &'static str, Option<Sc>)>) {
    for e in entries {
        match e {
            Item(a, l, s) => out.push((*a, *l, *s)),
            Sub(_, v) => walk(v, out),
            Sep | RecentMenu => {}
        }
    }
}

/// Every action with its label and shortcut, flattened.
pub fn all_actions() -> Vec<(Action, &'static str, Option<Sc>)> {
    let mut out = Vec::new();
    for (_, v) in &menus() {
        walk(v, &mut out);
    }
    // (In the app menu on a Mac, not in the menus above.)
    if cfg!(target_os = "macos") {
        walk(
            &[ABOUT_ITEM, UPDATES_ITEM, SETTINGS_ITEM, QUIT_ITEM],
            &mut out,
        );
    }
    out
}

/// About ZigZag: the app menu's on a Mac, the foot of Help elsewhere.
pub const ABOUT_ITEM: Entry = Item(Action::About, "About ZigZag", None);

/// Check for Updates…: the app menu's on a Mac, the head of Help elsewhere.
pub const UPDATES_ITEM: Entry = Item(Action::CheckForUpdates, "Check for Updates…", None);

/// Settings…, ⌘, : the app menu's on a Mac, at the foot of Edit elsewhere.
pub const SETTINGS_ITEM: Entry = Item(Action::Settings, "Settings…", cmd(Key::Comma));

/// Quit ZigZag, ⌘Q: the app menu's on a Mac, at the foot of File elsewhere.
pub const QUIT_ITEM: Entry = Item(Action::Quit, "Quit ZigZag", cmd(Key::Q));

/// Locked, or hidden: the Layers list's two columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    Lock,
    Hide,
}

impl Studio {
    /// Lock or unlock, hide or show, the objects `of`. What's locked or
    /// hidden isn't selected any more: it can't be on the canvas.
    pub(crate) fn set_flag(&mut self, of: &[usize], flag: Flag, on: bool) {
        for &i in of {
            if let Some(s) = self.doc.shapes.get_mut(i) {
                let to = on.then_some(true);
                match flag {
                    Flag::Lock => s.params.lock = to,
                    Flag::Hide => s.params.hide = to,
                }
            }
        }
        if on {
            let keep: Vec<usize> = self
                .sel_indices()
                .into_iter()
                .filter(|&i| self.free(i))
                .collect();
            let images = std::mem::take(&mut self.layout.images);
            self.set_selection(&keep);
            self.layout.images = images;
        }
    }

    fn flag_objects(&mut self, of: &[usize], images: &[String], flag: Flag, on: bool) {
        if images.is_empty() {
            self.set_flag(of, flag, on);
            return;
        }
        let result = self.structural(|d| {
            for &i in of {
                if let Some(s) = d.shapes.get_mut(i) {
                    match flag {
                        Flag::Lock => s.params.lock = on.then_some(true),
                        Flag::Hide => s.params.hide = on.then_some(true),
                    }
                }
            }
            d.image_flag(images, flag == Flag::Lock, on)
        });
        if let Err(e) = result {
            self.status = tr!("Couldn't change it: {error}", error = e);
        } else if on {
            self.set_selection(&[]);
        }
    }

    /// Whether every one of `of` is locked (hidden).
    pub(crate) fn flagged(&self, of: &[usize], flag: Flag) -> bool {
        !of.is_empty()
            && of.iter().all(|&i| {
                self.doc.shapes.get(i).is_some_and(|s| match flag {
                    Flag::Lock => s.params.locked(),
                    Flag::Hide => s.params.hidden(),
                })
            })
    }
}

/// Precomputed document/selection snapshot shared across all menu items in one
/// menu sync or menu popup pass (eliminates repeated `sel_indices()` /
/// `subjects()` / shape scans per item).
pub struct MenuState {
    has_sel: bool,
    has_objects: bool,
    has_design: bool,
    has_locked: bool,
    has_hidden: bool,
    has_records_text: bool,
    lettering_count: usize,
    sel_len: usize,
    has_via: bool,
    subjects_len: usize,
    any_grouped: bool,
    has_removable_outline: bool,
    has_route_pair: bool,
    has_motif_pair: bool,
    has_sel_fill: bool,
    has_sel_stroke: bool,
}

impl Studio {
    pub fn menu_state(&self) -> MenuState {
        let sel = self.sel_indices();
        let has_sel = !sel.is_empty();
        let has_objects = self.has_selection();
        let has_design = !self.design.blocks.is_empty();
        let images = self.image_placements();
        let mut has_locked = images.iter().any(|i| i.locked);
        let mut has_hidden = images.iter().any(|i| i.hidden);
        let mut stroke_ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for s in &self.doc.shapes {
            has_locked |= s.params.locked();
            has_hidden |= s.params.hidden();
            if s.part == zigzag::svg::Part::Stroke
                && s.params.kind != Some(zigzag::params::Kind::Skip)
            {
                stroke_ids.insert(s.id.as_str());
            }
        }
        let mut has_records_text = false;
        let mut lettering_count = 0usize;
        let mut has_via = false;
        let mut has_sel_fill = false;
        let mut has_sel_stroke = false;
        for &i in &sel {
            let s = &self.doc.shapes[i];
            if !has_records_text && self.doc.records_text(i) {
                has_records_text = true;
            }
            if self.doc.lettering(i).is_some() {
                lettering_count += 1;
            }
            has_via |= s.params.via.is_some();
            match s.geometry {
                zigzag::svg::Geometry::Fill { .. } => has_sel_fill = true,
                zigzag::svg::Geometry::Stroke { .. } => has_sel_stroke = true,
            }
        }
        let subjects = if has_sel { self.subjects() } else { Vec::new() };
        let has_removable_outline = subjects
            .iter()
            .any(|&i| self.takes_outline(i) && stroke_ids.contains(self.doc.shapes[i].id.as_str()));
        let any_grouped = has_sel && self.any_grouped(&sel);
        let has_route_pair = sel.len() == 2 && self.route_pair().is_some();
        let has_motif_pair = sel.len() >= 2 && self.motif_pair().is_some();
        MenuState {
            has_sel,
            has_objects,
            has_design,
            has_locked,
            has_hidden,
            has_records_text,
            lettering_count,
            sel_len: sel.len(),
            has_via,
            subjects_len: subjects.len(),
            any_grouped,
            has_removable_outline,
            has_route_pair,
            has_motif_pair,
            has_sel_fill,
            has_sel_stroke,
        }
    }

    pub fn action_enabled_with(&self, a: Action, ms: &MenuState) -> bool {
        if of_ai(a) && !self.ai() {
            return false;
        }
        let has_sel = ms.has_sel;
        let has_objects = ms.has_objects;
        let has_design = ms.has_design;
        match a {
            Action::ImportReference => !self.images.import_busy(),
            Action::Lock | Action::Hide => has_objects,
            Action::UnlockAll => ms.has_locked,
            Action::ShowAll => ms.has_hidden,
            Action::OpenRecent(i) => i < self.recent.files().len(),
            Action::ClearRecent => !self.recent.files().is_empty(),
            Action::Undo => !self.undo.is_empty(),
            Action::Redo => !self.redo.is_empty(),
            Action::Copy | Action::Duplicate => has_sel,
            Action::Delete | Action::Deselect => has_objects,
            Action::CopySettings
            | Action::SelectSameKind
            | Action::ReversePath
            | Action::TestSwatches => has_sel,
            Action::PasteSettings => has_sel && self.layout.settings_clip.is_some(),
            Action::ConvertToText => ms.has_records_text,
            Action::CreateOutlines | Action::ChangeCase(_) | Action::AlignText(_) => {
                ms.lettering_count > 0
            }
            Action::TypeOnPath => ms.sel_len == 2 && ms.lettering_count == 1,
            Action::RouteThread => ms.has_route_pair,
            Action::UseAsMotif => ms.has_motif_pair,
            Action::EditRoute | Action::ClearRoute => ms.has_via,
            Action::Paste => !self.layout.clipboard.is_empty(),
            Action::SelectAll => !self.doc.shapes.is_empty() || !self.image_placements().is_empty(),
            Action::FitToHoop => has_objects || !self.doc.shapes.is_empty(),
            Action::GroupColors | Action::CleanUp | Action::SimplifyDesign => {
                !self.doc.shapes.is_empty()
            }
            Action::Export(_) | Action::PrintWorksheet | Action::PlayPause => has_design,
            Action::PrevStop => has_design && self.player != Some(0),
            Action::NextStop => has_design && self.player.is_some(),
            Action::Share | Action::SaveToCloud => !self.doc.shapes.is_empty(),
            // (Only for a machine ZigZag sends to.)
            Action::SendToMachine => has_design && self.sends_direct(),
            Action::FlipH
            | Action::FlipV
            | Action::RotateLeft
            | Action::RotateRight
            | Action::CenterInHoop
            | Action::TransformAgain
            | Action::RotateDialog => has_objects,
            Action::OffsetPath
            | Action::OutlineStroke
            | Action::AddOutline
            | Action::BreakIntoColumns
            | Action::ReleaseCompound
            | Action::SimplifyPath
            | Action::RoundCorners
            | Action::BringToFront
            | Action::BringForward
            | Action::SendBackward
            | Action::SendToBack => has_sel,
            Action::Pathfinder(op) => ms.subjects_len >= op.min_objects(),
            Action::RepeatPathfinder => self
                .layout
                .last_pathfinder
                .is_some_and(|op| ms.subjects_len >= op.min_objects()),
            // (A shape and its own outline are one thing: not a group.)
            Action::Group => ms.subjects_len >= 2,
            Action::Ungroup => ms.any_grouped,
            Action::RemoveOutline => ms.has_removable_outline,
            Action::NextTab | Action::PreviousTab => self.tab_count() > 1,
            Action::Kind(k) => {
                ms.has_sel_fill
                    || (ms.has_sel_stroke
                        && matches!(
                            k,
                            Kind::Satin | Kind::Run | Kind::Blanket | Kind::Manual | Kind::Skip
                        ))
            }
            _ => true,
        }
    }

    pub fn action_enabled(&self, a: Action) -> bool {
        if of_ai(a) && !self.ai() {
            return false;
        }
        let has_sel = !self.sel_indices().is_empty();
        let has_objects = self.has_selection();
        let has_design = !self.design.blocks.is_empty();
        match a {
            Action::ImportReference => !self.images.import_busy(),
            Action::Lock | Action::Hide => has_objects,
            Action::UnlockAll => {
                self.doc.shapes.iter().any(|s| s.params.locked())
                    || self.image_placements().iter().any(|i| i.locked)
            }
            Action::ShowAll => {
                self.doc.shapes.iter().any(|s| s.params.hidden())
                    || self.image_placements().iter().any(|i| i.hidden)
            }
            Action::OpenRecent(i) => i < self.recent.files().len(),
            Action::ClearRecent => !self.recent.files().is_empty(),
            Action::Undo => !self.undo.is_empty(),
            Action::Redo => !self.redo.is_empty(),
            Action::Copy | Action::Duplicate => has_sel,
            Action::Delete | Action::Deselect => has_objects,
            Action::CopySettings
            | Action::SelectSameKind
            | Action::ReversePath
            | Action::TestSwatches => has_sel,
            Action::PasteSettings => has_sel && self.layout.settings_clip.is_some(),
            Action::ConvertToText => self.sel_indices().iter().any(|&i| self.doc.records_text(i)),
            Action::CreateOutlines | Action::ChangeCase(_) | Action::AlignText(_) => self
                .sel_indices()
                .iter()
                .any(|&i| self.doc.lettering(i).is_some()),
            Action::TypeOnPath => {
                let sel = self.sel_indices();
                sel.len() == 2
                    && sel
                        .iter()
                        .filter(|&&i| self.doc.lettering(i).is_some())
                        .count()
                        == 1
            }
            Action::RouteThread => self.route_pair().is_some(),
            Action::UseAsMotif => self.motif_pair().is_some(),
            Action::EditRoute | Action::ClearRoute => self
                .sel_indices()
                .iter()
                .any(|&i| self.doc.shapes[i].params.via.is_some()),
            Action::Paste => !self.layout.clipboard.is_empty(),
            Action::SelectAll => !self.doc.shapes.is_empty() || !self.image_placements().is_empty(),
            Action::FitToHoop => has_objects || !self.doc.shapes.is_empty(),
            Action::GroupColors | Action::CleanUp | Action::SimplifyDesign => {
                !self.doc.shapes.is_empty()
            }
            Action::Export(_) | Action::PrintWorksheet | Action::PlayPause => has_design,
            Action::PrevStop => has_design && self.player != Some(0),
            Action::NextStop => has_design && self.player.is_some(),
            Action::Share | Action::SaveToCloud => !self.doc.shapes.is_empty(),
            // (Only for a machine ZigZag sends to.)
            Action::SendToMachine => has_design && self.sends_direct(),
            Action::FlipH
            | Action::FlipV
            | Action::RotateLeft
            | Action::RotateRight
            | Action::CenterInHoop
            | Action::TransformAgain
            | Action::RotateDialog => has_objects,
            Action::OffsetPath
            | Action::OutlineStroke
            | Action::AddOutline
            | Action::BreakIntoColumns
            | Action::ReleaseCompound
            | Action::SimplifyPath
            | Action::RoundCorners
            | Action::BringToFront
            | Action::BringForward
            | Action::SendBackward
            | Action::SendToBack => has_sel,
            Action::Pathfinder(op) => self.pathfinder_ready(op),
            Action::RepeatPathfinder => self
                .layout
                .last_pathfinder
                .is_some_and(|op| self.pathfinder_ready(op)),
            // (A shape and its own outline are one thing: not a group.)
            Action::Group => self.subjects().len() >= 2,
            Action::Ungroup => has_sel && self.any_grouped(&self.sel_indices()),
            Action::RemoveOutline => {
                let subjects = self.subjects();
                if subjects.is_empty() {
                    false
                } else {
                    let stroke_ids: std::collections::HashSet<&str> = self
                        .doc
                        .shapes
                        .iter()
                        .filter(|o| {
                            o.part == zigzag::svg::Part::Stroke
                                && o.params.kind != Some(zigzag::params::Kind::Skip)
                        })
                        .map(|o| o.id.as_str())
                        .collect();
                    subjects
                        .iter()
                        .any(|&i| self.takes_outline(i) && stroke_ids.contains(self.doc.shapes[i].id.as_str()))
                }
            }
            Action::NextTab | Action::PreviousTab => self.tab_count() > 1,
            Action::Kind(k) => self
                .sel_indices()
                .iter()
                .any(|&i| crate::widgets::allowed_kinds(&self.doc.shapes[i]).contains(&k)),
            _ => true,
        }
    }

    pub fn action_checked(&self, a: Action) -> Option<bool> {
        Some(match a {
            Action::ToggleGrid => self.view_tools.grid,
            Action::ToggleSmartGuides => self.prefs.smart_guides,
            Action::Units(u) => self.dock.units == u,
            Action::ChangeCase(c) => {
                let i = self.sel_index()?;
                self.doc.lettering(i)?.case == c
            }
            Action::AlignText(a) => {
                let i = self.sel_index()?;
                self.doc.lettering(i)?.align == a
            }
            Action::ToggleTaskBar => self.dock.task_bar,
            Action::IconicPanels => self.dock.iconic[1],
            Action::ToggleShapes => {
                self.view_tools.stitch_view == crate::canvas::StitchView::Shapes
            }
            Action::ToggleStitchLines => {
                self.view_tools.stitch_view == crate::canvas::StitchView::Lines
            }
            Action::TogglePoints => self.view_tools.points,
            Action::ToggleJumps => self.prefs.show_jumps,
            Action::ToggleDensity => self.view_tools.density,
            Action::ToggleOrder => self.view_tools.order_labels,
            Action::Panel(p) => self.dock.visible(p),
            Action::ToggleLeftDock => self.dock.left,
            Action::ToggleRightDock => self.dock.right,
            Action::Tool(t) => self.tool == t,
            Action::Kind(k) => self
                .sel_index()
                .is_some_and(|i| self.doc.shapes[i].params.kind.unwrap_or(Kind::Fill) == k),
            _ => return None,
        })
    }

    pub fn run_action(&mut self, a: Action) {
        if a == Action::ImportReference && self.reject_busy_reference_import() {
            return;
        }
        // An Open / Save panel is up (a sheet, on macOS, which leaves the
        // menu bar live): the window waits for it.
        if self.file_dialog_open() || !self.action_enabled(a) {
            return;
        }
        let c = self.selection_bounds().center();
        match a {
            Action::New => {
                self.new_tab();
                self.status = tr("New document.").into();
            }
            Action::CloseTab => {
                // The last, empty tab: ⌘W closes the window, as on macOS.
                if self.tab_count() == 1 && self.tab_is_blank() {
                    if let Some(ctx) = &self.egui_ctx {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else {
                    self.close_tab(self.active_tab());
                }
            }
            Action::NextTab => {
                let n = self.tab_count();
                self.tabs.pending = Some(crate::tabs::TabOp::Switch((self.active_tab() + 1) % n));
            }
            Action::PreviousTab => {
                let n = self.tab_count();
                self.tabs.pending =
                    Some(crate::tabs::TabOp::Switch((self.active_tab() + n - 1) % n));
            }
            Action::Open => {
                let mut exts = vec!["svg"];
                exts.extend(zigzag::formats::READABLE_FORMATS);
                exts.extend(zigzag::trace::IMAGE_FORMATS);
                let req = crate::file_dialog::Request::open()
                    .filter(tr("Designs"), &exts)
                    .filter(tr("SVG artwork"), &["svg"])
                    .filter(tr("Images to trace"), &zigzag::trace::IMAGE_FORMATS)
                    .filter(tr("Machine files"), &zigzag::formats::READABLE_FORMATS);
                self.file_dialog(req, crate::file_dialog::Then::Open);
            }
            Action::OpenRecent(i) => {
                let Some(path) = self.recent.files().get(i).cloned() else {
                    return;
                };
                if path.exists() {
                    self.load(&path);
                } else {
                    // Moved or deleted since: not offered again.
                    self.recent.forget(&path);
                    self.status = tr!("{file} isn't there any more.", file = path.display());
                }
            }
            Action::ClearRecent => self.recent.clear(),
            Action::Place => {
                let mut exts = vec!["svg"];
                exts.extend(zigzag::trace::IMAGE_FORMATS);
                let mut all = exts.clone();
                all.extend(zigzag::formats::READABLE_FORMATS);
                let req = crate::file_dialog::Request::open()
                    .filter(tr("Artwork and machine files"), &all)
                    .filter(tr("Artwork"), &exts)
                    .filter(tr("Machine files"), &zigzag::formats::READABLE_FORMATS);
                self.file_dialog(req, crate::file_dialog::Then::Place);
            }
            Action::ImportReference => {
                let req = crate::file_dialog::Request::open()
                    .filter(tr("Image"), &zigzag::trace::IMAGE_FORMATS);
                self.file_dialog(req, crate::file_dialog::Then::ImportReference);
            }
            Action::Save => {
                if self.doc.path.is_some() {
                    self.save(None);
                } else {
                    self.save_as_dialog()
                }
            }
            Action::SaveAs => self.save_as_dialog(),
            Action::Export(ext) => self.export_dialog(ext),
            Action::PrintWorksheet => self.print_worksheet(),
            Action::Share => self.open_share(),
            Action::OpenFromCloud => self.open_library(),
            Action::SaveToCloud => self.save_to_library(),
            Action::SendToMachine => self.send_action(),
            Action::Undo => self.pending_history = Some(History::Undo),
            Action::Redo => self.pending_history = Some(History::Redo),
            Action::Copy => self.copy_selected(),
            Action::Paste => self.paste(),
            Action::Duplicate => self.duplicate_selected(),
            Action::Delete => self.delete_selection(),
            Action::SelectAll => {
                // Inside a group, Select All means everything in it.
                // (Not what's locked or hidden.)
                let idx: Vec<usize> = (0..self.doc.shapes.len())
                    .filter(|&i| self.in_scope(i) && self.free(i))
                    .collect();
                self.set_selection(&idx);
                self.layout.images = self
                    .image_placements()
                    .into_iter()
                    .filter(|i| !i.hidden && !i.locked)
                    .map(|i| i.id)
                    .collect();
            }
            Action::Deselect => self.set_selection(&[]),
            Action::Kind(k) => self.set_kind_selected(k),
            Action::FlipH => {
                self.transform_selected(scale_about(c, -1.0, 1.0), "Flipped");
            }
            Action::FlipV => {
                self.transform_selected(scale_about(c, 1.0, -1.0), "Flipped");
            }
            Action::RotateLeft => {
                self.transform_selected(rotate_about(c, -90.0), "Rotated");
            }
            Action::RotateRight => {
                self.transform_selected(rotate_about(c, 90.0), "Rotated");
            }
            Action::FitToHoop => {
                self.fit_to_hoop(false);
            }
            Action::CenterInHoop => {
                self.transform_selected(translation(zigzag::geom::P::default() - c), "Centered");
            }
            Action::Group => self.group_selected(),
            Action::Ungroup => self.ungroup_selected(),
            Action::BringToFront => self.move_selected_to(false),
            Action::SendToBack => self.move_selected_to(true),
            Action::BringForward => self.move_selected(1),
            Action::SendBackward => self.move_selected(-1),
            Action::GroupColors => self.group_colors(),
            Action::RouteThread => self.route_along_selected(),
            Action::UseAsMotif => self.use_as_motif(),
            Action::EditRoute => self.edit_route_as_path(),
            Action::ClearRoute => self.clear_routes(),
            Action::AddText => self.open_text_window(),
            Action::Tool(t) => self.set_tool(t),
            Action::ToggleGrid => self.view_tools.grid = !self.view_tools.grid,
            Action::Units(u) => self.set_units(u),
            Action::ToggleSmartGuides => {
                self.prefs.smart_guides = !self.prefs.smart_guides;
                self.prefs.save();
            }
            Action::TransformAgain => self.transform_again(),
            Action::RotateDialog => self.open_rotate_dialog(None),
            Action::ToggleTaskBar => self.dock.task_bar = !self.dock.task_bar,
            Action::IconicPanels => {
                self.dock.iconic[1] = !self.dock.iconic[1];
                self.dock_ui.flyout = None;
            }
            Action::ResetPanels => {
                self.dock.reset_layout();
                self.dock_ui.flyout = None;
                self.dock_ui.reset_widths = true;
            }
            Action::AskAgent => self.ask_agent(),
            Action::ShowIssues => self.open_issues = true,
            Action::Pathfinder(op) => self.pathfinder_selected(op),
            Action::RepeatPathfinder => {
                if let Some(op) = self.layout.last_pathfinder {
                    self.pathfinder_selected(op);
                }
            }
            Action::OffsetPath => self.layout.offset_dialog = Some(1.0),
            Action::OutlineStroke => self.outline_stroke_selected(),
            Action::AddOutline => self.add_outline_selected(),
            Action::BreakIntoColumns => self.break_into_columns_selected(),
            Action::RemoveOutline => self.remove_outline_selected(),
            Action::ReleaseCompound => self.release_compound_selected(),
            Action::SimplifyPath => self.open_simplify_dialog(),
            Action::CleanUp => self.open_cleanup_dialog(),
            Action::SimplifyDesign => self.open_design_dialog(),
            Action::CopySettings => {
                if let Some(i) = self.sel_index() {
                    self.layout.settings_clip = Some(self.doc.shapes[i].params.clone());
                    self.status = tr(
                        "Stitch settings copied. Select other objects and Paste Stitch Settings.",
                    )
                    .into();
                }
            }
            Action::PasteSettings => self.paste_settings(),
            Action::SelectSameKind => self.select_same_kind(),
            Action::ReversePath => self.reverse_paths(),
            Action::TestSwatches => self.open_swatch_dialog(),
            Action::CreateOutlines => self.create_outlines(),
            Action::ConvertToText => self.convert_to_text(),
            Action::ChangeCase(c) => self.edit_selected_text(|t| t.case = c),
            Action::AlignText(a) => self.edit_selected_text(|t| t.align = a),
            Action::TypeOnPath => self.type_on_selected_path(),
            Action::RoundCorners => self.open_corner_dialog(),
            Action::ToggleStitchLines => {
                use crate::canvas::StitchView;
                // (Off: back to the view it was turned on in.)
                self.set_stitch_view(match self.view_tools.stitch_view {
                    StitchView::Lines => self.view_tools.before_lines,
                    _ => StitchView::Lines,
                });
            }
            Action::ToggleShapes => {
                use crate::canvas::StitchView;
                self.set_stitch_view(match self.view_tools.stitch_view {
                    StitchView::Shapes => StitchView::Thread,
                    _ => StitchView::Shapes,
                });
            }
            Action::TogglePoints => self.view_tools.points = !self.view_tools.points,
            Action::ToggleJumps => {
                self.prefs.show_jumps = !self.prefs.show_jumps;
                self.prefs.save();
            }
            Action::Settings => self.open_settings(self.settings_ui.section),
            Action::ReportIssue => crate::sew::open_url(&issue_url()),
            Action::ContactSupport => self.open_support(),
            Action::GettingStarted => crate::sew::open_url(crate::about::GETTING_STARTED_URL),
            Action::WhatsNew => self.updater.whats_new = true,
            Action::ToolsGlossary => crate::sew::open_url(crate::about::TOOLS_GLOSSARY_URL),
            Action::GitHub => crate::sew::open_url(crate::about::GITHUB_URL),
            Action::CrashLogs => self.show_crash_logs(),
            Action::About => self.about = true,
            Action::Quit => self.request_quit(),
            Action::Lock => {
                let sel = self.sel_indices();
                let images = self.selected_images();
                self.flag_objects(&sel, &images, Flag::Lock, true);
            }
            Action::Hide => {
                let sel = self.sel_indices();
                let images = self.selected_images();
                self.flag_objects(&sel, &images, Flag::Hide, true);
            }
            Action::UnlockAll => {
                let all: Vec<usize> = (0..self.doc.shapes.len()).collect();
                let images: Vec<_> = self.image_placements().into_iter().map(|i| i.id).collect();
                self.flag_objects(&all, &images, Flag::Lock, false);
            }
            Action::ShowAll => {
                let all: Vec<usize> = (0..self.doc.shapes.len()).collect();
                let images: Vec<_> = self.image_placements().into_iter().map(|i| i.id).collect();
                self.flag_objects(&all, &images, Flag::Hide, false);
            }
            Action::CheckForUpdates => {
                let ctx = self.egui_ctx.clone().unwrap_or_default();
                self.updater.check(&ctx, true);
            }
            Action::ToggleDensity => {
                self.view_tools.density = !self.view_tools.density;
                if self.view_tools.density {
                    let m = self.density_map();
                    let peak = format!("{:.1}", m.peak());
                    self.status = if m.heavy_cells() == 0 {
                        tr!("No heavy spots: at most {peak} stitches per mm².", peak = peak)
                    } else {
                        tr!(
                            "Yellow to red: {heavy} to {too_heavy} stitches per mm² and up (peak {peak}). Two fills on top of each other, or dense satin over fill, get there.",
                            heavy = crate::density::HEAVY,
                            too_heavy = crate::density::TOO_HEAVY,
                            peak = peak
                        )
                    };
                }
            }
            Action::ToggleOrder => self.view_tools.order_labels = !self.view_tools.order_labels,
            Action::ZoomIn => self.zoom_by(1.25),
            Action::ZoomOut => self.zoom_by(0.8),
            Action::ZoomFit => self.request_fit(),
            Action::PlayPause => self.toggle_play(),
            Action::PrevStop => self.jump_stop(false),
            Action::NextStop => self.jump_stop(true),
            Action::Panel(p) => self.dock.toggle(p),
            Action::ToggleLeftDock => self.dock.left = !self.dock.left,
            Action::ToggleRightDock => self.dock.right = !self.dock.right,
        }
    }

    pub fn set_tool(&mut self, t: Tool) {
        if t != self.tool {
            self.auto_hide_agent();
        }
        if self.tool.types() && t != self.tool {
            self.finish_typing();
        }
        // Another tool ends the path being drawn, keeping it (Illustrator).
        if self.tool == Tool::Pen && t != Tool::Pen && !self.view_tools.pen.is_empty() {
            self.finish_pen(false);
        }
        if self.tool == Tool::Curvature && t != Tool::Curvature {
            self.finish_curvature(false);
        }
        if let Some(slot) = crate::flyout::Group::of(t).and_then(|g| self.view_tools.slot(g)) {
            *slot = t;
        }
        // (The points the Lasso selected are Direct Selection's to move,
        // and the other way round.)
        let keep_points = matches!(
            (self.tool, t),
            (Tool::Lasso, Tool::Direct) | (Tool::Direct, Tool::Lasso)
        );
        self.tool = t;
        self.view_tools.pen.clear();
        if !keep_points {
            self.path_edit.selected.clear();
        }
        self.cancel_point_drag();
        self.call_off_bracket();
        self.path_edit.show_all = false;
    }

    /// Keyboard shortcuts for every action. With the macOS menu bar active,
    /// ⌘-shortcuts arrive as menu events instead and are skipped here.
    pub fn action_shortcuts(&mut self, ctx: &egui::Context) {
        // Typing with the Type tool: every key is text.
        if self.lettering.typing.is_some() {
            return;
        }
        let typing = ctx.egui_wants_keyboard_input();
        let native = self.native_menu_active();
        let mut todo = Vec::new();
        let mut shape = None;
        // Shift+C is the Anchor Point tool: taken before the plain C (Contour)
        // shortcut, which would match it too.
        if !ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::C))
        {
            self.set_tool(Tool::Anchor);
            return;
        }
        // Shift+M, Shift+B and Shift+` are the Shape Builder, the Blob Brush
        // and Curvature, as in Illustrator: taken before M and B alone.
        if !ctx.egui_wants_keyboard_input() {
            let t = ctx.input_mut(|i| {
                [
                    (Key::M, Tool::ShapeBuilder),
                    (Key::B, Tool::Blob),
                    (Key::Backtick, Tool::Curvature),
                ]
                .into_iter()
                .find(|(k, _)| i.consume_key(Modifiers::SHIFT, *k))
                .map(|(_, t)| t)
            });
            if let Some(t) = t {
                self.set_tool(t);
                return;
            }
        }
        // + (or =) and - : Add and Delete Anchor Point, as in Illustrator.
        if !ctx.egui_wants_keyboard_input() {
            let (add, del) = ctx.input_mut(|i| {
                let add = i.consume_key(Modifiers::NONE, Key::Plus)
                    || i.consume_key(Modifiers::SHIFT, Key::Plus)
                    || i.consume_key(Modifiers::NONE, Key::Equals)
                    || i.consume_key(Modifiers::SHIFT, Key::Equals);
                let del = i.consume_key(Modifiers::NONE, Key::Minus);
                (add, del)
            });
            if add {
                self.set_tool(Tool::AddAnchor);
                return;
            }
            if del {
                self.set_tool(Tool::DeleteAnchor);
                return;
            }
        }
        let mut all = all_actions();
        // ⇧ variants first: egui matches ⌘Z inside ⌘⇧Z otherwise.
        all.sort_by_key(|(_, _, s)| std::cmp::Reverse(s.is_some_and(|s| s.shift)));
        ctx.input_mut(|i| {
            for (a, _, sc) in &all {
                let Some(sc) = sc else { continue };
                // Space is handled by the canvas: hold to pan, tap to play.
                if *a == Action::PlayPause {
                    continue;
                }
                if (native && sc.cmd)
                    || (typing
                        && !matches!(
                            a,
                            Action::Save
                                | Action::SaveAs
                                | Action::Open
                                | Action::New
                                | Action::CloseTab
                        ))
                {
                    continue;
                }
                if !sc.cmd && (i.modifiers.command || i.modifiers.alt) {
                    continue;
                }
                if i.consume_shortcut(&sc.egui()) {
                    todo.push(*a);
                }
            }
            // (Copy / paste arrive as clipboard events on most platforms:
            // `layout_shortcuts` takes those. Taking them here as well
            // pasted twice.)
            if !typing {
                for (t, _, key) in TOOLS {
                    if !i.modifiers.command && i.key_pressed(key) {
                        todo.push(Action::Tool(t));
                    }
                }
                // Shape tools, as in Illustrator: M rectangle, L ellipse, \ line.
                for (k, key) in [
                    (ShapeKind::Rect, Key::M),
                    (ShapeKind::Ellipse, Key::L),
                    (ShapeKind::Line, Key::Backslash),
                ] {
                    if !i.modifiers.command && i.key_pressed(key) {
                        shape = Some(k);
                    }
                }
                if i.key_pressed(Key::Delete) && !i.modifiers.command {
                    todo.push(Action::Delete);
                }
            }
        });
        todo.dedup();
        if let Some(k) = shape {
            self.shapes.kind = k;
            todo.retain(|a| *a != Action::Tool(Tool::Shape));
            self.set_tool(Tool::Shape);
        }
        for a in todo {
            self.run_action(a);
        }
    }

    /// The menus as they are here: without the agents' commands when the
    /// AI features are off.
    pub(crate) fn menus(&self) -> Vec<(&'static str, Vec<Entry>)> {
        let mut all = menus();
        if !self.ai() {
            for (_, entries) in &mut all {
                keep_only(entries, |a| !of_ai(a));
            }
        }
        all
    }

    /// In-window menus (Linux, Windows). macOS uses the real menu bar.
    pub fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Plain menu buttons (not a MenuBar, which claims the whole row).
        ui.scope(|ui| {
            ui.visuals_mut().button_frame = false;
            ui.spacing_mut().item_spacing.x = 12.0;
            for (title, entries) in self.menus() {
                ui.menu_button(tr(title), |ui| self.menu_entries(ui, &ctx, &entries));
            }
        });
    }

    fn menu_entries(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, entries: &[Entry]) {
        let ms = self.menu_state();
        self.menu_entries_with(ui, ctx, entries, &ms);
    }

    fn menu_entries_with(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        entries: &[Entry],
        ms: &MenuState,
    ) {
        ui.set_min_width(220.0);
        // A column for check marks, only in a menu that has something to
        // check, and the same width on every row of it (submenus too), so
        // the labels line up. Not spaces: their width is the font's, and
        // a submenu's title had none.
        let checks = entries
            .iter()
            .any(|e| matches!(e, Item(a, _, _) if self.action_checked(*a).is_some()));
        let row = |checked: bool, label: &'static str| -> egui::Atoms<'static> {
            let mut atoms = egui::Atoms::default();
            if checks {
                atoms.push_right(egui::Atom::paint(
                    egui::Vec2::splat(MENU_CHECK),
                    move |ui, args| {
                        if checked {
                            crate::icons::paint(
                                ui.painter(),
                                args.rect,
                                crate::icons::Icon::Check,
                                args.fallback_text_color,
                            );
                        }
                    },
                ));
            }
            atoms.push_right(label);
            atoms
        };
        for e in entries {
            match e {
                Sep => {
                    ui.separator();
                }
                Sub(title, v) => {
                    ui.menu_button(row(false, tr(*title)), |ui| {
                        self.menu_entries_with(ui, ctx, v, ms)
                    });
                }
                RecentMenu => {
                    ui.menu_button(row(false, tr(RECENT_TITLE)), |ui| {
                        ui.set_min_width(220.0);
                        for (i, label) in self.recent.labels().into_iter().enumerate() {
                            let full = self.recent.files()[i].display().to_string();
                            if ui.button(label).on_hover_text(full).clicked() {
                                self.run_action(Action::OpenRecent(i));
                                ui.close();
                            }
                        }
                        if !self.recent.files().is_empty() {
                            ui.separator();
                        }
                        let clear = egui::Button::new(tr(CLEAR_RECENT));
                        if ui
                            .add_enabled(self.action_enabled_with(Action::ClearRecent, ms), clear)
                            .clicked()
                        {
                            self.run_action(Action::ClearRecent);
                            ui.close();
                        }
                    });
                }
                Item(a, label, sc) => {
                    // The check is drawn, not typed: the fallback UI fonts
                    // (Arial on Windows) have no ✓ and show a box instead.
                    let checked = self.action_checked(*a).unwrap_or(false);
                    let mut b = egui::Button::new(row(checked, tr(*label)));
                    if let Some(sc) = sc {
                        b = b.shortcut_text(ctx.format_shortcut(&sc.egui()));
                    }
                    let resp = ui.add_enabled(self.action_enabled_with(*a, ms), b);
                    if resp.clicked() {
                        self.run_action(*a);
                        ui.close();
                    }
                }
            }
        }
    }

    pub fn zoom_by(&mut self, f: f32) {
        let rect = self.canvas_rect;
        if rect.width() > 0.0 {
            self.view.zoom_at(rect, rect.center(), f);
        }
    }

    pub fn native_menu_active(&self) -> bool {
        self.native_menu.is_some()
    }
}

/// The width of the check-mark column in an in-window menu.
const MENU_CHECK: f32 = 12.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_without_some_commands_has_no_stray_rules() {
        // As on a device with no agents, no Quit and its own updates.
        let gone = |a: Action| {
            matches!(
                a,
                Action::AskAgent
                    | Action::Panel(PanelId::Agent)
                    | Action::CheckForUpdates
                    | Action::Quit
                    | Action::CrashLogs
                    | Action::About
            )
        };
        let mut left = 0;
        for (title, mut entries) in menus() {
            // (Whatever the menus are on the computer the test runs on:
            // the Mac's keep Quit and About elsewhere.)
            entries.extend([Sep, QUIT_ITEM, Sep, Sep, UPDATES_ITEM]);
            entries.insert(0, ABOUT_ITEM);
            keep_only(&mut entries, |a| !gone(a));
            assert!(!entries.is_empty(), "{title}");
            assert!(
                !entries.iter().any(|e| matches!(e, Item(a, ..) if gone(*a))),
                "{title}"
            );
            assert!(!matches!(entries.first(), Some(Sep)), "{title}");
            assert!(!matches!(entries.last(), Some(Sep)), "{title}");
            assert!(
                !entries.windows(2).any(|w| matches!(w, [Sep, Sep])),
                "{title}"
            );
            left += entries.len();
        }
        assert!(left > 60, "the rest is all still there: {left}");
        // And everything is offered where the tests run.
        for a in [Action::AskAgent, Action::Quit, Action::CheckForUpdates] {
            assert!(offered(a));
        }
    }

    /// Where `text` is drawn in the last frame, from its painted shapes.
    fn text_left(h: &egui_kittest::Harness<'_, crate::app::Studio>, text: &str) -> Option<f32> {
        fn find(shape: &egui::Shape, text: &str) -> Option<f32> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos.x),
                egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, text)),
                _ => None,
            }
        }
        h.output().shapes.iter().find_map(|c| find(&c.shape, text))
    }

    #[test]
    fn in_window_menu_labels_line_up_with_and_without_checks_and_submenus() {
        use egui_kittest::kittest::Queryable;
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(900.0, 700.0))
            .build_ui_state(
                |ui, s: &mut crate::app::Studio| s.menu_bar(ui),
                crate::app::Studio::with_file(None, None),
            );
        h.get_by_label("View").click();
        h.run_steps(4);
        // A checked toggle, an unchecked one and a submenu: one column.
        let grid = text_left(&h, "Grid").expect("Grid is drawn");
        let guides = text_left(&h, "Smart Guides").expect("Smart Guides is drawn");
        let units = text_left(&h, "Units").expect("Units is drawn");
        assert!((grid - guides).abs() < 0.5, "Grid at {grid}, Smart Guides at {guides}");
        assert!((grid - units).abs() < 0.5, "Grid at {grid}, the Units submenu at {units}");
        // With room for the check mark before them.
        let left = h.get_by_label("View").rect().left() as f32;
        assert!(grid > left + MENU_CHECK, "no room for a check: {grid} vs {left}");
    }

    #[test]
    fn open_recent_lists_what_was_opened_and_opens_it_again() {
        use egui_kittest::kittest::Queryable;
        let dir = std::env::temp_dir().join(format!("zigzag-open-recent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let svg = |name: &str| {
            let f = dir.join(name);
            std::fs::write(
                &f,
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="40mm" viewBox="0 0 40 40"><rect x="5" y="5" width="30" height="30" fill="#c33"/></svg>"##,
            )
            .unwrap();
            f
        };
        let (one, two) = (svg("one.svg"), svg("two.svg"));
        let mut s = crate::app::Studio::with_file(None, None);
        assert!(!s.action_enabled(Action::ClearRecent));
        s.load(&one);
        s.load(&two);
        assert_eq!(s.recent.labels(), ["two.svg", "one.svg"]);
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(900.0, 700.0))
            .build_ui_state(|ui, s: &mut crate::app::Studio| s.menu_bar(ui), s);
        h.get_by_label("File").click();
        h.run_steps(4);
        h.get_by_label("Open Recent").click();
        h.run_steps(4);
        h.get_by_label("Clear Menu");
        h.get_by_label("one.svg").click();
        h.run_steps(4);
        // Its tab is in front, and it's the newest on the list now.
        let s = h.state_mut();
        assert_eq!(s.doc.path.as_deref(), Some(one.as_path()));
        assert_eq!(s.recent.labels(), ["one.svg", "two.svg"]);
        // A file that's gone is taken off the list, not opened.
        std::fs::remove_file(&two).unwrap();
        s.run_action(Action::OpenRecent(1));
        assert_eq!(s.recent.labels(), ["one.svg"]);
        assert!(s.status.contains("isn't there any more"), "{}", s.status);
        s.run_action(Action::ClearRecent);
        assert!(s.recent.files().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn help_reports_an_issue_on_github_saying_which_zigzag() {
        let help = menus().pop().unwrap();
        assert_eq!(help.0, "Help");
        let has = |a: Action| help.1.iter().any(|e| matches!(e, Item(x, _, _) if *x == a));
        assert!(has(Action::ReportIssue) && has(Action::GitHub) && has(Action::CrashLogs));
        assert!(has(Action::ContactSupport) && has(Action::GettingStarted));
        assert!(has(Action::ToolsGlossary));
        // About is in Help where there's no app menu for it: once, anywhere.
        assert_eq!(has(Action::About), !cfg!(target_os = "macos"));
        assert_eq!(
            all_actions()
                .iter()
                .filter(|a| a.0 == Action::About)
                .count(),
            1
        );
        // Check for Updates is there too, where a Mac has it: once.
        assert_eq!(
            all_actions()
                .iter()
                .filter(|a| a.0 == Action::CheckForUpdates)
                .count(),
            1
        );
        let url = issue_url();
        let (page, body) = url.split_once("?body=").unwrap();
        assert_eq!(page, "https://github.com/simpsoka/zigzag/issues/new");
        // One word to the browser: nothing in it that ends or splits a URL.
        assert!(
            body.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.~%".contains(&b))
        );
        assert!(body.contains(&format!("ZigZag%20{}%20on", env!("CARGO_PKG_VERSION"))));
        assert!(body.starts_with("%2A%2AWhat%20happened%2A%2A%0A"));
    }
}
