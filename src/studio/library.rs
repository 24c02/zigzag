//! File › Open from Cloud: designs kept online, in your zigzag.diy account
//! (zigzag-server's `storage.ts`), to open on any computer or iPad signed
//! in to it.
//!
//! A design opened from here is a copy in ZigZag's settings folder
//! (`my-designs/<file id>/<name>.svg`), linked to its file on the server
//! by `my-designs.json`: the copy's path, the file's id, and the version
//! (the server's etag) the copy was when they were last in step. Saving it
//! (⌘S) saves the copy and then uploads it, saying which version it
//! replaces (`If-Match`).
//!
//! Which to keep, when the two differ, is a three-way check against the
//! link (the version and the file as they were when last in step): changed
//! only here, it's kept and goes up; changed only there, theirs comes down;
//! changed on both (a save the server refuses with 412, or opening one
//! whose copy here has changes of its own, unsaved ones in a tab too), you
//! choose: keep yours (uploaded over theirs, which stays among the file's
//! earlier versions on the server) or open theirs, yours kept beside it as
//! a copy. Nothing of either is thrown away without asking.
//!
//! File › Save to Cloud puts the design in front in the account: its
//! own file stays where it is and is linked the same way, or, never saved,
//! it's saved into ZigZag's folder first.
//!
//! An upload is what Share uploads (`share::UploadParts`): the design as
//! saved, its picture (the window's thumbnails) and its stitch plan, from
//! which the server writes machine files exactly as ZigZag would.
//!
//! Signed in only (Settings › Account): what's kept without an account is
//! this computer's alone, which is what the cloud is for getting past.

use crate::app::Studio;
use crate::share::{Api, Cred, Refused, UploadParts, server};
use eframe::egui::{self, Color32, CornerRadius, Sense, Vec2};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use zigzag::{i18n::tr, tr};

/// One of your designs, as the server lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub name: String,
    /// The version it is now (none until something's uploaded).
    pub etag: Option<String>,
    /// When it last changed (ms).
    pub updated: u64,
    pub has_preview: bool,
    /// Others can see it (shared from File › Share…).
    pub shared: bool,
}

/// The server's list, its designs only (not machine files or images).
pub fn parse_list(v: &Value) -> Vec<Item> {
    v["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["kind"] == "design" && a["format"] == "svg")
        .filter_map(|a| {
            Some(Item {
                id: a["id"].as_str()?.to_string(),
                name: a["name"].as_str().unwrap_or("Design").to_string(),
                etag: a["etag"].as_str().map(String::from),
                updated: a["updated"].as_u64().unwrap_or(0),
                has_preview: a["hasPreview"].as_bool().unwrap_or(false),
                shared: a["access"].as_str().is_some_and(|x| x != "private"),
            })
        })
        .filter(|i| i.etag.is_some())
        .collect()
}

// ── The links between copies here and files there ──────────────────────

/// A file here that's a design in your account.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub asset: String,
    /// The version that's there, as of the last upload or download.
    pub etag: String,
    /// The file here as it was then (`share::fingerprint`): different now,
    /// it has changes that haven't gone up.
    pub sum: u64,
}

/// A file's fingerprint, as `Link::sum` keeps it (0: not there).
fn sum_of(file: &Path) -> u64 {
    std::fs::read(file).map_or(0, |b| sum_of_bytes(&b))
}

fn sum_of_bytes(b: &[u8]) -> u64 {
    crate::share::fingerprint(&String::from_utf8_lossy(b))
}

/// Where yours is kept when theirs is opened in its place: beside it,
/// "Badge (this computer).svg", numbered if that's taken.
fn aside_path(file: &Path) -> PathBuf {
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let dir = file.parent().unwrap_or(Path::new("."));
    let mut k = 1;
    loop {
        let name = if k == 1 {
            format!("{stem} (this computer).svg")
        } else {
            format!("{stem} (this computer {k}).svg")
        };
        let p = dir.join(name);
        if !p.exists() {
            return p;
        }
        k += 1;
    }
}

/// `my-designs.json`: path → link.
#[derive(Debug, Default)]
pub struct Links {
    path: Option<PathBuf>,
    pub map: BTreeMap<String, Link>,
}

impl Links {
    pub fn in_config() -> Links {
        // (Tests never touch this computer's.)
        if cfg!(test) {
            return Links::default();
        }
        Links::at(crate::dock::config_file("my-designs.json"))
    }

    pub fn at(path: Option<PathBuf>) -> Links {
        let mut l = Links {
            path: path.clone(),
            map: BTreeMap::new(),
        };
        let v: Value = path
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        for (file, link) in v["links"].as_object().into_iter().flatten() {
            if let (Some(asset), Some(etag)) = (link["asset"].as_str(), link["etag"].as_str()) {
                l.map.insert(
                    file.clone(),
                    Link {
                        asset: asset.into(),
                        etag: etag.into(),
                        sum: link["sum"].as_u64().unwrap_or(0),
                    },
                );
            }
        }
        l
    }

    fn save(&self) {
        let Some(path) = &self.path else { return };
        let links: serde_json::Map<String, Value> = self
            .map
            .iter()
            .map(|(f, l)| (f.clone(), json!({ "asset": l.asset, "etag": l.etag, "sum": l.sum })))
            .collect();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(
            path,
            serde_json::to_string_pretty(&json!({ "links": links })).unwrap_or_default(),
        );
    }

    pub fn get(&self, file: &Path) -> Option<&Link> {
        self.map.get(&file.display().to_string())
    }

    /// The file here linked to `asset` that's still there: `prefer` if
    /// it's one, else the first of them.
    pub fn file_of(&self, asset: &str, prefer: &Path) -> Option<PathBuf> {
        let mut files = self
            .map
            .iter()
            .filter(|(_, l)| l.asset == asset)
            .map(|(f, _)| PathBuf::from(f))
            .filter(|f| f.exists());
        let first = files.next()?;
        if first == prefer || files.any(|f| f == prefer) {
            return Some(prefer.to_path_buf());
        }
        Some(first)
    }

    /// `file` is in step with version `etag` of `asset`, as it is now.
    pub fn set(&mut self, file: &Path, asset: &str, etag: &str) {
        self.set_sum(file, asset, etag, sum_of(file));
    }

    /// `file`, as it was when its fingerprint was `sum`, is in step with
    /// version `etag` of `asset` (an upload: the file may have been saved
    /// again since, and those changes haven't gone up).
    pub fn set_sum(&mut self, file: &Path, asset: &str, etag: &str, sum: u64) {
        self.map.insert(
            file.display().to_string(),
            Link {
                asset: asset.into(),
                etag: etag.into(),
                sum,
            },
        );
        self.save();
    }

    /// Forget every file linked to `asset` (deleted from the account).
    pub fn forget_asset(&mut self, asset: &str) {
        self.map.retain(|_, l| l.asset != asset);
        self.save();
    }
}

/// Where a design opened from the account is kept here: a folder of its
/// own (by its id), under its name made safe for a file name.
fn copy_path(root: &Path, id: &str, name: &str) -> PathBuf {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_.()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim()
        .trim_start_matches('.')
        .chars()
        .take(80)
        .collect();
    let safe = if safe.is_empty() { "Design".into() } else { safe };
    let id: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    root.join(id).join(format!("{safe}.svg"))
}

fn copies_dir() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::dock::config_file("my-designs")
}

