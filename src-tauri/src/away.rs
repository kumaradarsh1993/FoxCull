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
//!
//! A drive that can't be written to and has no catalog yet does take marks: they
//! are kept on this computer (`libraries/<drive>/catalog.sqlite`). Once the drive
//! takes them, they go across (`bring_home`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use tauri::{AppHandle, State};

use crate::catalog::{Catalog, MediaMeta};
use crate::commands::{emit_job, file_stamp, now, Activity, AppState};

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

/// What became of marks that were kept on this computer for a drive.
#[derive(Default, Debug, PartialEq)]
pub struct Home {
    /// Files whose marks are on the drive now.
    pub came: usize,
    /// Files of the same name, with nothing to tell whether they are the same.
    pub unsure: usize,
    /// Files the drive has other marks for. Those stay as they are.
    pub differ: usize,
}

pub(crate) fn has_marks(m: &MediaMeta) -> bool {
    m.decision.as_ref().is_some_and(|d| d.0 != 0 || d.1.is_some() || d.2.is_some())
        || !(m.tags.is_empty() && m.segments.is_empty() && m.events.is_empty())
        || m.trim.is_some()
        || m.develop.is_some()
        || m.apart
}

fn same_marks(a: &MediaMeta, b: &MediaMeta) -> bool {
    let of = |m: &MediaMeta| (m.decision.clone(), m.tags.clone(), m.trim, m.develop.clone(), m.segments.clone(), m.segments_more.clone(), m.events.clone(), m.apart);
    of(a) == of(b)
}

/// Take the marks in the catalog `kept` across to `to`, the catalog of the drive
/// at `root`. A drive letter says nothing about which card is in the slot, and
/// cameras use the same names again and again: only files that are as they were
/// when they were marked are taken, unless `all` says that somebody has agreed to
/// the ones nothing is known about. `kept` as it was stays next to it.
pub fn bring_home(kept: &Path, root: &Path, to: &Catalog, all: bool) -> Result<Home, String> {
    let mut home = Home::default();
    let from = Catalog::open(kept).map_err(|e| e.to_string())?;
    let rels = from.tracked_rels();
    if rels.is_empty() {
        return Ok(home);
    }
    let stamps = from.stamps();
    let marks = |c: &Catalog| c.export_entries(&rels).map_err(|e| e.to_string());
    let (mine, theirs) = (marks(&from)?, marks(to)?);
    let (mut rows, mut done) = (Vec::new(), Vec::new());
    for ((rel, mut m), t) in rels.iter().cloned().zip(mine).zip(theirs) {
        let (at, size) = file_stamp(&root.join(&rel));
        if (at, size) == (0, 0) {
            continue; // not on this drive
        }
        let sure = match stamps.get(&rel) {
            Some(was) if !crate::relink::same_file(*was, (at, size)) => continue, // another file of that name
            seen => seen.is_some(),
        };
        if has_marks(&t) {
            if same_marks(&m, &t) {
                done.push(rel);
            } else if sure {
                home.differ += 1;
            }
        } else if sure || all {
            done.push(rel.clone());
            // Exported while the drive was at another computer: still a clip.
            m.clip = m.clip.or(t.clip);
            rows.push((rel, m));
        } else {
            home.unsure += 1;
        }
    }
    if !done.is_empty() {
        let before = kept.with_file_name(format!("kept-{}.sqlite", now()));
        copy_to_look(kept, &before).map_err(|e| e.to_string())?;
        to.import_entries(&rows).map_err(|e| e.to_string())?;
        from.forget(&done).map_err(|e| e.to_string())?;
        home.came = rows.len();
    }
    Ok(home)
}

/// Marks of the open drive that are still on this computer, to be asked about.
static LEFT: AtomicUsize = AtomicUsize::new(0);

pub fn left_here() -> usize {
    LEFT.load(Ordering::SeqCst)
}

/// A drive that takes marks was opened: bring what is kept for it, and say so.
pub fn drive_takes_marks(app: &AppHandle, kept: Option<&Path>, root: &Path, to: &Catalog) {
    LEFT.store(0, Ordering::SeqCst);
    let Some(kept) = kept.filter(|k| k.is_file()) else { return };
    match bring_home(kept, root, to, false) {
        Ok(h) => {
            if h != Home::default() {
                crate::log::line(&format!("CATALOG marks kept here for {}: {h:?}", root.display()));
            }
            LEFT.store(h.unsure, Ordering::SeqCst);
            tell(app, root, &h);
        }
        Err(e) => crate::log::line(&format!("CATALOG marks kept here for {} couldn't be read: {e}", root.display())),
    }
}

