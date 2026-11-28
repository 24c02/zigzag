//! Sending a design to a machine plugged into the computer by its USB
//! cable. Brother's home and PR machines (and Baby Lock's, which Brother
//! makes) show up as a drive when connected: the design is written at its
//! top, in the machine's format, flushed before the send counts as done,
//! and the machine can then be ejected. (A USB stick is Export's: only
//! drives that say they're a machine are listed. Machines of other makers
//! connect by USB only through their makers' own programs.)
//!
//! Drives are found with each system's own tools, as the rest of ZigZag
//! uses `curl`: `diskutil` on a Mac (USB or SD only, not disk images or
//! the startup disk), the removable drives PowerShell lists on Windows,
//! and the mounts under `/media` and `/run/media` on Linux. A drive is a
//! machine when its device's name (the maker and model it reports over
//! USB) names one of [`MAKERS`]. That rule hasn't been tried with a real
//! machine plugged in yet.

use anyhow::{Context, Result, anyhow, bail};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

/// A drive to send to.
#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    /// Where it's mounted (`/Volumes/NO NAME`, `E:\`).
    pub path: PathBuf,
    /// Its name as the system shows it.
    pub name: String,
    /// Free space, bytes, if known.
    pub free: Option<u64>,
    /// The device's own name: the maker and model it reports ("Brother
    /// PE-770 Media").
    pub device: String,
}

/// The makers whose machines show up as a drive on a USB cable, as their
/// devices name them (any case).
pub const MAKERS: [&str; 3] = ["brother", "baby lock", "babylock"];

impl Drive {
    /// It's a machine, not a stick: its device names a maker in [`MAKERS`].
    pub fn is_machine(&self) -> bool {
        let d = self.device.to_ascii_lowercase();
        MAKERS.iter().any(|m| d.contains(m))
    }
}

/// Finding and ejecting drives: [`System`] for real, [`SimDrives`] for
/// tests.
pub trait Drives: Send + Sync {
    fn list(&self) -> Vec<Drive>;
    fn eject(&self, drive: &Path) -> Result<()>;
    /// What's mounted, as a number that changes when a drive is plugged in
    /// or pulled out, where that's cheap to tell (no program run, nothing
    /// asked of the drives themselves): a list made when it was the same
    /// still stands. None where it isn't known, and drives are listed to
    /// find out.
    fn mounted(&self) -> Option<u64> {
        None
    }
}

/// The names in a folder, as one number (their order doesn't matter).
fn names_in(dirs: &[PathBuf]) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let mut names: Vec<std::ffi::OsString> = Vec::new();
    let mut any = false;
    for d in dirs {
        if let Ok(dir) = std::fs::read_dir(d) {
            any = true;
            names.extend(dir.flatten().map(|e| e.path().into_os_string()));
        }
    }
    if !any {
        return None;
    }
    names.sort();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    names.hash(&mut h);
    Some(h.finish())
}

/// The drives this computer has plugged in.
pub struct System;

