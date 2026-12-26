//! Which drive a file is on, which card that really is, and what the file is
//! called in the drive's catalog.
//!
//! - `root_of`: the drive of a path. No guess when it can't be told.
//! - `number`: the volume's own number. A letter only says which slot a card is
//!   in; two cards take turns in it. Some volumes have none.
//! - `key`: a file's name in the catalog, its path from the drive's root the way
//!   the disk spells it. Windows and macOS find `trip/a.jpg` when it says
//!   `Trip/a.jpg`; a table in a catalog doesn't.
//! - `kept_here`: where this computer keeps the marks of a card it can't write to.

use std::path::{Path, PathBuf};

use parking_lot::{Mutex, RwLock};
use rusqlite::OptionalExtension;

use crate::catalog::Catalog;

/// Held for writing while another drive becomes the open one, so that a job
/// that starts just then doesn't get one drive's root and the other's catalog.
pub(crate) static SWITCH: RwLock<()> = RwLock::new(());

/// The number of the volume that is open, when it has one.
static OPEN: Mutex<Option<String>> = Mutex::new(None);

/// `number` is the volume at the open library's path. Is it another card than
/// the one that was opened there? Not when either has no number: that says
/// nothing.
pub(crate) fn swapped(number: Option<&str>) -> bool {
    differ(OPEN.lock().as_deref(), number)
}

pub(crate) fn opened(number: Option<String>) {
    *OPEN.lock() = number;
}

/// Certainly two volumes.
pub(crate) fn differ(a: Option<&str>, b: Option<&str>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if a != b)
}

// ── the drive of a path ─────────────────────────────────────────────────────