// ── Talking to the server ──────────────────────────────────────────────

/// What a job asks of the server.
pub enum Job {
    List,
    /// The pictures of these designs, one by one.
    Thumbs(Vec<String>),
    Open(Item),
    /// Upload the design saved at `file`: to `asset` (replacing version
    /// `etag`, unless `force`), or to a new file named `name`.
    Save {
        file: PathBuf,
        asset: Option<String>,
        etag: Option<String>,
        force: bool,
        name: String,
        parts: UploadParts,
    },
    Delete(String),
}

/// What a job sends back.
pub enum Msg {
    Listed {
        items: Vec<Item>,
        used: u64,
        quota: u64,
    },
    Thumb(String, Vec<u8>),
    Opened(Item, Vec<u8>),
    Saved {
        file: PathBuf,
        asset: String,
        etag: String,
        /// The design went up, but its picture or stitch plan didn't: why.
        note: Option<String>,
    },
    /// An upload of `file` didn't happen.
    UploadFailed {
        file: PathBuf,
        why: String,
    },
    /// Changed somewhere else since `file` was last in step with it.
    Conflict {
        file: PathBuf,
        asset: String,
    },
    Deleted(String),
    Failed(String),
    /// The job is over (sent by the thread it ran on, after the rest).
    Done,
}

/// Run a job against the server at `base`, signed in with this computer's
/// device token.
pub fn run(base: &str, device: String, job: Job, send: &dyn Fn(Msg)) {
    // (A failed upload says which file, so only that one can go up again.)
    let uploading = match &job {
        Job::Save { file, .. } => Some(file.clone()),
        _ => None,
    };
    let failed = |why: String| match &uploading {
        Some(file) => Msg::UploadFailed { file: file.clone(), why },
        None => Msg::Failed(why),
    };
    let mut api = Api::new(base);
    if let Err(e) = api.sign_in(&Cred::Device(device), &|_| {}) {
        return send(failed(if e.code == "device" {
            "You've been signed out. Sign in again in Settings › Account.".into()
        } else {
            e.say()
        }));
    }
    let out = match job {
        Job::List => api.call("GET", "/v1/assets", None, &[]).map(|v| Msg::Listed {
            items: parse_list(&v),
            used: v["used"].as_u64().unwrap_or(0),
            quota: v["quota"].as_u64().unwrap_or(0),
        }),
        Job::Thumbs(ids) => {
            for id in ids {
                if let Ok(png) = api.fetch(&format!("/v1/assets/{id}/preview")) {
                    send(Msg::Thumb(id, png));
                }
            }
            return;
        }
        Job::Open(item) => open(&api, item),
        Job::Save {
            file,
            asset,
            etag,
            force,
            name,
            parts,
        } => save(&api, file, asset, etag, force, &name, parts),
        Job::Delete(id) => match api.call("DELETE", &format!("/v1/assets/{id}"), None, &[]) {
            Err(e) if e.status == 404 => Ok(Msg::Deleted(id)),
            r => r.map(|_| Msg::Deleted(id)),
        },
    };
    send(out.unwrap_or_else(|e| failed(e.say())));
}

/// A design's content, with the version it is now (from the list: the
/// content comes without it).
fn open(api: &Api, mut item: Item) -> Result<Msg, Refused> {
    let listed = parse_list(&api.call("GET", "/v1/assets", None, &[])?);
    let Some(now) = listed.into_iter().find(|i| i.id == item.id) else {
        return Err(Refused {
            status: 404,
            code: "not_found".into(),
            message: tr!("“{name}” isn't in the cloud any more.", name = item.name),
        });
    };
    item.etag = now.etag;
    item.name = now.name;
    let bytes = api.fetch(&format!("/v1/assets/{}", item.id))?;
    Ok(Msg::Opened(item, bytes))
}

fn save(
    api: &Api,
    file: PathBuf,
    asset: Option<String>,
    etag: Option<String>,
    force: bool,
    name: &str,
    parts: UploadParts,
) -> Result<Msg, Refused> {
    let upload = parts.make();
    let (id, fresh) = match asset {
        Some(id) => (id, false),
        None => {
            let v = api.json(
                "POST",
                "/v1/assets",
                &json!({ "name": name, "format": "svg" }),
            )?;
            let id = v["id"].as_str().map(String::from).ok_or_else(|| Refused {
                status: 500,
                code: "id".into(),
                message: "zigzag.diy didn't make a file for it.".into(),
            })?;
            (id, true)
        }
    };
    let if_match: Vec<(&str, &str)> = match (&etag, force) {
        (Some(e), false) => vec![("If-Match", e.as_str())],
        _ => Vec::new(),
    };
    let v = match api.call(
        "PUT",
        &format!("/v1/assets/{id}"),
        Some(("image/svg+xml", upload.svg.as_bytes())),
        &if_match,
    ) {
        Err(e) if e.status == 412 => return Ok(Msg::Conflict { file, asset: id }),
        Err(e) => {
            // (A file made for it and left empty isn't kept.)
            if fresh {
                let _ = api.call("DELETE", &format!("/v1/assets/{id}"), None, &[]);
            }
            return Err(e);
        }
        Ok(v) => v,
    };
    let etag = v["etag"].as_str().unwrap_or("").to_string();
    // The design is up, as version `etag`: what's left is extra, and its
    // failing doesn't undo that (the link must say so, or the next save
    // would be refused as if another computer had saved it).
    let mut note = None;
    if let Some(png) = &upload.picture
        && let Err(e) = api.call(
            "PUT",
            &format!("/v1/assets/{id}/preview"),
            Some(("image/png", png)),
            &[],
        )
    {
        note = Some(e.say());
    }
    if let Some(plan) = &upload.plan
        && let Err(e) = api.call(
            "PUT",
            &format!("/v1/assets/{id}/plan"),
            Some(("application/octet-stream", plan)),
            &[("X-Design-Etag", &etag)],
        )
    {
        note.get_or_insert(e.say());
    }
    Ok(Msg::Saved {
        file,
        asset: id,
        etag,
        note,
    })
}

// ── The window ─────────────────────────────────────────────────────────

/// A choice to make: the design was changed somewhere else since, and
/// here too.
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    pub file: PathBuf,
    pub asset: String,
    /// Theirs, downloaded (opening it from the cloud found changes here);
    /// None when a save was refused (theirs comes down if it's chosen).
    pub theirs: Option<(Item, Vec<u8>)>,
}

/// An upload under way.
#[derive(Clone, Copy, Debug)]
struct Upload {
    /// The file's fingerprint as it went up.
    sum: u64,
    /// Saved again meanwhile: it goes up again when this one's done.
    again: bool,
}

pub struct LibraryUi {
    pub open: bool,
    /// Your designs, once listed; how much room they take, of how much.
    pub items: Option<Vec<Item>>,
    pub used: u64,
    pub quota: u64,
    /// Each design's picture: None while it's coming (or there's none).
    thumbs: HashMap<String, Option<egui::TextureHandle>>,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
    /// Jobs under way.
    pub busy: usize,
    links: Option<Links>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub conflict: Option<Conflict>,
    /// Delete was chosen for this one: asking to be sure.
    pub confirm_delete: Option<Item>,
    /// Files being uploaded.
    uploading: HashMap<PathBuf, Upload>,
    /// Designs (by id) whose download is theirs chosen over yours, and the
    /// file here it goes into (yours kept beside it).
    take_theirs: HashMap<String, PathBuf>,
    /// The server, when not `share::server()` (tests).
    pub base: Option<String>,
    /// Where copies of designs opened from here are kept (tests).
    pub copies: Option<PathBuf>,
}