impl Drives for System {
    fn list(&self) -> Vec<Drive> {
        let mut v = if cfg!(target_os = "macos") {
            mac_drives()
        } else if cfg!(windows) {
            windows_drives()
        } else {
            linux_drives()
        };
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    fn mounted(&self) -> Option<u64> {
        if cfg!(target_os = "macos") {
            // (The folder's own names: none of the volumes is touched.)
            names_in(&[PathBuf::from("/Volumes")])
        } else if cfg!(windows) {
            // (Not known without asking PowerShell, which is the cost.)
            None
        } else {
            use std::hash::{Hash, Hasher};
            let mounts = std::fs::read_to_string("/proc/mounts").ok()?;
            let mut h = std::collections::hash_map::DefaultHasher::new();
            mounts.hash(&mut h);
            Some(h.finish())
        }
    }

    fn eject(&self, drive: &Path) -> Result<()> {
        let path = drive.to_string_lossy().to_string();
        let out = if cfg!(target_os = "macos") {
            quiet(Command::new("diskutil").args(["eject", &path])).output()
        } else if cfg!(windows) {
            let letter = path.trim_end_matches(['\\', '/']).to_string();
            quiet(Command::new("powershell").args([
                "-NoProfile",
                "-Command",
                &format!(
                    "(New-Object -ComObject Shell.Application).Namespace(17).ParseName('{}').InvokeVerb('Eject')",
                    letter.replace('\'', "")
                ),
            ]))
            .output()
        } else {
            // (`umount` when there's no `gio`, or it couldn't.)
            match quiet(Command::new("gio").args(["mount", "-e", &path])).output() {
                Ok(o) if o.status.success() => Ok(o),
                _ => quiet(Command::new("umount").arg(&path)).output(),
            }
        }
        .with_context(|| format!("ejecting {path}"))?;
        if !out.status.success() {
            let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
            bail!(
                "couldn't eject it{}",
                if why.is_empty() {
                    String::new()
                } else {
                    format!(" ({why})")
                }
            );
        }
        Ok(())
    }
}

/// A command's output, if it ends within `limit` (else it's stopped).
fn output_within(c: &mut Command, limit: std::time::Duration) -> Option<std::process::Output> {
    use std::io::Read;
    let mut child = c
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    // (Read as it comes, so a full pipe never stalls it.)
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = stdout.read_to_end(&mut b);
        b
    });
    let until = std::time::Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if std::time::Instant::now() < until => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            _ => {
                // (Not waited on for long: one stuck on a dead share may not
                // even end when told to.)
                let _ = child.kill();
                for _ in 0..50 {
                    if !matches!(child.try_wait(), Ok(None)) {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                return None;
            }
        }
    };
    Some(std::process::Output {
        status,
        stdout: reader.join().ok()?,
        stderr: Vec::new(),
    })
}

/// No console window flashing up on Windows.
fn quiet(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// A Mac's: the volumes under `/Volumes` on USB or an SD card.
fn mac_drives() -> Vec<Drive> {
    let Ok(dir) = std::fs::read_dir("/Volumes") else {
        return Vec::new();
    };
    let mut v = Vec::new();
    for e in dir.flatten() {
        let path = e.path();
        // (The startup disk is a link to `/`: read as a link, not followed,
        // so a network share that stopped answering can't hold this up.)
        if e.file_type().is_ok_and(|t| t.is_symlink())
            && std::fs::read_link(&path).is_ok_and(|p| p == Path::new("/"))
        {
            continue;
        }
        // (Nor can `diskutil` asking about one: it's given a few seconds.)
        let Some(out) = output_within(
            Command::new("diskutil").arg("info").arg("-plist").arg(&path),
            std::time::Duration::from_secs(5),
        ) else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        let plist = String::from_utf8_lossy(&out.stdout);
        let bus = plist_string(&plist, "BusProtocol").unwrap_or_default();
        if !matches!(bus.as_str(), "USB" | "Secure Digital") {
            continue;
        }
        v.push(Drive {
            name: plist_string(&plist, "VolumeName")
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| e.file_name().to_string_lossy().into_owned()),
            free: plist_integer(&plist, "APFSContainerFree")
                .or_else(|| plist_integer(&plist, "FreeSpace"))
                .or_else(|| free_space(&path)),
            device: [
                plist_string(&plist, "MediaName"),
                plist_string(&plist, "IORegistryEntryName"),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" "),
            path,
        });
    }
    v
}

/// `<key>name</key><string>…</string>` in a plist.
fn plist_string(plist: &str, key: &str) -> Option<String> {
    let at = plist.find(&format!("<key>{key}</key>"))?;
    let rest = &plist[at..];
    let s = rest.find("<string>")? + "<string>".len();
    // (Only if it's this key's value, not a later one's.)
    if rest[..s].matches("<key>").count() > 1 {
        return None;
    }
    let e = rest[s..].find("</string>")? + s;
    Some(rest[s..e].trim().to_string())
}