fn tell(app: &AppHandle, root: &Path, h: &Home) {
    if h.came == 0 {
        return;
    }
    let files = |n: usize| if n == 1 { "1 file".to_string() } else { format!("{n} files") };
    let mut detail = "They were kept on this computer while the drive couldn't be written to.".to_string();
    if h.differ > 0 {
        detail += &format!(" {} had other marks on the drive, and those stay.", files(h.differ));
    }
    let label = format!("The marks on {} are on {} now", files(h.came), drive_name(root).replacen("Drive ", "drive ", 1));
    emit_job(app, Activity { id: "marks-home".into(), label, detail: Some(detail), done: 1, total: 1, state: "done".into(), ..Default::default() });
}

/// He agreed: bring the ones nothing is known about too. How many came.
#[tauri::command(async)]
pub fn bring_marks_home(app: AppHandle, state: State<'_, AppState>, catalog: State<'_, Catalog>) -> Result<usize, String> {
    let _whole = crate::drives::SWITCH.read();
    let root = state.root.lock().clone().ok_or("no drive is open")?;
    let kept = crate::commands::kept_here(&state.data_root, &root).join("catalog.sqlite");
    if *state.catalog_path.lock() == kept || !kept.is_file() {
        return Ok(0);
    }
    let h = bring_home(&kept, &root, &catalog, true)?;
    LEFT.store(h.unsure, Ordering::SeqCst);
    crate::log::line(&format!("CATALOG marks kept here for {}, all of them: {h:?}", root.display()));
    tell(&app, &root, &h);
    Ok(h.came)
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
    said(&root, &error)
}

/// What SQLite said about a catalog on the drive at `root`, as the end of a
/// sentence: "Drive E: is full".
pub(crate) fn said(root: &Path, error: &str) -> String {
    let (name, why) = (drive_name(root), reason(error));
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
        let stars = |c: &Catalog| c.export_entries(&["a.jpg".to_string()]).unwrap()[0].decision.clone().map_or(0, |d| d.0);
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
        drop((c, live));
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn marks_kept_here_go_to_the_right_files_only() {
        let t = std::env::temp_dir().join(format!("foxcull-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let drive = t.join("drive");
        std::fs::create_dir_all(&drive).unwrap();
        let file = |n: &str, bytes: &[u8]| {
            std::fs::write(drive.join(n), bytes).unwrap();
            file_stamp(&drive.join(n))
        };
        let (kept, own) = (t.join("catalog.sqlite"), Catalog::open(&t.join("own.sqlite")).unwrap());
        let here = Catalog::open(&kept).unwrap();
        let mut shapes = Vec::new();
        for (n, known) in [("same.jpg", true), ("other.jpg", true), ("unknown.jpg", false), ("both.jpg", true)] {
            let (at, size) = file(n, b"1234");
            here.set_rating(n, 5).unwrap();
            if known {
                shapes.push((n.to_string(), 3, 2, at, size));
            }
        }
        here.set_rating("elsewhere.jpg", 5).unwrap();
        here.set_shape_many(&shapes).unwrap();
        file("other.jpg", b"another photo of that name");
        own.set_rating("both.jpg", 2).unwrap();

        let stars = |c: &Catalog, n: &str| c.export_entries(&[n.to_string()]).unwrap()[0].decision.clone().map_or(0, |d| d.0);
        assert_eq!(bring_home(&kept, &drive, &own, false).unwrap(), Home { came: 1, unsure: 1, differ: 1 });
        assert_eq!((stars(&own, "same.jpg"), stars(&own, "other.jpg"), stars(&own, "unknown.jpg"), stars(&own, "both.jpg")), (5, 0, 0, 2));
        // Taken off again on the drive, it doesn't come back.
        own.set_rating("same.jpg", 0).unwrap();
        assert_eq!(bring_home(&kept, &drive, &own, false).unwrap().came, 0);
        assert_eq!(stars(&own, "same.jpg"), 0);
        // Asked and agreed: the unknown one too, still not another photo's.
        assert_eq!(bring_home(&kept, &drive, &own, true).unwrap(), Home { came: 1, unsure: 0, differ: 1 });
        assert_eq!((stars(&own, "unknown.jpg"), stars(&own, "other.jpg")), (5, 0));
        assert_eq!((stars(&here, "elsewhere.jpg"), stars(&here, "other.jpg"), stars(&here, "both.jpg")), (5, 5, 5));
        drop((here, own));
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