impl Default for LibraryUi {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        LibraryUi {
            open: false,
            items: None,
            used: 0,
            quota: 0,
            thumbs: HashMap::new(),
            tx,
            rx,
            busy: 0,
            links: None,
            error: None,
            notice: None,
            conflict: None,
            confirm_delete: None,
            uploading: HashMap::new(),
            take_theirs: HashMap::new(),
            base: None,
            copies: None,
        }
    }
}

impl LibraryUi {
    pub fn links(&mut self) -> &mut Links {
        self.links.get_or_insert_with(Links::in_config)
    }

    /// Tests: links kept in `path`.
    #[cfg(test)]
    pub fn use_links(&mut self, path: PathBuf) {
        self.links = Some(Links::at(Some(path)));
    }
}

/// "12 MB": a size, in the largest unit that keeps it over one.
fn size_text(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1e6)
    } else {
        format!("{:.0} KB", (b / 1e3).max(1.0))
    }
}

impl Studio {
    fn library_job(&mut self, device: String, job: Job) {
        let tx = self.library.tx.clone();
        let ctx = self.egui_ctx.clone();
        let base = self.library.base.clone().unwrap_or_else(server);
        self.library.busy += 1;
        let _ = std::thread::Builder::new()
            .name("zigzag-my-designs".into())
            .spawn(move || {
                run(&base, device, job, &|m| {
                    let _ = tx.send(m);
                    if let Some(c) = &ctx {
                        c.request_repaint();
                    }
                });
                let _ = tx.send(Msg::Done);
                if let Some(c) = &ctx {
                    c.request_repaint();
                }
            });
    }

    /// This computer's device token, when signed in.
    fn library_device(&mut self) -> Option<String> {
        self.account.signed_in().map(|a| a.device)
    }

    /// File › Open from Cloud…
    pub(crate) fn open_library(&mut self) {
        self.library.open = true;
        self.library.error = None;
        self.library.notice = None;
        self.refresh_library();
    }

    fn refresh_library(&mut self) {
        if let Some(device) = self.library_device() {
            self.library_job(device, Job::List);
        }
    }

    /// The design in front is one of yours on zigzag.diy (opened from My
    /// Designs, or saved to it).
    pub(crate) fn in_library(&mut self) -> bool {
        match self.doc.path.clone() {
            Some(p) => self.library.links().get(&p).is_some(),
            None => false,
        }
    }