/// `<key>name</key><integer>…</integer>` in a plist.
fn plist_integer(plist: &str, key: &str) -> Option<u64> {
    let at = plist.find(&format!("<key>{key}</key>"))?;
    let rest = &plist[at..];
    let s = rest.find("<integer>")? + "<integer>".len();
    if rest[..s].matches("<key>").count() > 1 {
        return None;
    }
    let e = rest[s..].find("</integer>")? + s;
    rest[s..e].trim().parse().ok()
}

/// Free space by `df`, where there's one.
fn free_space(path: &Path) -> Option<u64> {
    let out = Command::new("df").arg("-Pk").arg(path).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().nth(1)?;
    let kb: u64 = line.split_whitespace().nth(3)?.parse().ok()?;
    Some(kb * 1024)
}

/// Windows: the removable drives (type 2), by PowerShell.
fn windows_drives() -> Vec<Drive> {
    let Ok(out) = quiet(Command::new("powershell").args([
        "-NoProfile",
        "-Command",
        "Get-Volume | Where-Object { $_.DriveType -eq 'Removable' -and $_.DriveLetter } | ForEach-Object { $d = Get-Partition -DriveLetter $_.DriveLetter | Get-Disk; \"$($_.DriveLetter):|$($_.FileSystemLabel)|$($_.SizeRemaining)|$($d.FriendlyName) $($d.Manufacturer)\" }",
    ]))
    .output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut f = l.trim().split('|');
            let id = f.next()?.trim();
            if id.is_empty() {
                return None;
            }
            let name = f.next().unwrap_or("").trim();
            let free = f.next().and_then(|s| s.trim().parse().ok());
            let device = f.next().unwrap_or("").trim().to_string();
            Some(Drive {
                device,
                path: PathBuf::from(format!("{id}\\")),
                name: if name.is_empty() {
                    format!("USB drive ({id})")
                } else {
                    format!("{name} ({id})")
                },
                free,
            })
        })
        .collect()
}

/// Linux: what's mounted under `/media` and `/run/media` (where desktops
/// mount removable drives).
fn linux_drives() -> Vec<Drive> {
    let user = std::env::var("USER").unwrap_or_default();
    let mut roots = vec![PathBuf::from("/media"), PathBuf::from("/run/media")];
    if !user.is_empty() {
        roots.insert(0, PathBuf::from("/media").join(&user));
        roots.insert(1, PathBuf::from("/run/media").join(&user));
    }
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    // (Each mount point with its device: `/dev/sdb1`.)
    let mounted: Vec<(String, String)> = mounts
        .lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            Some((f.next()?.to_string(), f.next()?.replace("\\040", " ")))
        })
        .collect();
    let mut v: Vec<Drive> = Vec::new();
    for root in roots {
        let Ok(dir) = std::fs::read_dir(&root) else {
            continue;
        };
        for e in dir.flatten() {
            let path = e.path();
            let Some((dev, _)) = mounted.iter().find(|m| Path::new(&m.1) == path) else {
                continue;
            };
            if v.iter().any(|d| d.path == path) {
                continue;
            }
            v.push(Drive {
                name: e.file_name().to_string_lossy().into_owned(),
                free: free_space(&path),
                device: linux_device(dev),
                path,
            });
        }
    }
    v
}

