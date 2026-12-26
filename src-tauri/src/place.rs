//! Giving a file its place without ever taking another one's.
//!
//! `std::fs::rename` replaces whatever has the new name. Looking first and
//! renaming then leaves a gap, and with a large copy in between that gap is
//! minutes long. So the look is part of the rename here: it fails when the name
//! is taken, and the next free one is tried.
//!
//! Also what a plain copy leaves behind: Finder tags, extended attributes and
//! the other streams of a file (`carry_extras`).

use std::io;
use std::path::{Path, PathBuf};

/// The rename failed because the two places are on different drives.
pub fn other_drive(e: &io::Error) -> bool {
    e.raw_os_error() == Some(if cfg!(windows) { 17 } else { 18 })
}

/// Rename `from` to `to`, or fail with `AlreadyExists` when there is something.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        extern "system" {
            fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        }
        let (a, b) = (wide(from), wide(to));
        // SAFETY: two strings that end in a zero and live through the call. No
        // flags: neither replace what is there nor copy to another drive.
        if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 0) } != 0 {
            return Ok(());
        }
        Err(io::Error::last_os_error())
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other);
        let (a, b) = (c(from)?, c(to)?);
        // SAFETY: two strings that end in a zero and live through the call.
        #[cfg(target_os = "macos")]
        let done = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) };
        // SAFETY: as above.
        #[cfg(not(target_os = "macos"))]
        let done = unsafe { libc::syscall(libc::SYS_renameat2, libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), 1u32) };
        if done == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        // Some drives (FAT and exFAT on a Mac, network drives) don't know this
        // kind of rename. Then look first, as close to it as can be.
        if [libc::ENOTSUP, libc::EINVAL, libc::ENOSYS, libc::EOPNOTSUPP].contains(&e.raw_os_error().unwrap_or(0)) {
            if to.symlink_metadata().is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            return std::fs::rename(from, to);
        }
        Err(e)
    }
}

/// Is the file held by somebody who is reading it? Only Windows minds.
pub fn in_use(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33))
}

/// `path`, or with " (2)", " (3)", … before the ending when that is `taken`.
pub fn free_name(path: PathBuf, taken: &dyn Fn(&Path) -> bool) -> PathBuf {
    if !taken(&path) {
        return path;
    }
    let parent = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = path.extension().map(|e| e.to_string_lossy().to_string());
    let mut n = 2;
    loop {
        let name = match &ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        let cand = parent.join(name);
        if !taken(&cand) {
            return cand;
        }
        n += 1;
    }
}

/// Put `from` at `wanted`, or at the next free name. Where it is now.
pub fn put(from: &Path, wanted: &Path, taken: &dyn Fn(&Path) -> bool) -> io::Result<PathBuf> {
    let mut lost = Vec::new();
    loop {
        let to = free_name(wanted.to_path_buf(), &|p| p.exists() || taken(p) || lost.iter().any(|l| l == p));
        match rename_new(from, &to) {
            // Somebody was quicker (or something is there that `exists` doesn't
            // see, like a link to nowhere).
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && lost.len() < 1000 => lost.push(to),
            done => return done.map(|_| to),
        }
    }
}