/// The drive or volume root of an absolute path: `C:\`, `\\server\share\`, or
/// `/Volumes/<name>` and `/`. What catalog keys are relative to. Ask it for the
/// path as somebody chose it, not for what `canonicalize` makes of it: that sees
/// through letters which stand for a folder (`subst`) and lands on another drive.
pub(crate) fn root_of(path: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let (share, rest) = match path.strip_prefix(r"\\?\UNC\") {
            Some(rest) => (true, rest),
            None => match path.strip_prefix(r"\\?\") {
                Some(rest) => (false, rest),
                None => match path.strip_prefix(r"\\").or_else(|| path.strip_prefix("//")) {
                    Some(rest) => (true, rest),
                    None => (false, path),
                },
            },
        };
        if share {
            let mut parts = rest.split(['\\', '/']).filter(|p| !p.is_empty());
            let (server, share) = (parts.next()?, parts.next()?);
            return (server != "." && server != "?").then(|| PathBuf::from(format!(r"\\{server}\{share}\")));
        }
        match rest.as_bytes() {
            [c, b':'] | [c, b':', b'\\' | b'/', ..] if c.is_ascii_alphabetic() => Some(PathBuf::from(format!("{}:\\", c.to_ascii_uppercase() as char))),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        if !path.starts_with('/') {
            return None;
        }
        let name = path.strip_prefix("/Volumes/").and_then(|rest| rest.split('/').next()).filter(|n| !n.is_empty());
        Some(name.map_or_else(|| PathBuf::from("/"), |n| PathBuf::from(format!("/Volumes/{n}"))))
    }
}

// ── the volume's number ─────────────────────────────────────────────────────

/// The number the volume at `root` was given when it was formatted. `None` when
/// it has none or doesn't say (network drives, some card readers). Good for
/// telling volumes apart on this computer only: a Mac makes its own out of it.
pub(crate) fn number(root: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        extern "system" {
            fn GetVolumeInformationW(root: *const u16, name: *mut u16, name_len: u32, serial: *mut u32, longest: *mut u32, flags: *mut u32, system: *mut u16, system_len: u32) -> i32;
        }
        let shown = root_of(&root.to_string_lossy())?;
        let path: Vec<u16> = shown.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut serial = 0u32;
        let none: *mut u16 = std::ptr::null_mut();
        // SAFETY: the path ends in a zero, and only the number is asked for.
        let ok = unsafe { GetVolumeInformationW(path.as_ptr(), none, 0, &mut serial, none.cast(), none.cast(), none, 0) };
        (ok != 0 && serial != 0).then(|| format!("{serial:08X}"))
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        // As getattrlist fills it in: the length, then what was asked for.
        const LEN: usize = 4 + 16;
        let path = std::ffi::CString::new(root.as_os_str().as_bytes()).ok()?;
        // SAFETY: zero is a valid value for every field.
        let mut ask: libc::attrlist = unsafe { std::mem::zeroed() };
        ask.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        ask.volattr = libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID;
        let mut got = [0u8; LEN];
        // SAFETY: the path ends in a zero; the answer goes into a buffer of the
        // length that is given with it.
        let failed = unsafe { libc::getattrlist(path.as_ptr(), std::ptr::addr_of_mut!(ask).cast(), got.as_mut_ptr().cast(), LEN, 0) };
        let len = u32::from_ne_bytes([got[0], got[1], got[2], got[3]]) as usize;
        (failed == 0 && len >= LEN && got[4..] != [0; 16]).then(|| got[4..].iter().map(|b| format!("{b:02X}")).collect())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = root;
        None
    }
}

// ── a file's key ────────────────────────────────────────────────────────────

fn slashes(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// The same name but for the case of its letters.
pub(crate) fn same_letters(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// `path` from the drive's root, as the disk spells it. `root` is the drive as
/// it is written, `real` what `canonicalize` makes of it. A folder reached
/// through a link keeps the way it was reached: only letters are put right.
pub(crate) fn key(root: &Path, real: &Path, path: &Path) -> String {
    key_seen(root, real, path, std::fs::canonicalize(path).ok().as_deref())
}

/// `key` when `canonicalize` was asked already.
pub(crate) fn key_seen(root: &Path, real: &Path, path: &Path, seen: Option<&Path>) -> String {
    let given = path.strip_prefix(root).or_else(|_| path.strip_prefix(real)).map(slashes);
    let on_disk = seen.and_then(|s| s.strip_prefix(real).ok()).map(slashes);
    match (given, on_disk) {
        (Ok(g), Some(d)) if same_letters(&g, &d) => d,
        (Ok(g), _) => g,
        (Err(_), Some(d)) => d,
        (Err(_), None) => slashes(path),
    }
}

/// A key as a full path, the way the library shows it.
pub(crate) fn shown(root: &Path, key: &str) -> PathBuf {
    let mut p = root.to_path_buf();
    p.extend(key.split('/').filter(|s| !s.is_empty()));
    p
}

/// `path` with the letters the disk has. As it was when it isn't there.
pub(crate) fn spelled(root: &Path, path: &Path) -> PathBuf {
    match (std::fs::canonicalize(root), std::fs::canonicalize(path)) {
        (Ok(real), Ok(seen)) if path.starts_with(root) || path.starts_with(&real) => shown(root, &key_seen(root, &real, path, Some(&seen))),
        _ => path.to_path_buf(),
    }
}

// ── marks this computer keeps for a card ────────────────────────────────────

pub(crate) const TABLE: &str = "CREATE TABLE IF NOT EXISTS about (key TEXT PRIMARY KEY, value TEXT NOT NULL);";

/// Whose marks are in a catalog this computer keeps?
#[derive(Debug, PartialEq, Clone, Copy)]
enum Fits {
    /// Files that were marked are on this card, as they were then.
    Yes,
    /// It has marks for files that are different here, or not here at all.
    No,
    /// Nothing in it.
    Empty,
    /// Nothing is known about the files that were marked.
    Unknown,
}

fn look(catalog: &Path, root: &Path) -> (Option<String>, Fits) {
    // One that can't be read is left alone: treated as another card's.
    let Ok(c) = Catalog::open(catalog) else { return (None, Fits::No) };
    let owner = c.conn.lock().query_row("SELECT value FROM about WHERE key = 'volume'", [], |r| r.get(0)).optional().unwrap_or(None);
    let marked = c.tracked_rels();
    if marked.is_empty() {
        return (owner, Fits::Empty);
    }
    let stamps = c.stamps();
    let known: Vec<(&String, &(i64, i64))> = marked.iter().filter_map(|rel| Some((rel, stamps.get(rel)?))).take(40).collect();
    let here = |(rel, was): &(&String, &(i64, i64))| crate::relink::same_file(**was, crate::commands::file_stamp(&root.join(rel)));
    let fits = match known.iter().any(here) {
        true => Fits::Yes,
        false if known.is_empty() => Fits::Unknown,
        false => Fits::No,
    };
    (owner, fits)
}

/// The folder on this computer for the marks of the card at `root`, which can't
/// be written to. `id` is the letter or name it has now. The first card there
/// gets the folder `id`, as it always was; another one gets its own.
pub(crate) fn kept_here(data_root: &Path, root: &Path, id: &str, number: Option<&str>) -> PathBuf {
    let all = data_root.join("libraries");
    let plain = all.join(id);
    let catalog = |d: &Path| d.join("catalog.sqlite");
    if let Some(n) = number {
        let own = all.join(format!("{id}-{n}"));
        if catalog(&own).is_file() {
            return own;
        }
        if !catalog(&plain).is_file() {
            return plain;
        }
        return match look(&catalog(&plain), root) {
            (Some(owner), _) if owner == n => plain,
            (Some(_), _) | (None, Fits::No) => own,
            _ => plain,
        };
    }
    // No number: only the files can say. Two such cards are never taken for one
    // another, and a card that has a number isn't this one.
    let more = (2..100).map(|i| all.join(format!("{id}-{i}")));
    for dir in std::iter::once(plain.clone()).chain(more) {
        if !catalog(&dir).is_file() {
            return dir;
        }
        match look(&catalog(&dir), root) {
            (_, Fits::Yes) | (None, Fits::Empty | Fits::Unknown) => return dir,
            _ => {}
        }
    }
    plain
}

/// Note whose marks the catalog that this computer keeps has. Only when it's
/// certain: a catalog from an earlier version may be another card's.
pub(crate) fn claim(catalog: &Catalog, path: &Path, root: &Path, number: Option<&str>) {
    let Some(n) = number else { return };
    if matches!(look(path, root), (None, Fits::Yes | Fits::Empty)) {
        let _ = catalog.conn.lock().execute("INSERT OR IGNORE INTO about(key, value) VALUES('volume', ?1)", [n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("foxcull-drives-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[cfg(windows)]
    #[test]
    fn the_drive_of_a_path() {
        let of = |p: &str| root_of(p).map(|r| r.to_string_lossy().to_string());
        for p in [r"P:\Trip\a.jpg", "p:/Trip", r"\\?\P:\Trip\a.jpg", "P:"] {
            assert_eq!(of(p).as_deref(), Some(r"P:\"), "{p}");
        }
        for p in [r"\\nas\photos\2024\a.jpg", r"\\?\UNC\nas\photos\2024", "//nas/photos"] {
            assert_eq!(of(p).as_deref(), Some(r"\\nas\photos\"), "{p}");
        }
        // Not a guess: it used to be C:\ for all of these.
        for p in [r"\\nas", r"Trip\a.jpg", "", r"\\?\Volume{0}\a.jpg", r"\Trip"] {
            assert_eq!(of(p), None, "{p}");
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn the_drive_of_a_path() {
        assert_eq!(root_of("/Volumes/Card/DCIM/a.jpg"), Some("/Volumes/Card".into()));
        assert_eq!(root_of("/Users/me/a.jpg"), Some("/".into()));
        assert_eq!(root_of("DCIM/a.jpg"), None);
    }

    #[test]
    fn one_key_however_it_is_reached() {
        let (root, real) = (Path::new("/lib"), Path::new("/really/lib"));
        let k = |p: &str, seen: Option<&str>| key_seen(root, real, Path::new(p), seen.map(Path::new));
        assert_eq!(k("/lib/trip/a.jpg", Some("/really/lib/Trip/a.JPG")), "Trip/a.JPG", "as the disk spells it");
        assert_eq!(k("/really/lib/Trip/a.jpg", Some("/really/lib/Trip/a.jpg")), "Trip/a.jpg");
        assert_eq!(k("/lib/link/a.jpg", Some("/really/lib/Trip/a.jpg")), "link/a.jpg", "the way it was reached");
        assert_eq!(k("/lib/link/a.jpg", Some("/elsewhere/a.jpg")), "link/a.jpg");
        assert_eq!(k("/lib/gone.jpg", None), "gone.jpg");
        assert_eq!(shown(root, "Trip/a.jpg"), Path::new("/lib").join("Trip").join("a.jpg"));
        assert_eq!(shown(root, ""), root);
    }

    #[test]
    fn a_number_that_is_missing_says_nothing() {
        assert!(differ(Some("1"), Some("2")));
        assert!(!differ(Some("1"), Some("1")) && !differ(None, Some("1")) && !differ(Some("1"), None) && !differ(None, None));
    }

    fn card(t: &Path, n: &str, bytes: &[u8]) -> PathBuf {
        let c = t.join(n);
        std::fs::create_dir_all(&c).unwrap();
        std::fs::write(c.join("IMG_0001.JPG"), bytes).unwrap();
        c
    }
    fn mark(dir: &Path, card: &Path, n: Option<&str>) {
        std::fs::create_dir_all(dir).unwrap();
        let file = dir.join("catalog.sqlite");
        let c = Catalog::open(&file).unwrap();
        claim(&c, &file, card, n);
        c.set_rating("IMG_0001.JPG", 5).unwrap();
        let (at, size) = crate::commands::file_stamp(&card.join("IMG_0001.JPG"));
        c.set_shape_many(&[("IMG_0001.JPG".into(), 3, 2, at, size)]).unwrap();
    }

    /// Two cards take turns at one letter: each keeps its own marks.
    #[test]
    fn two_cards_on_one_letter() {
        let t = scratch("cards");
        let data = t.join("data");
        let (one, two) = (card(&t, "one", b"first"), card(&t, "two", b"second card"));
        // The first one gets the folder an older FoxCull looks in.
        let a = kept_here(&data, &one, "E", Some("AAAA"));
        assert_eq!(a, data.join("libraries").join("E"));
        mark(&a, &one, Some("AAAA"));
        assert_eq!(kept_here(&data, &one, "E", Some("AAAA")), a);
        let b = kept_here(&data, &two, "E", Some("BBBB"));
        assert_ne!(a, b);
        mark(&b, &two, Some("BBBB"));
        assert_eq!(kept_here(&data, &two, "E", Some("BBBB")), b);
        assert_eq!(kept_here(&data, &one, "E", Some("AAAA")), a);
        std::fs::remove_dir_all(&t).unwrap();
    }

    /// Kept by an earlier version, which wrote no number: the files say whose.
    #[test]
    fn marks_from_before_the_numbers() {
        let t = scratch("before");
        let data = t.join("data");
        let (one, two) = (card(&t, "one", b"first"), card(&t, "two", b"second card"));
        let plain = data.join("libraries").join("E");
        mark(&plain, &one, None);
        assert_ne!(kept_here(&data, &two, "E", Some("BBBB")), plain);
        assert_eq!(kept_here(&data, &one, "E", Some("AAAA")), plain);
        let c = Catalog::open(&plain.join("catalog.sqlite")).unwrap();
        claim(&c, &plain.join("catalog.sqlite"), &two, Some("BBBB"));
        assert_eq!(kept_here(&data, &one, "E", Some("AAAA")), plain, "not the other card's to claim");
        drop(c);
        std::fs::remove_dir_all(&t).unwrap();
    }

    /// Without a number the files decide, and never two cards for one.
    #[test]
    fn cards_without_a_number() {
        let t = scratch("nameless");
        let data = t.join("data");
        let (one, two) = (card(&t, "one", b"first"), card(&t, "two", b"second card"));
        let a = kept_here(&data, &one, "E", None);
        mark(&a, &one, None);
        let b = kept_here(&data, &two, "E", None);
        assert_ne!(a, b);
        mark(&b, &two, None);
        assert_eq!((kept_here(&data, &one, "E", None), kept_here(&data, &two, "E", None)), (a, b));
        std::fs::remove_dir_all(&t).unwrap();
    }
}