/// A Linux block device's vendor and model, from `/sys` (`/dev/sdb1`: the
/// disk `sdb`'s).
fn linux_device(dev: &str) -> String {
    let disk = linux_disk(dev);
    ["vendor", "model"]
        .iter()
        .filter_map(|f| std::fs::read_to_string(format!("/sys/block/{disk}/device/{f}")).ok())
        .map(|s| s.trim().to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The disk a partition is on: `/dev/sdb1` → `sdb`, `/dev/mmcblk0p1` →
/// `mmcblk0`, `/dev/nvme0n1p2` → `nvme0n1` (a disk whose name ends in a
/// digit numbers its partitions after a `p`).
fn linux_disk(dev: &str) -> &str {
    let name = dev.trim_start_matches("/dev/");
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit());
    match base.strip_suffix('p') {
        Some(d) if d.ends_with(|c: char| c.is_ascii_digit()) => d,
        _ if base.is_empty() => name,
        _ => base,
    }
}

/// A file name machines read: ASCII letters, digits, dashes and
/// underscores (others become dashes), at most 24 characters, and never
/// empty. (Older machines show long names cut short, and some don't read
/// other characters at all.)
pub fn machine_name(stem: &str) -> String {
    let mut s: String = stem
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    let s: String = s.trim_matches('-').chars().take(24).collect();
    if s.is_empty() { "design".into() } else { s }
}

/// What was written.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    pub files: Vec<PathBuf>,
}

/// Write the design's files to the top of `drive`: `files` are
/// (extension, bytes), the first the machine file. Named `stem`, or
/// `stem-2`, `stem-3`… if a design by that name is there already (never
/// written over). Each is flushed to the drive before this returns.
pub fn send(drive: &Path, stem: &str, files: &[(&str, Vec<u8>)]) -> Result<Written> {
    if !drive.is_dir() {
        bail!("the drive {} isn't there any more", drive.display());
    }
    let total: u64 = files.iter().map(|f| f.1.len() as u64).sum();
    if let Some(free) = free_space(drive)
        && free < total
    {
        bail!("the drive is full ({} free)", super::wlan::bytes(free));
    }
    let base = machine_name(stem);
    let taken = |s: &str| {
        files
            .iter()
            .any(|(e, _)| drive.join(format!("{s}.{e}")).exists())
    };
    let mut name = base.clone();
    let mut k = 2;
    while taken(&name) {
        name = format!("{base}-{k}");
        k += 1;
        if k > 999 {
            bail!("the drive already has a thousand designs called {base}");
        }
    }
    let mut written = Vec::new();
    for (ext, bytes) in files {
        let path = drive.join(format!("{name}.{ext}"));
        let mut f = std::fs::File::create(&path)
            .with_context(|| format!("couldn't write to {}", drive.display()))?;
        f.write_all(bytes)?;
        // (On the drive itself, not in a cache, before it's pulled out.)
        f.sync_all()?;
        written.push(path);
    }
    Ok(Written { files: written })
}

/// Drives for tests and the studio's development builds: folders that
/// stand in for plugged-in drives. Clones share them.
#[derive(Clone, Default)]
pub struct SimDrives(Arc<Mutex<Vec<Drive>>>);

impl SimDrives {
    pub fn new() -> SimDrives {
        SimDrives::default()
    }

    /// "Plug in" the folder `path` as a drive called `name`, whose device
    /// is `device` ("Brother PE-770" for a machine, "SanDisk" for a stick).
    pub fn plug(&self, path: &Path, name: &str, device: &str) {
        let _ = std::fs::create_dir_all(path);
        self.0.lock().unwrap().push(Drive {
            path: path.to_path_buf(),
            name: name.into(),
            free: None,
            device: device.into(),
        });
    }
}

impl Drives for SimDrives {
    fn list(&self) -> Vec<Drive> {
        self.0.lock().unwrap().clone()
    }