    /// File › Save to Cloud: the design in front, into your account
    /// (saved first: into ZigZag's folder if it never was).
    pub(crate) fn save_to_library(&mut self) {
        if self.library_device().is_none() {
            self.status = tr("Sign in to keep designs in the cloud.").into();
            self.open_settings(crate::settings::Section::Account);
            return;
        }
        let path = match self.doc.path.clone() {
            Some(p) => p,
            None => {
                let root = self.library.copies.clone().or_else(copies_dir);
                let Some(root) = root else {
                    self.status = tr("Couldn't find ZigZag's folder to save it in.").into();
                    return;
                };
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis());
                let name = if self.doc.name.is_empty() {
                    "Design".to_string()
                } else {
                    self.doc.name.clone()
                };
                let p = copy_path(&root, &format!("new-{stamp}"), &name);
                if let Some(dir) = p.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                p
            }
        };
        if !self.save(Some(&path)) {
            return;
        }
        // (Saving one that's linked already uploads it: see `after_save`.)
        if self.library.links().get(&path).is_none() {
            self.upload_to_library(&path, None, None, false);
        }
    }

    /// Called when the document in front was saved at `path`: a design of
    /// yours goes up to your account too.
    pub(crate) fn library_after_save(&mut self, path: &Path) {
        let Some(link) = self.library.links().get(path).cloned() else {
            return;
        };
        self.upload_to_library(path, Some(link.asset), Some(link.etag), false);
    }

    fn upload_to_library(&mut self, path: &Path, asset: Option<String>, etag: Option<String>, force: bool) {
        let Some(device) = self.library_device() else {
            self.status = tr("Saved here. Sign in to update it in the cloud too.").into();
            return;
        };
        // One upload of a file at a time: a save during one goes up after it.
        if let Some(up) = self.library.uploading.get_mut(path) {
            up.again = true;
            return;
        }
        // What goes up is the file as saved at `path`, which is what its
        // fingerprint is of: not the document in front, which may have been
        // changed since (those changes go up when they're saved).
        let svg = match std::fs::read(path) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) => {
                self.status = tr!("Couldn't upload it: {error}", error = e);
                return;
            }
        };
        let sum = sum_of_bytes(svg.as_bytes());
        // Its picture and stitch plan are the document's in front: planned
        // now (a save comes before the planner has caught up), and left out
        // when the document has moved on from the file, rather than sent
        // as stitches the file doesn't have.
        let parts = if self.modified {
            self.upload_parts(svg).design_only()
        } else {
            self.plan_now();
            self.upload_parts(svg)
        };
        let name = if self.doc.name.is_empty() {
            "Design".to_string()
        } else {
            self.doc.name.clone()
        };
        self.library.uploading.insert(path.to_path_buf(), Upload { sum, again: false });
        self.library_job(
            device,
            Job::Save {
                file: path.to_path_buf(),
                asset,
                etag,
                force,
                name,
                parts,
            },
        );
    }

    /// What the server said, once a frame.
    pub(crate) fn take_library_news(&mut self, ctx: &egui::Context) {
        while let Ok(m) = self.library.rx.try_recv() {
            match m {
                Msg::Done => {
                    self.library.busy = self.library.busy.saturating_sub(1);
                }
                Msg::Failed(why) => {
                    self.status = tr!("Cloud: {why}", why = why);
                    self.library.error = Some(why);
                }
                Msg::UploadFailed { file, why } => {
                    self.status = tr!("Cloud: {why}", why = why);
                    self.library.error = Some(why);
                    // (It can be saved again; its link still says what's
                    // there, so its changes here are known to be its own.)
                    self.library.uploading.remove(&file);
                }
                Msg::Listed { items, used, quota } => {
                    let want: Vec<String> = items
                        .iter()
                        .filter(|i| i.has_preview && !self.library.thumbs.contains_key(&i.id))
                        .map(|i| i.id.clone())
                        .collect();
                    for id in &want {
                        self.library.thumbs.insert(id.clone(), None);
                    }
                    self.library.items = Some(items);
                    self.library.used = used;
                    self.library.quota = quota;
                    if !want.is_empty()
                        && let Some(device) = self.library_device()
                    {
                        self.library_job(device, Job::Thumbs(want));
                    }
                }
                Msg::Thumb(id, png) => {
                    let tex = zigzag::trace::Image::decode(&png).ok().map(|img| {
                        ctx.load_texture(
                            format!("my-designs-{id}"),
                            crate::trace_ui::thumbnail(&img, Vec2::new(240.0, 180.0)),
                            egui::TextureOptions::LINEAR,
                        )
                    });
                    self.library.thumbs.insert(id, tex);
                }
                Msg::Opened(item, bytes) => self.opened_from_library(&item, &bytes),
                Msg::Saved { file, asset, etag, note } => {
                    // In step as it went up (saved again since, it has
                    // changes of its own).
                    let up = self.library.uploading.remove(&file);
                    let sum = up.map_or_else(|| sum_of(&file), |u| u.sum);
                    self.library.links().set_sum(&file, &asset, &etag, sum);
                    // (Its new picture, the next time the window lists it.)
                    self.library.thumbs.remove(&asset);
                    let again = up.is_some_and(|u| u.again);
                    if again && self.doc.path.as_deref() == Some(file.as_path()) {
                        self.upload_to_library(&file, Some(asset), Some(etag), false);
                    } else if again {
                        self.status = tr!(
                            "{file} was saved again while it went up: save it once more to put that in the cloud too.",
                            file = file.file_name().unwrap_or_default().to_string_lossy()
                        );
                    } else if let Some(why) = note {
                        self.status = tr!("Saved to the cloud, but not all of it: {why}", why = why);
                    } else {
                        self.status = tr("Saved to the cloud.").into();
                    }
                    if self.library.open {
                        self.refresh_library();
                    }
                }
                Msg::Conflict { file, asset } => {
                    self.library.uploading.remove(&file);
                    self.library.conflict = Some(Conflict { file, asset, theirs: None });
                }
                Msg::Deleted(id) => {
                    self.library.links().forget_asset(&id);
                    if let Some(items) = &mut self.library.items {
                        items.retain(|i| i.id != id);
                    }
                    self.library.thumbs.remove(&id);
                }
            }
        }
    }

    /// A design downloaded from your account: kept as a copy here, linked
    /// to it, and opened.
    fn opened_from_library(&mut self, item: &Item, bytes: &[u8]) {
        // Theirs chosen already (a refused save): into the file it was for.
        if let Some(path) = self.library.take_theirs.remove(&item.id) {
            self.library.open = false;
            self.take_theirs(&path, item, bytes, true);
            return;
        }
        let Some(root) = self.library.copies.clone().or_else(copies_dir) else {
            return;
        };
        // The file here that's this design already (saved to the cloud from
        // where it is, say), rather than a second copy of it; else its copy
        // in ZigZag's folder.
        let copy = copy_path(&root, &item.id, &item.name);
        let path = self.library.links().file_of(&item.id, &copy).unwrap_or(copy);
        self.library.open = false;
        let theirs = item.etag.clone().unwrap_or_default();
        let link = self.library.links().get(&path).cloned();
        // Changed here: unsaved in a tab, or saved but never gone up (no
        // link: it can't be told, unless it's theirs already).
        let on_disk = sum_of(&path);
        let changed_here = self.has_unsaved(&path)
            || (path.exists()
                && on_disk != sum_of_bytes(bytes)
                && link.as_ref().is_none_or(|l| l.sum != on_disk));
        let changed_there = link.as_ref().is_none_or(|l| l.etag != theirs);
        match (changed_here, changed_there) {
            (false, _) => self.take_theirs(&path, item, bytes, false),
            // Only here: yours, which goes up as a save would have.
            (true, false) => self.keep_mine_opened(&path, item.id.clone(), theirs),
            (true, true) => {
                self.library.conflict = Some(Conflict {
                    file: path,
                    asset: item.id.clone(),
                    theirs: Some((item.clone(), bytes.to_vec())),
                });
            }
        }
    }

    /// The tab with `path` has unsaved changes.
    fn has_unsaved(&self, path: &Path) -> bool {
        self.tab_with_path(path)
            .is_some_and(|i| self.tab_infos().get(i).is_some_and(|t| t.modified))
    }

    /// Theirs into `path` and in front. With `keep_mine`, yours is kept
    /// beside it first (and in a tab of its own), unless it's theirs too.
    fn take_theirs(&mut self, path: &Path, item: &Item, bytes: &[u8], keep_mine: bool) {
        let theirs = item.etag.clone().unwrap_or_default();
        let unsaved = self.has_unsaved(path);
        let tab = self.tab_with_path(path);
        if let Some(i) = tab
            && i != self.active_tab()
        {
            self.switch_tab(i);
        }
        // Yours: the tab's unsaved changes and all, else the file.
        let mine = if !keep_mine {
            None
        } else if unsaved {
            self.doc.to_svg().ok()
        } else {
            std::fs::read_to_string(path).ok()
        };
        let aside = match mine {
            Some(m) if sum_of_bytes(m.as_bytes()) != sum_of_bytes(bytes) => {
                let a = aside_path(path);
                if let Err(e) = std::fs::write(&a, m) {
                    self.library.error = Some(format!("Couldn't keep yours beside it: {e}"));
                    return;
                }
                Some(a)
            }
            _ => None,
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(path, bytes) {
            self.library.error = Some(format!("Couldn't keep a copy of it: {e}"));
            return;
        }
        self.library.links().set(path, &item.id, &theirs);
        if tab.is_some() {
            // (In front: read again, its edits now kept beside it.)
            self.modified = false;
            self.revert_from_disk();
        } else {
            self.load(path);
        }
        if let Some(a) = aside {
            // Yours in a tab too, then theirs back in front.
            self.load(&a);
            if let Some(i) = self.tab_with_path(path) {
                self.switch_tab(i);
            }
            self.status = tr!(
                "Opened theirs. Yours is kept beside it as {file}.",
                file = a.file_name().unwrap_or_default().to_string_lossy()
            );
        }
    }

    /// Yours kept over a newer `theirs`, opened from the cloud: in front,
    /// and up it goes in theirs' place (or with its next save, if it has
    /// unsaved changes).
    fn keep_mine_opened(&mut self, path: &Path, asset: String, theirs: String) {
        self.load(path);
        // (Changes here as they were: it's over `theirs` they go up.)
        let sum = self.library.links().get(path).map_or(0, |l| l.sum);
        self.library.links().set_sum(path, &asset, &theirs, sum);
        if self.doc.path.as_deref() == Some(path) && !self.modified {
            self.upload_to_library(path, Some(asset), Some(theirs), false);
        } else {
            self.status = tr("This copy has changes that haven't gone up yet: save it to put them in the cloud.").into();
        }
    }

    /// Read the document in front again from its file.
    fn revert_from_disk(&mut self) {
        if let Some(p) = self.doc.path.clone()
            && let Ok(doc) = zigzag::document::Document::open(&p)
        {
            self.set_document(doc);
        }
    }

    /// The window, and the question when a design was changed elsewhere.
    pub fn library_window(&mut self, ctx: &egui::Context) {
        self.take_library_news(ctx);
        self.library_conflict(ctx);
        if !self.library.open {
            return;
        }
        let signed_in = self.account.signed_in();
        let p = crate::theme::pal(ctx);
        let frame = egui::Frame::window(&ctx.global_style())
            .fill(p.toolbar)
            .stroke(egui::Stroke::new(1.0, p.separator))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16));
        let mut close = false;
        let mut open: Option<Item> = None;
        let mut delete: Option<Item> = None;
        let mut save_this = false;
        let mut refresh = false;
        let mut sign_in = false;
        let id = egui::Id::unique("my-designs");
        let shown = egui::Modal::new(id).frame(frame).show(ctx, |ui| {
            let width = (ctx.content_rect().width() - 80.0).clamp(300.0, 680.0);
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(tr("Cloud Designs")).size(15.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::theme::icon_button(ui, crate::icons::Icon::Close, tr("Close"), false, 22.0)
                        .clicked()
                    {
                        close = true;
                    }
                    if self.library.busy > 0 {
                        ui.spinner();
                    } else if signed_in.is_some() && ui.small_button(tr("Refresh")).clicked() {
                        refresh = true;
                    }
                });
            });
            ui.add_space(crate::theme::space::S);
            let Some(account) = &signed_in else {
                crate::theme::caption(
                    ui,
                    tr("Sign in to keep designs in your zigzag.diy account and open them on any computer or iPad signed in to it."),
                );
                ui.add_space(crate::theme::space::S);
                sign_in = ui.button(tr("Sign In…")).clicked();
                return;
            };
            if let Some(e) = &self.library.error {
                ui.colored_label(p.warning, e);
                ui.add_space(crate::theme::space::S);
            }
            match &self.library.items {
                None => {
                    crate::theme::caption(ui, tr("Getting your designs…"));
                }
                Some(items) if items.is_empty() => {
                    crate::theme::caption(
                        ui,
                        tr("Nothing here yet. Save to Cloud puts the design in front here, to open anywhere you're signed in."),
                    );
                }
                Some(items) => {
                    let card = Vec2::new(150.0, 150.0);
                    let gap = crate::theme::space::S;
                    let cols = ((width + gap) / (card.x + gap)).floor().max(1.0) as usize;
                    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                        for row in items.chunks(cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for item in row {
                                    let (r, off) = self.library_card(ui, item, card);
                                    if off {
                                        delete = Some(item.clone());
                                    } else if r.clicked() {
                                        open = Some(item.clone());
                                    }
                                    r.context_menu(|ui| {
                                        if ui.button(tr("Open")).clicked() {
                                            open = Some(item.clone());
                                        }
                                        if ui.button(tr("Delete from Cloud…")).clicked() {
                                            delete = Some(item.clone());
                                        }
                                    });
                                }
                            });
                            ui.add_space(gap);
                        }
                    });
                }
            }
            ui.add_space(crate::theme::space::S);
            ui.separator();
            ui.add_space(crate::theme::space::S);
            ui.horizontal(|ui| {
                crate::theme::caption(
                    ui,
                    if self.library.quota > 0 {
                        tr!(
                            "{account} · {used} of {quota} used",
                            account = account.email,
                            used = size_text(self.library.used),
                            quota = size_text(self.library.quota)
                        )
                    } else {
                        account.email.clone()
                    },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let here = !self.doc.shapes.is_empty();
                    let label = if self.in_library() {
                        tr("Save Changes")
                    } else {
                        tr("Save This Design Here")
                    };
                    if ui.add_enabled(here, egui::Button::new(label)).clicked() {
                        save_this = true;
                    }
                });
            });
        });
        // Delete: asked first.
        if let Some(item) = self.library.confirm_delete.clone() {
            let mut answer = None;
            crate::dialog::show(ctx, egui::Id::unique("my-designs-delete"), crate::dialog::Place::Center, |ui| {
                crate::dialog::heading(ui, &tr!("Delete “{name}” from the cloud?", name = item.name));
                crate::dialog::body(
                    ui,
                    tr("It's taken off zigzag.diy, with its earlier versions and any page it's shared on. A copy open here stays on this computer."),
                );
                crate::dialog::buttons(ui, |ui| {
                    if crate::dialog::primary(ui, tr("Delete"), true).clicked() {
                        answer = Some(true);
                    }
                    if crate::dialog::secondary(ui, tr("Cancel")).clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                self.library.confirm_delete = None;
                if yes && let Some(device) = self.library_device() {
                    self.library_job(device, Job::Delete(item.id));
                }
            }
        }
        if shown.should_close() && self.library.confirm_delete.is_none() {
            close = true;
        }
        if let Some(item) = delete {
            self.library.confirm_delete = Some(item);
        }
        if let Some(item) = open
            && let Some(device) = self.library_device()
        {
            self.status = tr!("Opening {name}…", name = item.name);
            self.library_job(device, Job::Open(item));
        }
        if save_this {
            self.save_to_library();
        }
        if refresh {
            self.refresh_library();
        }
        if sign_in {
            self.library.open = false;
            self.open_settings(crate::settings::Section::Account);
        } else if close {
            self.library.open = false;
        }
    }

    /// One design in the window: its picture over its name.
    /// One design: its picture and name, and with the pointer over it a
    /// trash can at its corner (over the picture: nothing moves). The
    /// card's response, and whether the trash can was clicked.
    fn library_card(&self, ui: &mut egui::Ui, item: &Item, size: Vec2) -> (egui::Response, bool) {
        let p = crate::theme::pal_ui(ui);
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &item.name));
        let painter = ui.painter();
        let pic = egui::Rect::from_min_size(rect.min, Vec2::new(size.x, size.y - 26.0));
        painter.rect_filled(pic, 8.0, if r.hovered() { p.hover } else { p.dock });
        painter.rect_stroke(pic, 8.0, egui::Stroke::new(1.0, p.separator), egui::StrokeKind::Inside);
        if let Some(Some(tex)) = self.library.thumbs.get(&item.id) {
            let s = tex.size_vec2();
            let k = ((pic.width() - 12.0) / s.x).min((pic.height() - 12.0) / s.y);
            let at = egui::Rect::from_center_size(pic.center(), s * k);
            painter.image(
                tex.id(),
                at,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        let mut job = egui::text::LayoutJob::simple_singleline(
            item.name.clone(),
            egui::FontId::proportional(12.0),
            p.text,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(size.x - 4.0);
        let g = painter.layout_job(job);
        painter.galley(egui::pos2(rect.left() + 2.0, pic.bottom() + 6.0), g, p.text);
        // The trash can: a dark disc, red under the pointer, with the can
        // in white, at the picture's top right corner.
        let bin = egui::Rect::from_center_size(
            egui::pos2(pic.right() - 18.0, pic.top() + 18.0),
            Vec2::splat(26.0),
        );
        let bin_r = ui.interact(bin, egui::Id::unique(("cloud-design-delete", &item.id)), Sense::click());
        bin_r.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                tr!("Delete “{name}” from the cloud…", name = item.name),
            )
        });
        let bin_r = bin_r.on_hover_text(tr("Delete from Cloud…"));
        if ui.rect_contains_pointer(rect) {
            let painter = ui.painter();
            let fill = if bin_r.hovered() {
                p.error
            } else {
                Color32::from_black_alpha(150)
            };
            painter.circle_filled(bin.center(), 13.0, fill);
            crate::icons::paint(
                painter,
                egui::Rect::from_center_size(bin.center(), Vec2::splat(14.0)),
                crate::icons::Icon::Trash,
                Color32::WHITE,
            );
        }
        let r = r.on_hover_text(if item.shared {
            tr!("{name}: shared from File › Share…", name = item.name)
        } else {
            item.name.clone()
        });
        (r, bin_r.clicked())
    }

    /// Changed somewhere else since this computer last had it: which to keep.
    fn library_conflict(&mut self, ctx: &egui::Context) {
        let Some(c) = self.library.conflict.clone() else {
            return;
        };
        let mut answer = None;
        crate::dialog::show(ctx, egui::Id::unique("my-designs-conflict"), crate::dialog::Place::Center, |ui| {
            crate::dialog::heading(ui, tr("This design was changed on another computer"));
            crate::dialog::body(
                ui,
                if c.theirs.is_some() {
                    tr("It was saved somewhere else since this computer had it, and the copy here has changes of its own. Keep yours to put it in the cloud over theirs (theirs stays among its earlier versions on zigzag.diy), or open theirs (yours is kept beside it, as a copy).")
                } else {
                    tr("Since you opened it here, it was saved somewhere else. Keep yours to put it in the cloud over theirs (theirs stays among its earlier versions on zigzag.diy), or open theirs (yours is kept beside it, as a copy).")
                },
            );
            crate::dialog::buttons(ui, |ui| {
                if crate::dialog::primary(ui, tr("Keep Mine"), true).clicked() {
                    answer = Some(true);
                }
                if crate::dialog::secondary(ui, tr("Open Theirs")).clicked() {
                    answer = Some(false);
                }
            });
        });
        let Some(mine) = answer else { return };
        self.library.conflict = None;
        self.resolve_conflict(c, mine);
    }

    /// The answer to a conflict: yours (`mine`) or theirs.
    pub(crate) fn resolve_conflict(&mut self, c: Conflict, mine: bool) {
        match (c.theirs, mine) {
            // Opened from the cloud: both are here to choose from.
            (Some((item, _)), true) => {
                let theirs = item.etag.clone().unwrap_or_default();
                self.keep_mine_opened(&c.file, c.asset, theirs);
            }
            (Some((item, bytes)), false) => self.take_theirs(&c.file, &item, &bytes, true),
            // A refused save: yours goes up over theirs (the design in
            // front is what goes up, so it must still be the one)…
            (None, true) => {
                if self.doc.path.as_deref() != Some(c.file.as_path()) {
                    self.status = tr!(
                        "{file} is no longer in front: save it again there to choose.",
                        file = c.file.file_name().unwrap_or_default().to_string_lossy()
                    );
                    return;
                }
                self.upload_to_library(&c.file, Some(c.asset), None, true);
            }
            // …or theirs comes down into its file, yours kept beside it.
            (None, false) => {
                let Some(device) = self.library_device() else { return };
                let name = c.file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                self.library.take_theirs.insert(c.asset.clone(), c.file);
                self.library_job(
                    device,
                    Job::Open(Item {
                        id: c.asset,
                        name,
                        etag: None,
                        updated: 0,
                        has_preview: false,
                        shared: false,
                    }),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A pretend zigzag-server: the routes cloud saves use, one file
    /// whose version moves on with each upload.
    struct Fake {
        base: String,
        log: Arc<Mutex<Vec<String>>>,
        state: Arc<Mutex<Value>>,
    }

    fn fake() -> Fake {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.server_addr().to_ip().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let state = Arc::new(Mutex::new(json!({ "assets": {}, "n": 0 })));
        let (l, st) = (log.clone(), state.clone());
        std::thread::spawn(move || {
            for mut r in server.incoming_requests() {
                let method = r.method().to_string();
                let url = r.url().to_string();
                let if_match = r
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("If-Match"))
                    .map(|h| h.value.to_string());
                l.lock().unwrap().push(format!(
                    "{method} {url}{}",
                    if_match.as_deref().map(|e| format!(" if {e}")).unwrap_or_default()
                ));
                let mut body = Vec::new();
                let _ = std::io::Read::read_to_end(r.as_reader(), &mut body);
                let mut s = st.lock().unwrap();
                let parts: Vec<&str> = url.trim_start_matches('/').split('/').collect();
                let bytes = |status: u16, b: Vec<u8>| (status, b);
                let js = |status: u16, v: Value| (status, v.to_string().into_bytes());
                let (status, reply) = match (method.as_str(), parts.as_slice()) {
                    ("POST", ["v1", "session"]) => js(200, json!({ "token": "t" })),
                    ("GET", ["v1", "assets"]) => {
                        let list: Vec<Value> = s["assets"]
                            .as_object()
                            .unwrap()
                            .iter()
                            .map(|(id, a)| {
                                json!({ "id": id, "name": a["name"], "kind": "design", "format": "svg",
                                        "etag": a["etag"], "hasPreview": a["preview"].is_string(),
                                        "access": "private", "updated": 1 })
                            })
                            .collect();
                        js(200, json!({ "assets": list, "used": 1234, "quota": 1_000_000_000u64 }))
                    }
                    ("POST", ["v1", "assets"]) => {
                        let b: Value = serde_json::from_slice(&body).unwrap();
                        let id = format!("a{}", s["assets"].as_object().unwrap().len() + 1);
                        s["assets"][&id] = json!({ "name": b["name"], "etag": null });
                        js(201, json!({ "id": id }))
                    }
                    ("PUT", ["v1", "assets", id]) => {
                        let now = s["assets"][*id]["etag"].clone();
                        if if_match.is_some() && Some(now.as_str().unwrap_or("")) != if_match.as_deref() {
                            js(412, json!({ "error": { "code": "changed", "message": "changed" } }))
                        } else {
                            let n = s["n"].as_u64().unwrap() + 1;
                            s["n"] = json!(n);
                            let e = format!("e{n}");
                            s["assets"][*id]["etag"] = json!(e);
                            s["assets"][*id]["svg"] = json!(String::from_utf8_lossy(&body));
                            js(200, json!({ "etag": e }))
                        }
                    }
                    ("PUT", ["v1", "assets", id, "preview"]) => {
                        s["assets"][*id]["preview"] = json!("png");
                        js(200, json!({}))
                    }
                    ("PUT", ["v1", "assets", _, "plan"]) => js(200, json!({})),
                    ("GET", ["v1", "assets", id]) => match s["assets"][*id]["svg"].as_str() {
                        Some(svg) => bytes(200, svg.as_bytes().to_vec()),
                        None => js(404, json!({ "error": { "code": "not_found", "message": "gone" } })),
                    },
                    ("DELETE", ["v1", "assets", id]) => {
                        s["assets"].as_object_mut().unwrap().remove(*id);
                        js(200, json!({}))
                    }
                    _ => js(404, json!({ "error": { "code": "not_found", "message": "no" } })),
                };
                let _ = r.respond(tiny_http::Response::from_data(reply).with_status_code(status));
            }
        });
        Fake { base, log, state }
    }

    fn go(f: &Fake, job: Job) -> Vec<Msg> {
        let out = Mutex::new(Vec::new());
        run(&f.base, "device".into(), job, &|m| out.lock().unwrap().push(m));
        out.into_inner().unwrap()
    }

    fn parts(svg: &str) -> UploadParts {
        UploadParts::for_test(svg)
    }

    #[test]
    fn a_design_goes_up_comes_back_and_a_stale_save_is_refused() {
        let f = fake();
        let file = PathBuf::from("/tmp/a.svg");
        // Saved to the cloud: a new file, uploaded.
        let m = go(
            &f,
            Job::Save { file: file.clone(), asset: None, etag: None, force: false, name: "Badge".into(), parts: parts("<svg>1</svg>") },
        );
        let (asset, etag) = match &m[..] {
            [Msg::Saved { asset, etag, .. }] => (asset.clone(), etag.clone()),
            _ => panic!("not saved"),
        };
        assert_eq!(etag, "e1");
        // Listed, then opened: what was uploaded.
        let m = go(&f, Job::List);
        let item = match &m[..] {
            [Msg::Listed { items, used: 1234, .. }] => items[0].clone(),
            _ => panic!("not listed"),
        };
        assert_eq!((item.name.as_str(), item.etag.as_deref()), ("Badge", Some("e1")));
        match &go(&f, Job::Open(item))[..] {
            [Msg::Opened(_, b)] => assert_eq!(b, b"<svg>1</svg>"),
            _ => panic!("not opened"),
        }
        // Saved again, over the version it had: fine.
        let m = go(
            &f,
            Job::Save { file: file.clone(), asset: Some(asset.clone()), etag: Some(etag), force: false, name: "Badge".into(), parts: parts("<svg>2</svg>") },
        );
        assert!(matches!(&m[..], [Msg::Saved { etag, .. }] if etag == "e2"));
        // Another computer's save in between: refused, not overwritten…
        let m = go(
            &f,
            Job::Save { file: file.clone(), asset: Some(asset.clone()), etag: Some("e1".into()), force: false, name: "Badge".into(), parts: parts("<svg>old</svg>") },
        );
        assert!(matches!(&m[..], [Msg::Conflict { .. }]));
        assert_eq!(f.state.lock().unwrap()["assets"][&asset]["svg"], "<svg>2</svg>");
        // …until it's to be kept anyway.
        let m = go(
            &f,
            Job::Save { file, asset: Some(asset.clone()), etag: Some("e1".into()), force: true, name: "Badge".into(), parts: parts("<svg>mine</svg>") },
        );
        assert!(matches!(&m[..], [Msg::Saved { .. }]));
        assert_eq!(f.state.lock().unwrap()["assets"][&asset]["svg"], "<svg>mine</svg>");
        let log = f.log.lock().unwrap().join("\n");
        // (The second save said which version it replaced; the stale one
        // did too, and was refused; the one kept anyway didn't.)
        assert_eq!(log.matches(&format!("PUT /v1/assets/{asset} if e1")).count(), 2, "{log}");
        assert!(log.lines().filter(|l| l.starts_with("PUT")).last() == Some(&*format!("PUT /v1/assets/{asset}")), "{log}");
        // Deleted.
        assert!(matches!(&go(&f, Job::Delete(asset.clone()))[..], [Msg::Deleted(id)] if *id == asset));
        assert!(matches!(&go(&f, Job::List)[..], [Msg::Listed { items, .. }] if items.is_empty()));
    }

    /// A Studio signed in to the pretend server, its files in `dir`.
    fn signed_in(f: &Fake, dir: &Path, design: Option<PathBuf>) -> Studio {
        std::fs::write(
            dir.join("account.json"),
            json!({ "email": "kelly@example.com", "device": "device-token" }).to_string(),
        )
        .unwrap();
        let mut s = Studio::with_file(design, None);
        s.account.file = Some(crate::account::AccountFile::at(dir.join("account.json")));
        s.library.base = Some(f.base.clone());
        s.library.use_links(dir.join("my-designs.json"));
        s.library.copies = Some(dir.join("copies"));
        s
    }

    /// A design shows a trash can with the pointer over it, drawn over
    /// its picture (nothing moves), and it asks before deleting.
    #[test]
    fn a_design_is_deleted_by_its_trash_can_after_asking() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::{NodeT, Queryable};
        let dir = std::env::temp_dir().join(format!("zigzag-cloud-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = fake();
        let mut s = signed_in(&f, &dir, None);
        s.library.open = true;
        s.library.items = Some(
            ["Badge", "Patch"]
                .iter()
                .enumerate()
                .map(|(k, n)| Item {
                    id: format!("a{k}"),
                    name: n.to_string(),
                    etag: Some("e1".into()),
                    updated: 0,
                    has_preview: false,
                    shared: false,
                })
                .collect(),
        );
        let mut h = Harness::builder()
            .with_size(Vec2::new(1200.0, 900.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(3);
        let card = |h: &Harness<'_, Studio>, n: &str| h.get_by_label(n).accesskit_node().bounding_box().unwrap();
        let before = (card(&h, "Badge"), card(&h, "Patch"));
        h.get_by_label("Badge").hover();
        h.run_steps(2);
        assert_eq!((card(&h, "Badge"), card(&h, "Patch")), before, "nothing moves");
        h.get_by_label("Delete “Badge” from the cloud…").click();
        h.run_steps(3);
        assert_eq!(h.state().library.confirm_delete.as_ref().map(|i| i.name.as_str()), Some("Badge"));
        assert!(h.query_by_label("Delete “Badge” from the cloud?").is_some(), "asked first");
        h.get_by_label("Cancel").click();
        h.run_steps(3);
        assert!(h.state().library.confirm_delete.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Until every job is done (each answer taken as the window would).
    fn settle(s: &mut Studio, ctx: &egui::Context) {
        for _ in 0..500 {
            s.take_library_news(ctx);
            if s.library.busy == 0 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the cloud never finished");
    }

    #[test]
    fn a_saved_design_goes_up_with_each_save_and_comes_down_elsewhere() {
        let f = fake();
        let dir = std::env::temp_dir().join(format!("zigzag-my-designs-ui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("badge.svg");
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"), &file).unwrap();
        let ctx = egui::Context::default();
        let mut s = signed_in(&f, &dir, Some(file.clone()));

        // Save to Cloud: the file stays where it is, linked.
        s.save_to_library();
        settle(&mut s, &ctx);
        let link = s.library.links().get(&file).cloned().expect("linked");
        assert_eq!(link.etag, "e1");
        assert!(s.in_library());
        // Saved again: it goes up over the version it was.
        let r = s.run_mcp_call("set_object", &json!({ "object": 0, "color": "#123456" }));
        assert!(!r.is_error);
        assert!(s.save(None));
        settle(&mut s, &ctx);
        assert_eq!(s.library.links().get(&file).unwrap().etag, "e2");
        let up = f.state.lock().unwrap()["assets"][&link.asset]["svg"].as_str().unwrap().to_string();
        assert!(up.to_lowercase().contains("123456"), "the save is what went up: {}", &up[..up.len().min(600)]);
        assert!(f.log.lock().unwrap().iter().any(|l| l.ends_with("if e1")));

        // Opened from the cloud here, it's the file it was saved from: no
        // second copy of it in ZigZag's folder.
        s.open_library();
        settle(&mut s, &ctx);
        let item = s.library.items.clone().unwrap()[0].clone();
        let device = s.library_device().unwrap();
        s.library_job(device, Job::Open(item));
        settle(&mut s, &ctx);
        assert_eq!(s.doc.path.as_deref(), Some(file.as_path()));
        assert!(!dir.join("copies").exists(), "no copy made");
        assert_eq!(s.library.links().map.len(), 1);

        // Changed and not saved, an upload sends the file as saved (what
        // its fingerprint is of), not the changes.
        let r = s.run_mcp_call("set_object", &json!({ "object": 0, "color": "#abcdef" }));
        assert!(!r.is_error && s.modified);
        s.upload_to_library(&file, Some(link.asset.clone()), None, true);
        settle(&mut s, &ctx);
        let up = f.state.lock().unwrap()["assets"][&link.asset]["svg"].as_str().unwrap().to_string();
        assert!(!up.to_lowercase().contains("abcdef"), "unsaved changes stayed here");
        assert_eq!(s.library.links().get(&file).unwrap().sum, sum_of(&file));
        assert_eq!(s.library.links().get(&file).unwrap().etag, "e3");
        assert!(s.save(None));
        settle(&mut s, &ctx);

        // Another computer opens it: a copy of its own, linked, in a tab.
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let mut other = signed_in(&f, &elsewhere, None);
        other.open_library();
        settle(&mut other, &ctx);
        let item = other.library.items.clone().unwrap()[0].clone();
        let device = other.library_device().unwrap();
        other.library_job(device, Job::Open(item));
        settle(&mut other, &ctx);
        let copy = other.doc.path.clone().expect("opened from a file");
        assert!(copy.starts_with(elsewhere.join("copies")), "{}", copy.display());
        // (As last saved here: the color saved after the upload above.)
        assert!(other.doc.shapes.iter().any(|sh| sh.color == [0xab, 0xcd, 0xef]));
        // It saves there: version 3.
        assert!(other.save(None));
        settle(&mut other, &ctx);
        assert_eq!(other.library.links().get(&copy).unwrap().etag, "e5");

        // Back here, a save of the old version: asked, not written over.
        assert!(s.save(None));
        settle(&mut s, &ctx);
        assert_eq!(
            s.library.conflict,
            Some(Conflict { file: file.clone(), asset: link.asset.clone(), theirs: None })
        );
        // Keep Mine: up it goes, over theirs.
        s.library.conflict = None;
        s.upload_to_library(&file, Some(link.asset.clone()), None, true);
        settle(&mut s, &ctx);
        assert_eq!(s.library.links().get(&file).unwrap().etag, "e6");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Which to keep is asked only when both changed, and neither is
    /// thrown away: changed only here, yours goes up; theirs chosen, yours
    /// is kept beside it; yours chosen, it goes up over theirs.
    #[test]
    fn local_and_cloud_changes_are_reconciled_without_losing_either() {
        let f = fake();
        let dir = std::env::temp_dir().join(format!("zigzag-my-designs-both-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("badge.svg");
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"), &file).unwrap();
        let ctx = egui::Context::default();
        let has = |s: &Studio, c: [u8; 3]| s.doc.shapes.iter().any(|sh| sh.color == c);
        let up = |f: &Fake, asset: &str| f.state.lock().unwrap()["assets"][asset]["svg"].as_str().unwrap().to_lowercase();
        let recolor = |s: &mut Studio, hex: &str| {
            assert!(!s.run_mcp_call("set_object", &json!({ "object": 0, "color": hex })).is_error);
        };
        let mut s = signed_in(&f, &dir, Some(file.clone()));
        s.save_to_library();
        settle(&mut s, &ctx);
        let asset = s.library.links().get(&file).unwrap().asset.clone();

        // Another computer opens it, then saves while offline (the file
        // only, nothing goes up).
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let mut other = signed_in(&f, &elsewhere, None);
        other.open_library();
        settle(&mut other, &ctx);
        let item = other.library.items.clone().unwrap()[0].clone();
        let device = other.library_device().unwrap();
        other.library_job(device.clone(), Job::Open(item.clone()));
        settle(&mut other, &ctx);
        let copy = other.doc.path.clone().unwrap();
        recolor(&mut other, "#111111");
        other.doc.save(None).unwrap();
        other.modified = false;
        // Opened from the cloud again, unchanged there: the offline save
        // is kept, not written over, and goes up.
        other.library_job(device.clone(), Job::Open(item.clone()));
        settle(&mut other, &ctx);
        assert!(other.library.conflict.is_none());
        assert!(has(&other, [0x11, 0x11, 0x11]), "the offline save is kept");
        assert_eq!(other.library.links().get(&copy).unwrap().etag, "e2");
        assert!(up(&f, &asset).contains("111111"));

        // Back on the first computer, a save of the old version: refused,
        // and theirs chosen. Yours is kept beside it, in a tab.
        recolor(&mut s, "#222222");
        assert!(s.save(None));
        settle(&mut s, &ctx);
        let c = s.library.conflict.take().expect("asked");
        assert!(c.theirs.is_none());
        s.resolve_conflict(c, false);
        settle(&mut s, &ctx);
        let aside = dir.join("badge (this computer).svg");
        assert!(std::fs::read_to_string(&aside).unwrap().to_lowercase().contains("222222"), "yours is kept");
        assert!(s.tab_with_path(&aside).is_some(), "in a tab of its own");
        assert_eq!(s.doc.path.as_deref(), Some(file.as_path()), "theirs in front");
        assert!(has(&s, [0x11, 0x11, 0x11]) && !s.modified);
        assert_eq!(s.library.links().get(&file).unwrap().etag, "e2");

        // Changed on both: unsaved here, saved from the first computer.
        recolor(&mut other, "#333333");
        recolor(&mut s, "#444444");
        assert!(s.save(None));
        settle(&mut s, &ctx);
        assert_eq!(s.library.links().get(&file).unwrap().etag, "e3");
        other.library_job(device, Job::Open(item));
        settle(&mut other, &ctx);
        let c = other.library.conflict.take().expect("asked, not chosen for you");
        assert!(c.theirs.is_some());
        assert!(has(&other, [0x33, 0x33, 0x33]), "nothing changed while asking");
        // Yours: kept in its tab, and its save goes up over theirs.
        other.resolve_conflict(c, true);
        assert!(has(&other, [0x33, 0x33, 0x33]) && other.modified);
        assert!(other.save(None));
        settle(&mut other, &ctx);
        assert!(other.library.conflict.is_none(), "not asked again");
        assert_eq!(other.library.links().get(&copy).unwrap().etag, "e4");
        assert!(up(&f, &asset).contains("333333"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn signed_out_save_to_my_designs_asks_to_sign_in() {
        let mut s = Studio::with_file(None, None);
        s.save_to_library();
        assert!(s.settings_ui.open);
        assert_eq!(s.settings_ui.section, crate::settings::Section::Account);
        assert_eq!(s.library.busy, 0);
    }

    #[test]
    fn links_are_kept_and_a_deleted_designs_are_forgotten() {
        let file = std::env::temp_dir().join(format!("zigzag-my-designs-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut l = Links::at(Some(file.clone()));
        l.set(Path::new("/x/a.svg"), "a1", "e1");
        l.set(Path::new("/x/b.svg"), "a2", "e7");
        let back = Links::at(Some(file.clone()));
        assert_eq!(back.get(Path::new("/x/b.svg")).map(|l| (l.asset.as_str(), l.etag.as_str())), Some(("a2", "e7")));
        l.forget_asset("a1");
        assert!(Links::at(Some(file.clone())).get(Path::new("/x/a.svg")).is_none());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_copy_is_named_safely_in_a_folder_of_its_own() {
        let root = Path::new("/r");
        assert_eq!(copy_path(root, "abc-1", "Camp badge"), Path::new("/r/abc-1/Camp badge.svg"));
        assert_eq!(copy_path(root, "../x", "../../etc/passwd"), Path::new("/r/x/_.._etc_passwd.svg"));
        assert_eq!(copy_path(root, "a", "///"), Path::new("/r/a/___.svg"));
        assert_eq!(copy_path(root, "a", ""), Path::new("/r/a/Design.svg"));
    }

    #[test]
    fn only_designs_with_content_are_listed() {
        let v = json!({ "assets": [
            { "id": "1", "name": "A", "kind": "design", "format": "svg", "etag": "e", "access": "public", "hasPreview": true },
            { "id": "2", "name": "B", "kind": "machine", "format": "pes", "etag": "e" },
            { "id": "3", "name": "C", "kind": "design", "format": "svg", "etag": null },
        ]});
        let items = parse_list(&v);
        assert_eq!(items.len(), 1);
        assert!(items[0].shared && items[0].has_preview);
    }
}
