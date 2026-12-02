//! Writing a file whole or not at all.
//!
//! `std::fs::write` empties the file first: a crash, a full disk or a pulled
//! drive part-way leaves a design cut short with the old one already gone.
//! [`write`] puts the new bytes in a temporary file beside the old one and
//! swaps it in only once they're on disk.

use std::path::{Path, PathBuf};

/// Replace `path` with `bytes`, or leave it as it was.
///
/// The file keeps its permissions (and on a Mac its Finder tags, comment
/// and the date it was made), and a symlink keeps pointing where it did
/// (the file it names is the one replaced). A file that can't be written
/// to (read-only, or locked in the Finder) is refused, though the folder
/// would let another be put in its place. Where a temporary file can't be
/// made beside it (a folder that's read-only around a writable file), the
/// bytes are written straight in, as before.
pub fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(target_arch = "wasm32")]
    {
        std::fs::write(path, bytes)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // A symlink is followed, so the link stays a link.
        let target = match std::fs::canonicalize(path) {
            Ok(target) => target,
            // (A link to a file that isn't there yet: written through,
            // which makes the file. Swapped in, it would take the link's
            // place.)
            Err(_) if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) => {
                return std::fs::write(path, bytes);
            }
            Err(_) => path.to_path_buf(),
        };
        // The swap needs only the folder's leave: the file's own is asked
        // too, as writing into it would have.
        match std::fs::OpenOptions::new().write(true).open(&target) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let mut attempts = 0;
        loop {
            let tmp = temporary(&target);
            match fill(&tmp, &target, bytes) {
                Ok(()) => {
                    return match std::fs::rename(&tmp, &target) {
                        Ok(()) => Ok(()),
                        Err(e) => {
                            let _ = std::fs::remove_file(&tmp);
                            Err(e)
                        }
                    };
                }
                Err(Made::No(e)) if e.kind() == std::io::ErrorKind::AlreadyExists && attempts < 16 => {
                    attempts += 1;
                }
                // Only fall back to direct write when the folder refuses a
                // temporary file (read-only folder around a writable file);
                // on a full disk or I/O error, leave the existing file intact.
                Err(Made::No(e)) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                    return std::fs::write(path, bytes);
                }
                Err(Made::No(e)) => return Err(e),
                Err(Made::Yes(e)) => {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
            }
        }
    }
}

/// Whether the temporary file was made before the write failed.
#[cfg(not(target_arch = "wasm32"))]
enum Made {
    No(std::io::Error),
    Yes(std::io::Error),
}

/// A name beside `target` that nothing else is using: hidden, and this
/// process's own.
#[cfg(not(target_arch = "wasm32"))]
fn temporary(target: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let raw = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // Keep the temporary name well below filesystem NAME_MAX (255 bytes).
    let name = if raw.len() > 128 {
        let mut end = 128;
        while end > 0 && !raw.is_char_boundary(end) {
            end -= 1;
        }
        &raw[..end]
    } else {
        &raw
    };
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    target.with_file_name(format!(".{name}.{}-{n}.tmp", std::process::id()))
}

#[cfg(not(target_arch = "wasm32"))]
fn fill(tmp: &Path, target: &Path, bytes: &[u8]) -> Result<(), Made> {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(tmp)
        .map_err(Made::No)?;
    let old = std::fs::metadata(target).ok();
    if let Some(old) = &old {
        let _ = f.set_permissions(old.permissions());
    }
    f.write_all(bytes).map_err(Made::Yes)?;
    #[cfg(target_os = "macos")]
    if let Some(old) = &old {
        keep_metadata(&f, tmp, target, old);
    }
    // On disk before it takes the old file's place: a power cut right after
    // the rename can't leave an empty file.
    match f.sync_all() {
        Ok(()) => Ok(()),
        // (A volume that has no such thing, as some network shares: it's
        // written as it was before files were swapped in, unsynced.)
        Err(e) if sync_unsupported(&e) => Ok(()),
        Err(e) => Err(Made::Yes(e)),
    }
}

/// Whether a sync failed because the volume can't do one, not because the
/// bytes couldn't be written.
#[cfg(not(target_arch = "wasm32"))]
fn sync_unsupported(e: &std::io::Error) -> bool {
    // (ENOTTY: what a Mac's full sync says where it isn't known.)
    matches!(e.kind(), std::io::ErrorKind::Unsupported | std::io::ErrorKind::InvalidInput)
        || (cfg!(unix) && e.raw_os_error() == Some(25))
}