    fn mounted(&self) -> Option<u64> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for d in self.0.lock().unwrap().iter() {
            d.path.hash(&mut h);
        }
        Some(h.finish())
    }

    fn eject(&self, drive: &Path) -> Result<()> {
        let mut v = self.0.lock().unwrap();
        let before = v.len();
        v.retain(|d| d.path != drive);
        if v.len() == before {
            return Err(anyhow!("no drive at {}", drive.display()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_partition_is_on_its_disk() {
        use super::linux_disk;
        assert_eq!(linux_disk("/dev/sdb1"), "sdb");
        assert_eq!(linux_disk("/dev/sdb"), "sdb");
        assert_eq!(linux_disk("/dev/mmcblk0p1"), "mmcblk0");
        assert_eq!(linux_disk("/dev/nvme0n1p12"), "nvme0n1");
        assert_eq!(linux_disk("/dev/sdp1"), "sdp");
    }

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("zigzag-usb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn names_are_ones_machines_read() {
        assert_eq!(machine_name("Rosé badge (v2)"), "Ros-badge-v2");
        assert_eq!(machine_name("   "), "design");
        assert_eq!(machine_name("a".repeat(40).as_str()).len(), 24);
    }

    #[test]
    fn writes_at_the_top_with_its_companions_and_never_over_another() {
        let drive = scratch("send");
        let files = [("exp", b"stitches".to_vec()), ("inf", b"colors".to_vec())];
        let w = send(&drive, "Badge", &files).unwrap();
        assert_eq!(
            w.files,
            vec![drive.join("Badge.exp"), drive.join("Badge.inf")]
        );
        assert_eq!(std::fs::read(drive.join("Badge.inf")).unwrap(), b"colors");
        let w = send(&drive, "Badge", &files).unwrap();
        assert_eq!(w.files[0], drive.join("Badge-2.exp"));
        // (A name taken by either file is taken.)
        std::fs::write(drive.join("Badge-3.inf"), b"x").unwrap();
        let w = send(&drive, "Badge", &files).unwrap();
        assert_eq!(w.files[0], drive.join("Badge-4.exp"));
        assert!(send(&drive.join("gone"), "Badge", &files).is_err());
        let _ = std::fs::remove_dir_all(&drive);
    }

    #[test]
    fn a_folders_names_change_when_a_drive_comes_or_goes() {
        let d = scratch("mounted");
        let before = names_in(&[d.clone()]).unwrap();
        assert_eq!(names_in(&[d.clone()]), Some(before), "the same while nothing changes");
        std::fs::create_dir(d.join("NO NAME")).unwrap();
        let plugged = names_in(&[d.clone()]).unwrap();
        assert_ne!(plugged, before);
        std::fs::remove_dir(d.join("NO NAME")).unwrap();
        assert_eq!(names_in(&[d.clone()]), Some(before));
        assert_eq!(names_in(&[d.join("gone")]), None, "not known");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn simulated_drives_plug_and_eject() {
        let d = SimDrives::new();
        let p = scratch("sim");
        d.plug(&p, "NO NAME", "SanDisk Cruzer");
        assert_eq!(d.list()[0].name, "NO NAME");
        assert!(!d.list()[0].is_machine(), "a stick");
        d.eject(&p).unwrap();
        assert!(d.list().is_empty());
        assert!(d.eject(&p).is_err());
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn a_machine_is_told_from_a_stick_by_its_maker() {
        let d = |device: &str| Drive {
            path: PathBuf::from("/Volumes/X"),
            name: "X".into(),
            free: None,
            device: device.into(),
        };
        assert!(d("BROTHER  PE-770 Media").is_machine());
        assert!(d("Baby Lock Flare").is_machine());
        assert!(!d("SanDisk Cruzer Media").is_machine());
        assert!(!d("").is_machine());
    }

    #[test]
    fn reads_a_macs_disk_info() {
        let plist = "<dict><key>BusProtocol</key><string>USB</string>\
            <key>FreeSpace</key><integer>1024</integer>\
            <key>VolumeName</key><string>NO NAME</string></dict>";
        assert_eq!(plist_string(plist, "BusProtocol").as_deref(), Some("USB"));
        assert_eq!(plist_integer(plist, "FreeSpace"), Some(1024));
        assert_eq!(plist_string(plist, "Missing"), None);
        // (A key with no string of its own isn't given the next key's.)
        let p2 = "<key>A</key><true/><key>B</key><string>x</string>";
        assert_eq!(plist_string(p2, "A"), None);
    }
}