/// A path for Windows itself: long ones need the `\\?\` in front.
#[cfg(windows)]
fn wide(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    let s = p.to_string_lossy();
    let long = p.as_os_str().len() >= 240 && !s.starts_with(r"\\?\");
    let full = match (long, s.strip_prefix(r"\\")) {
        (false, _) => p.as_os_str().to_os_string(),
        (true, Some(share)) => format!(r"\\?\UNC\{}", share.replace('/', r"\")).into(),
        (true, None) => format!(r"\\?\{}", s.replace('/', r"\")).into(),
    };
    full.encode_wide().chain(Some(0)).collect()
}

/// What a copy of the bytes leaves behind, brought along: on a Mac the Finder's
/// tags and the other extended attributes, on Windows the file's other streams.
/// What couldn't be kept is named in the error; what nobody would miss isn't.
/// Before the copy gets its times: writing these changes them.
pub fn carry_extras(from: &Path, to: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut lost = Vec::new();
        for name in streams(from) {
            let at = |p: &Path| {
                let mut s = p.as_os_str().to_os_string();
                s.push(format!(":{name}"));
                PathBuf::from(s)
            };
            let copy = || -> io::Result<()> {
                let mut a = std::fs::File::open(at(from))?;
                let mut b = std::fs::File::create(at(to))?;
                io::copy(&mut a, &mut b)?;
                Ok(())
            };
            if copy().is_err() && !unimportant(&name) {
                lost.push(name);
            }
        }
        if lost.is_empty() { Ok(()) } else { Err(lost.join(", ")) }
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|e| e.to_string());
        let (a, b) = (c(from)?, c(to)?);
        // SAFETY: two strings that end in a zero and live through the call; no
        // state is passed. Where a drive has no place for these, macOS puts them
        // into a file `._name` beside it.
        let done = unsafe { libc::copyfile(a.as_ptr(), b.as_ptr(), std::ptr::null_mut(), libc::COPYFILE_XATTR) };
        if done == 0 {
            return Ok(());
        }
        let missed: Vec<String> = attributes(&a).into_iter().filter(|n| !unimportant(n)).collect();
        if missed.is_empty() { Ok(()) } else { Err(missed.join(", ")) }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (from, to);
        Ok(())
    }
}

/// Notes the system or a sync program made for itself.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn unimportant(name: &str) -> bool {
    let n = name.to_lowercase();
    ["zone.identifier", "smartscreen", "encryptable"].contains(&n.as_str())
        || ["com.dropbox.", "com.apple.quarantine", "com.apple.lastuseddate", "com.apple.provenance", "com.apple.macl", "com.apple.metadata:kmditemwherefroms", "com.apple.metadata:kmditemdownloadeddate", "com.google.drivefs", "ms-properties"]
            .iter()
            .any(|p| n.starts_with(p))
}

/// The names of a file's streams besides its contents. None on drives that have
/// no such thing.
#[cfg(windows)]
fn streams(p: &Path) -> Vec<String> {
    use std::ffi::c_void;
    #[repr(C)]
    struct Found {
        size: i64,
        name: [u16; 296],
    }
    extern "system" {
        fn FindFirstStreamW(name: *const u16, level: i32, data: *mut Found, flags: u32) -> *mut c_void;
        fn FindNextStreamW(search: *mut c_void, data: *mut Found) -> i32;
        fn FindClose(search: *mut c_void) -> i32;
    }
    let mut out = Vec::new();
    let mut found = Found { size: 0, name: [0; 296] };
    let path = wide(p);
    // SAFETY: `found` has the layout of WIN32_FIND_STREAM_DATA (MAX_PATH + 36
    // characters), the path ends in a zero, and the search is closed.
    unsafe {
        let search = FindFirstStreamW(path.as_ptr(), 0, &mut found, 0);
        if search as isize == -1 {
            return out;
        }
        loop {
            let len = found.name.iter().position(|c| *c == 0).unwrap_or(found.name.len());
            // ":Zone.Identifier:$DATA"; the contents themselves are "::$DATA".
            let name = String::from_utf16_lossy(&found.name[..len]);
            if let Some(n) = name.strip_prefix(':').and_then(|n| n.strip_suffix(":$DATA")).filter(|n| !n.is_empty()) {
                out.push(n.to_string());
            }
            if FindNextStreamW(search, &mut found) == 0 {
                break;
            }
        }
        FindClose(search);
    }
    out
}

#[cfg(target_os = "macos")]
fn attributes(p: &std::ffi::CStr) -> Vec<String> {
    // SAFETY: asked for the size first, then given a buffer of that size.
    unsafe {
        let len = libc::listxattr(p.as_ptr(), std::ptr::null_mut(), 0, 0);
        if len <= 0 {
            return Vec::new();
        }
        let mut buf = vec![0u8; len as usize];
        let got = libc::listxattr(p.as_ptr(), buf.as_mut_ptr().cast(), buf.len(), 0);
        buf.truncate(got.max(0) as usize);
        buf.split(|b| *b == 0).filter(|n| !n.is_empty()).map(|n| String::from_utf8_lossy(n).to_string()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("foxcull-place-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_rename_never_replaces() {
        let d = scratch("never");
        let (a, b) = (d.join("a.jpg"), d.join("b.jpg"));
        std::fs::write(&a, b"mine").unwrap();
        std::fs::write(&b, b"theirs").unwrap();
        assert_eq!(rename_new(&a, &b).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!((std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap()), (b"mine".to_vec(), b"theirs".to_vec()));
        rename_new(&a, &d.join("c.jpg")).unwrap();
        assert!(!a.exists() && d.join("c.jpg").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The name was free when it was chosen and isn't any more: the next one.
    #[test]
    fn the_next_free_name_is_taken() {
        let d = scratch("next");
        for (n, b) in [("a.jpg", b"0"), ("in.jpg", b"1"), ("in (2).jpg", b"2")] {
            std::fs::write(d.join(n), b).unwrap();
        }
        // Somebody holds "in (3).jpg" in the catalog: taken as well.
        let to = put(&d.join("a.jpg"), &d.join("in.jpg"), &|p| p.ends_with("in (3).jpg")).unwrap();
        assert_eq!(to, d.join("in (4).jpg"));
        assert_eq!(std::fs::read(&to).unwrap(), b"0");
        assert_eq!(std::fs::read(d.join("in.jpg")).unwrap(), b"1");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Something `exists` can't see still counts: a link that leads nowhere.
    #[cfg(unix)]
    #[test]
    fn a_link_to_nowhere_is_not_replaced() {
        let d = scratch("link");
        std::fs::write(d.join("a.jpg"), b"0").unwrap();
        std::os::unix::fs::symlink(d.join("gone"), d.join("b.jpg")).unwrap();
        assert_eq!(put(&d.join("a.jpg"), &d.join("b.jpg"), &|_| false).unwrap(), d.join("b (2).jpg"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn the_other_streams_come_along() {
        let d = scratch("streams");
        let (a, b) = (d.join("a.jpg"), d.join("b.jpg"));
        std::fs::write(&a, b"photo").unwrap();
        std::fs::write(&b, b"photo").unwrap();
        std::fs::write(d.join("a.jpg:notes"), b"by the lake").unwrap();
        assert_eq!(streams(&a), vec!["notes".to_string()]);
        carry_extras(&a, &b).unwrap();
        assert_eq!(std::fs::read(d.join("b.jpg:notes")).unwrap(), b"by the lake");
        assert_eq!(std::fs::read(&b).unwrap(), b"photo");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn what_nobody_would_miss() {
        assert!(unimportant("Zone.Identifier") && unimportant("com.dropbox.attributes") && unimportant("com.apple.quarantine"));
        assert!(!unimportant("com.apple.metadata:_kMDItemUserTags") && !unimportant("com.apple.ResourceFork") && !unimportant("notes"));
    }
}