/// Give the new file what the Finder keeps with the old one, which a file
/// swapped in would lose: its tags, comment and other extended attributes,
/// its access list, and the date it was made. (Whatever can't be kept
/// isn't: the save goes ahead.)
#[cfg(target_os = "macos")]
fn keep_metadata(f: &std::fs::File, tmp: &Path, target: &Path, old: &std::fs::Metadata) {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::os::macos::fs::FileTimesExt;
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn copyfile(from: *const c_char, to: *const c_char, state: *mut c_void, flags: u32) -> c_int;
    }
    // (Not its times or mode, COPYFILE_STAT: it's changed now.)
    const COPYFILE_ACL: u32 = 1 << 0;
    const COPYFILE_XATTR: u32 = 1 << 2;
    if let (Ok(from), Ok(to)) = (
        CString::new(target.as_os_str().as_bytes()),
        CString::new(tmp.as_os_str().as_bytes()),
    ) {
        // SAFETY: both are NUL-terminated paths that outlive the call, and
        // a null state is allowed.
        unsafe {
            copyfile(from.as_ptr(), to.as_ptr(), std::ptr::null_mut(), COPYFILE_ACL | COPYFILE_XATTR);
        }
    }
    if let Ok(made) = old.created() {
        let _ = f.set_times(std::fs::FileTimes::new().set_created(made));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("zigzag-safe-write-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_write_replaces_the_file_and_leaves_nothing_else() {
        let d = dir("replace");
        let f = d.join("design.svg");
        write(&f, b"one").unwrap();
        write(&f, b"two").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no temporary file left");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_write_that_fails_leaves_the_old_file() {
        let d = dir("fails");
        // (A folder where the file should be: the swap can't happen.)
        let f = d.join("design.svg");
        std::fs::create_dir_all(f.join("inside")).unwrap();
        assert!(write(&f, b"new").is_err());
        assert!(f.join("inside").is_dir());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no temporary file left");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_stays_a_link_and_the_file_keeps_its_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("link");
        let (real, link) = (d.join("real.svg"), d.join("link.svg"));
        std::fs::write(&real, b"one").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write(&link, b"two").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(&real).unwrap(), b"two");
        assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o640);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A file that can't be written to isn't replaced, though its folder
    /// would allow it; and a link to a file that isn't there makes it.
    #[cfg(unix)]
    #[test]
    fn a_read_only_file_is_refused_and_a_dangling_link_is_written_through() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("read-only");
        let f = d.join("master.svg");
        std::fs::write(&f, b"one").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o444)).unwrap();
        // (Root may write to anything: nothing to refuse.)
        if std::fs::OpenOptions::new().write(true).open(&f).is_err() {
            let e = write(&f, b"two").unwrap_err();
            assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied);
            assert_eq!(std::fs::read(&f).unwrap(), b"one");
            assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no temporary file left");
        }
        let (real, link) = (d.join("later.svg"), d.join("link.svg"));
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write(&link, b"two").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(&real).unwrap(), b"two");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// What the Finder keeps with a file stays with it through a save: its
    /// tags and comment (extended attributes) and the date it was made.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_saved_file_keeps_its_tags_and_the_date_it_was_made() {
        let d = dir("tags");
        let f = d.join("logo.svg");
        std::fs::write(&f, b"one").unwrap();
        let xattr = |args: &[&str]| {
            std::process::Command::new("/usr/bin/xattr").args(args).arg(&f).output().unwrap()
        };
        assert!(xattr(&["-w", "diy.zigzag.test", "kept"]).status.success());
        let made = std::fs::metadata(&f).unwrap().created().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        write(&f, b"two").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        let out = xattr(&["-p", "diy.zigzag.test"]);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "kept");
        let after = std::fs::metadata(&f).unwrap();
        assert_eq!(after.created().unwrap(), made);
        assert!(after.modified().unwrap() > made, "but it's changed now");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_long_filename_still_writes_atomically() {
        let d = dir("longname");
        let f = d.join(format!("{}.svg", "a".repeat(220)));
        write(&f, b"one").unwrap();
        write(&f, b"two").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no temporary file left");
        let _ = std::fs::remove_dir_all(&d);
    }
}
