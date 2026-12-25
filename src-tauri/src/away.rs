//! When marks can't be saved.
//!
//! A drive's catalog lives on the drive itself. Two things can be in the way:
//!
//! - **The drive can't be written to** (a locked card, an NTFS drive on a Mac,
//!   a drive with other permissions). FoxCull used to start an empty catalog on
//!   this computer without a word, so every star looked gone. Now it shows the
//!   drive's own marks and takes no new ones. SQLite can't always open a catalog
//!   it isn't allowed to write next to, so what is opened is a copy of it, made
//!   anew each time.
//! - **One save fails** (the catalog is in use, the drive went, it is full). The
//!   library tries again for a few seconds; `catalog_trouble` opens the catalog
//!   again when its drive is back, and says what is wrong in plain words.

use std::path::{Path, PathBuf};

use tauri::State;

use crate::catalog::Catalog;
use crate::commands::AppState;

/// The copy that is looked at. Never `catalog.sqlite`: a file of that name in
/// the same folder can hold marks made there by an earlier FoxCull.
pub const LOOKING: &str = "looking.sqlite";

fn beside(p: &Path, end: &str) -> PathBuf {
    PathBuf::from(format!("{}{end}", p.to_string_lossy()))
}

/// Bring `to` up to date with the catalog at `from`, which may be in use or as a
/// crash left it: its latest changes are in the `-wal` file next to it.
pub fn copy_to_look(from: &Path, to: &Path) -> std::io::Result<()> {
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(beside(to, end));
    }
    for end in ["", "-wal"] {
        let (a, b) = (beside(from, end), beside(to, end));
        if end.is_empty() || a.is_file() {
            // Bytes, not `fs::copy`: that would bring the write protection along.
            std::fs::write(b, std::fs::read(a)?)?;
        }
    }
    Ok(())
}

/// How many files have marks in a catalog, without touching it. For a catalog
/// on this computer that isn't the one in use.
pub fn marks_in(db: &Path) -> Option<usize> {
    let copy = std::env::temp_dir().join(format!("foxcull-count-{}.sqlite", std::process::id()));
    copy_to_look(db, &copy).ok()?;
    let n = Catalog::open(&copy).ok().map(|c| c.tracked_rels().len());
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(beside(&copy, end));
    }
    n
}

/// "Drive E:", or the name a drive has on a Mac.
pub fn drive_name(p: &Path) -> String {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    match s.as_bytes() {
        [c, b':', ..] if c.is_ascii_alphabetic() => format!("Drive {}:", (*c as char).to_ascii_uppercase()),
        _ => match s.strip_prefix("/Volumes/").and_then(|r| r.split('/').next()).filter(|n| !n.is_empty()) {
            Some(n) => n.to_string(),
            None => "The drive".into(),
        },
    }
}

/// Why a mark wasn't saved, from what SQLite said about it.
fn reason(err: &str) -> &'static str {
    let e = err.to_lowercase();
    match () {
        _ if e.contains("locked") || e.contains("busy") => "its catalog is in use by another program",
        _ if e.contains("full") => "it is full",
        _ if e.contains("readonly") || e.contains("read-only") || e.contains("unable to open") => "it can't be written to",
        _ => "it doesn't answer",
    }
}

/// A save failed with `error`: open the catalog again if that can help (a drive
/// that was away leaves it unusable, also after it is back), and answer with
/// what is wrong, as the end of a sentence ("Drive E: is full").
#[tauri::command(async)]
pub fn catalog_trouble(state: State<'_, AppState>, catalog: State<'_, Catalog>, error: String) -> String {
    let path = state.catalog_path.lock().clone();
    let root = state.root.lock().clone().unwrap_or_else(|| path.clone());
    let name = drive_name(&root);
    crate::log::line(&format!("CATALOG a save failed: {error}"));
    // Asked for the file, not made anew: an empty catalog is no help.
    if !path.is_file() {
        return format!("{name} isn't connected");
    }
    let why = reason(&error);
    if why == "it doesn't answer" || why == "it can't be written to" {
        if let Err(e) = catalog.reopen_same(&path) {
            crate::log::line(&format!("CATALOG couldn't be opened again: {e}"));
        }
    }
    match why.strip_prefix("it ") {
        Some(rest) => format!("{name} {rest}"),
        None => why.replacen("its catalog", &format!("the catalog on {}", name.replacen("Drive ", "drive ", 1)), 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_drive_shows_its_marks_and_takes_none() {
        let t = std::env::temp_dir().join(format!("foxcull-away-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(&t).unwrap();
        let (own, look) = (t.join("catalog.sqlite"), t.join(LOOKING));
        let stars = |c: &Catalog| c.export_entries(&["a.jpg".to_string()])[0].decision.clone().map_or(0, |d| d.0);
        // Still open: the rating is in the `-wal` file only.
        let live = Catalog::open(&own).unwrap();
        live.set_rating("a.jpg", 3).unwrap();
        copy_to_look(&own, &look).unwrap();
        let c = Catalog::open(&t.join("other.sqlite")).unwrap();
        c.reopen_as(&look, true).unwrap();
        assert_eq!(stars(&c), 3);
        assert!(c.set_rating("a.jpg", 5).is_err());
        c.reopen_same(&look).unwrap(); // stays that way
        assert!(c.set_rating("a.jpg", 5).is_err());
        // The next look sees what changed on the drive meanwhile.
        live.set_rating("a.jpg", 4).unwrap();
        c.reopen_as(&t.join("other.sqlite"), false).unwrap();
        copy_to_look(&own, &look).unwrap();
        c.reopen_as(&look, true).unwrap();
        assert_eq!(stars(&c), 4);
        assert_eq!(marks_in(&own), Some(1));
        drop((c, live));
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn reasons_in_words() {
        assert_eq!(reason("database is locked"), "its catalog is in use by another program");
        assert_eq!(reason("database or disk is full"), "it is full");
        assert_eq!(reason("attempt to write a readonly database"), "it can't be written to");
        assert_eq!(reason("disk I/O error"), "it doesn't answer");
        assert_eq!(drive_name(Path::new(r"\\?\e:\Photos\a.jpg")), "Drive E:");
        assert_eq!(drive_name(Path::new("/Volumes/Samsung T7/a.jpg")), "Samsung T7");
    }
}
