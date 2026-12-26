//! The Trash folder of a drive and what is known about the files in it.
//!
//! The rows are in the catalog (`trash`), and once more in `_trash-index.json`
//! beside the files, for a catalog that is lost. Whatever compares the folder
//! with the rows holds `moves::files()`: in the middle of a delete or a restore
//! the two don't match, and a file that is on its way looked like one nobody
//! knows, and its row like one without a file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::params;

use crate::catalog::{Catalog, TrashRow};
use crate::commands::{collect, rel_under};
use crate::media;
use crate::place;

/// Sidecar that survives the catalog: `stored filename -> original rel-path`.
const INDEX: &str = "_trash-index.json";

/// Write the index anew from the catalog's rows. From nothing else: when they
/// can't be read, the one that is there stays.
pub(crate) fn write_index(recycle: &Path, catalog: &Catalog) {
    if let Ok(rows) = catalog.trash_rows() {
        write_rows(recycle, &rows);
    }
}

fn write_rows(recycle: &Path, rows: &[TrashRow]) {
    if !recycle.is_dir() {
        return;
    }
    let map: Vec<serde_json::Value> =
        rows.iter().map(|r| serde_json::json!({ "stored": r.stored, "orig": r.orig, "name": r.name, "deleted_at": r.deleted_at })).collect();
    let body = serde_json::json!({
        "note": "Where each file in this folder came from. FoxCull rebuilds this automatically; it exists so the files can be restored even if the catalog is lost. Safe to leave alone.",
        "entries": map,
    });
    // Whole, or the one before: a crash half way would leave neither.
    let part = recycle.join(format!("{INDEX}.part"));
    let written = serde_json::to_string_pretty(&body).map_err(std::io::Error::other).and_then(|s| std::fs::write(&part, s)).and_then(|_| std::fs::rename(&part, recycle.join(INDEX)));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
}

/// Read the sidecar back: `lowercased stored filename -> (orig, deleted_at)`.
fn read_index(recycle: &Path) -> HashMap<String, (String, i64)> {
    let mut out = HashMap::new();
    let Some(v) = std::fs::read_to_string(recycle.join(INDEX)).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) else {
        return out;
    };
    for e in v.get("entries").and_then(|e| e.as_array()).into_iter().flatten() {
        let (Some(stored), Some(orig)) = (e.get("stored").and_then(|x| x.as_str()), e.get("orig").and_then(|x| x.as_str())) else {
            continue;
        };
        let at = e.get("deleted_at").and_then(|x| x.as_i64()).unwrap_or(0);
        out.insert(stored.to_lowercase(), (orig.to_string(), at));
    }
    out
}

fn name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// Everything in the Trash with where it is. Files nobody has noted are taken in
/// (from the index, or as if they had been where they are now), and rows whose
/// file was taken away in Explorer are dropped.
pub(crate) fn list(catalog: &Catalog, recycle: &Path) -> Vec<(TrashRow, PathBuf)> {
    let _hold = crate::moves::files();
    // A card that was pulled is not an emptied Trash.
    if !recycle.is_dir() {
        return Vec::new();
    }
    let Ok(rows) = catalog.trash_rows() else { return Vec::new() };
    let known: std::collections::HashSet<String> = rows.iter().map(|r| r.stored.to_lowercase()).collect();
    let mut found: Vec<(PathBuf, i64, u64)> = Vec::new();
    collect(recycle, true, &mut found);
    let index = read_index(recycle);
    let adopted: Vec<crate::moves::Trashed> = found
        .into_iter()
        .filter_map(|(path, mtime, _)| {
            let rel = rel_under(recycle, &path);
            if rel.is_empty() || known.contains(&rel.to_lowercase()) {
                return None;
            }
            let (orig, at) = index.get(&rel.to_lowercase()).cloned().unwrap_or_else(|| (rel.clone(), mtime));
            Some((rel.clone(), orig, name(&rel).to_string(), at))
        })
        .collect();
    if !adopted.is_empty() {
        crate::log::line(&format!("TRASH adopted {} file(s) nobody had noted", adopted.len()));
        let _ = catalog.add_trash_many(&adopted);
        write_index(recycle, catalog);
    }
    let (mut out, mut stale) = (Vec::new(), Vec::new());
    for r in catalog.list_trash() {
        match crate::commands::safe_recycle_child(recycle, &r.stored) {
            Ok(path) if path.exists() => out.push((r, path)),
            _ => stale.push(r.stored),
        }
    }
    if !stale.is_empty() && recycle.is_dir() {
        let _ = catalog.purged(&stale);
    }
    out
}

/// Every media file below `dir`, in whatever folder it is, hidden ones too.
fn everything(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => everything(&e.path(), out),
            Ok(t) if t.is_file() && media::is_media(&e.path()) => out.push(e.path()),
            _ => {}
        }
    }
}

/// Remove `dir` and the folders in it, as far as they are empty.
fn remove_empty(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            remove_empty(&e.path());
        }
    }
    let _ = std::fs::remove_dir(dir);
}

/// One-time move of an old hidden `_FoxCull\recycle` into the visible
/// `<drive>\FoxCull Trash`, flattening the mirrored folder tree. Same volume, so
/// each file is only renamed. Their rows and marks get the new names, and files
/// the catalog never knew about are taken in. What isn't a photo or video stays
/// where it is, and only empty folders are removed.
pub(crate) fn take_over(old: &Path, new: &Path, catalog: &Catalog) {
    if !old.is_dir() || old == new {
        return;
    }
    let _hold = crate::moves::files();
    let mut found = Vec::new();
    everything(old, &mut found);
    let Ok(mut rows) = catalog.trash_rows() else { return };
    let known: HashMap<String, TrashRow> = rows.iter().map(|r| (r.stored.to_lowercase(), r.clone())).collect();
    if !found.is_empty() && std::fs::create_dir_all(new).is_err() {
        return;
    }
    let mut moved = 0;
    for some in found.chunks(crate::moves::TOGETHER) {
        // Their new names go into the index first: should this end half way, that
        // is where the Trash finds out where a file came from.
        let chosen = std::cell::RefCell::new(std::collections::HashSet::new());
        let plan: Vec<(PathBuf, PathBuf, String, TrashRow)> = some
            .iter()
            .map(|path| {
                let rel = rel_under(old, path);
                let to = place::free_name(new.join(name(&rel)), &|p| p.exists() || chosen.borrow().contains(p));
                chosen.borrow_mut().insert(to.clone());
                // An orphan has no row to inherit from; its position under the
                // old mirrored tree IS where it came from.
                let prev = known.get(&rel.to_lowercase());
                let row = TrashRow {
                    stored: rel_under(new, &to),
                    orig: prev.map_or_else(|| rel.clone(), |r| r.orig.clone()),
                    name: name(&rel).to_string(),
                    deleted_at: prev.map_or_else(|| crate::commands::file_stamp(path).0, |r| r.deleted_at),
                };
                (path.clone(), to, prev.map_or(rel, |r| r.stored.clone()), row)
            })
            .collect();
        rows.extend(plan.iter().map(|p| p.3.clone()));
        write_rows(new, &rows);
        let there: Vec<(String, TrashRow)> = plan.into_iter().filter(|(from, to, ..)| place::rename_new(from, to).is_ok()).map(|(_, _, was, row)| (was, row)).collect();
        if let Err(e) = catalog.trash_renamed(&there) {
            crate::log::line(&format!("TRASH the rows of {} file(s) from the old folder couldn't be written: {e}", there.len()));
            return; // the index has them
        }
        moved += there.len();
    }
    if moved > 0 {
        crate::log::line(&format!("TRASH moved {moved} file(s) from {} to {}", old.display(), new.display()));
        write_index(new, catalog);
    }
    remove_empty(old);
}

impl Catalog {
    /// Files in the Trash have other names there now, as (old name, new row).
    /// First every old one goes, then the new ones come: an old name can be
    /// another file's new one.
    fn trash_renamed(&self, files: &[(String, TrashRow)]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let mut kept: Vec<(Option<String>, Vec<i64>)> = Vec::new();
        for (was, _) in files {
            let marks = tx.prepare("SELECT marks FROM trash_marks WHERE stored = ?1")?.query_map([was], |r| r.get(0))?.next().transpose()?;
            let ids = tx.prepare("SELECT id FROM removed WHERE stored = ?1")?.query_map([was], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            for sql in ["DELETE FROM trash WHERE stored = ?1", "DELETE FROM trash_marks WHERE stored = ?1", "UPDATE removed SET stored = NULL WHERE stored = ?1"] {
                tx.execute(sql, [was])?;
            }
            kept.push((marks, ids));
        }
        for ((_, r), (marks, ids)) in files.iter().zip(kept) {
            tx.execute("INSERT OR REPLACE INTO trash(stored, orig, name, deleted_at) VALUES(?1, ?2, ?3, ?4)", params![r.stored, r.orig, r.name, r.deleted_at])?;
            if let Some(m) = marks {
                tx.execute("INSERT OR REPLACE INTO trash_marks(stored, marks) VALUES(?1, ?2)", params![r.stored, m])?;
            }
            for id in ids {
                tx.execute("UPDATE removed SET stored = ?2 WHERE id = ?1", params![id, r.stored])?;
            }
        }
        tx.commit()
    }
}

/// The catalog that a very old FoxCull kept at the top of the drive, as the new
/// one. Read through SQLite, not copied as a file: its latest marks may still be
/// in the `-wal` beside it. The old one is kept in the library folder.
pub(crate) fn adopt_catalog(old: &Path, new: &Path) -> Result<(), String> {
    let said = |e: rusqlite::Error| e.to_string();
    let part = new.with_extension("part");
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{end}", part.display()));
    }
    let count = |c: &rusqlite::Connection| -> rusqlite::Result<Vec<(String, i64)>> {
        let names: Vec<String> =
            c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        names.into_iter().map(|n| Ok((n.clone(), c.query_row(&format!("SELECT COUNT(*) FROM \"{n}\""), [], |r| r.get(0))?))).collect()
    };
    let from = rusqlite::Connection::open(old).map_err(said)?;
    from.execute("VACUUM INTO ?1", [part.to_string_lossy()]).map_err(said)?;
    let copy = rusqlite::Connection::open(&part).map_err(said)?;
    if count(&from).map_err(said)? != count(&copy).map_err(said)? {
        return Err("the copy of it isn't complete".into());
    }
    drop(copy);
    place::rename_new(&part, new).map_err(|e| e.to_string())?;
    // Closed first: that folds the `-wal` in and removes it.
    drop(from);
    let keep = new.with_file_name("fox-cull.catalog");
    match place::put(old, &keep, &|_| false) {
        Ok(at) => crate::log::line(&format!("CATALOG {} is in use now as {}; the old file is kept as {}", old.display(), new.display(), at.display())),
        Err(e) => crate::log::line(&format!("CATALOG {} was taken over; the old file couldn't be put away: {e}", old.display())),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("foxcull-can-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn file(d: &Path, rel: &str, bytes: &str) {
        std::fs::create_dir_all(d.join(rel).parent().unwrap()).unwrap();
        std::fs::write(d.join(rel), bytes).unwrap();
    }

    #[test]
    fn the_old_folder_is_taken_over_whole() {
        let d = scratch("old");
        let (old, new) = (d.join("_FoxCull/recycle"), d.join("FoxCull Trash"));
        let c = Catalog::open(&d.join("c.sqlite")).unwrap();
        // One at the top, whose name stays; two of one name; one in a folder that
        // is never shown; one the catalog doesn't know; and something else.
        for (rel, bytes) in [("a.jpg", "1"), ("Trip/a.jpg", "2"), ("$RECYCLE.BIN/x.jpg", "3"), ("Trip/new.jpg", "4"), ("Trip/notes.txt", "5"), ("empty/sub/.keep", "")] {
            file(&old, rel, bytes);
        }
        std::fs::remove_file(old.join("empty/sub/.keep")).unwrap();
        for (stored, orig) in [("a.jpg", "Pics/a.jpg"), ("Trip/a.jpg", "Trip/a.jpg"), ("$RECYCLE.BIN/x.jpg", "Odd/x.jpg")] {
            c.set_rating(orig, 3).unwrap();
            c.trashed(&[(stored.into(), orig.into(), name(orig).into(), 9)]).unwrap();
        }
        take_over(&old, &new, &c);
        let mut rows: Vec<(String, String, String)> = c.list_trash().into_iter().map(|r| (std::fs::read_to_string(new.join(&r.stored)).unwrap(), r.orig, r.stored)).collect();
        rows.sort();
        let origs: Vec<(&str, &str)> = rows.iter().map(|r| (r.0.as_str(), r.1.as_str())).collect();
        assert_eq!(origs, [("1", "Pics/a.jpg"), ("2", "Trip/a.jpg"), ("3", "Odd/x.jpg"), ("4", "Trip/new.jpg")]);
        // Their stars came along, under the new names.
        for r in &rows[..3] {
            c.back(&[(r.2.clone(), r.1.clone())], false).unwrap();
            assert_eq!(c.export_entries(&[r.1.clone()]).unwrap()[0].decision, Some((3, None, None)), "{}", r.1);
        }
        assert_eq!(std::fs::read_to_string(old.join("Trip/notes.txt")).unwrap(), "5", "not ours: it stays");
        assert!(!old.join("empty").exists() && !old.join("$RECYCLE.BIN").exists());
        drop(c);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Ended between the renames and the rows: the index knows where each was.
    #[test]
    fn the_index_knows_what_the_catalog_missed() {
        let d = scratch("index");
        let bin = d.join("FoxCull Trash");
        file(&bin, "a (2).jpg", "2");
        let c = Catalog::open(&d.join("c.sqlite")).unwrap();
        write_rows(&bin, &[TrashRow { stored: "a (2).jpg".into(), orig: "Trip/a.jpg".into(), name: "a.jpg".into(), deleted_at: 5 }]);
        let rows = list(&c, &bin);
        assert_eq!((rows.len(), rows[0].0.orig.as_str(), rows[0].0.deleted_at), (1, "Trip/a.jpg", 5));
        // Emptied in Explorer: the row goes. Pulled out: it doesn't.
        std::fs::rename(&bin, d.join("away")).unwrap();
        assert!(list(&c, &bin).is_empty());
        assert_eq!(c.list_trash().len(), 1);
        std::fs::create_dir_all(&bin).unwrap();
        assert!(list(&c, &bin).is_empty());
        assert!(c.list_trash().is_empty());
        drop(c);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A row that is there keeps saying where its file came from.
    #[test]
    fn adopting_never_overwrites_a_row() {
        let d = scratch("adopt");
        let c = Catalog::open(&d.join("c.sqlite")).unwrap();
        c.trashed(&[("a.jpg".into(), "Trip/a.jpg".into(), "a.jpg".into(), 5)]).unwrap();
        c.add_trash_many(&[("a.jpg".into(), "a.jpg".into(), "a.jpg".into(), 9)]).unwrap();
        assert_eq!(c.list_trash()[0].orig, "Trip/a.jpg");
        drop(c);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The last marks were in the `-wal` only, as a crash leaves them.
    #[test]
    fn an_old_catalog_comes_with_its_latest_marks() {
        let d = scratch("legacy");
        let old = d.join("fox-cull.catalog");
        let live = Catalog::open(&d.join("live.sqlite")).unwrap();
        live.set_rating("a.jpg", 3).unwrap();
        for end in ["", "-wal"] {
            std::fs::copy(d.join(format!("live.sqlite{end}")), d.join(format!("fox-cull.catalog{end}"))).unwrap();
        }
        assert!(std::fs::metadata(d.join("fox-cull.catalog-wal")).unwrap().len() > 0);
        std::fs::create_dir_all(d.join("_FoxCull")).unwrap();
        let new = d.join("_FoxCull/catalog.sqlite");
        adopt_catalog(&old, &new).unwrap();
        assert_eq!(Catalog::open(&new).unwrap().tracked_rels(), vec!["a.jpg".to_string()]);
        assert!(!old.exists() && d.join("_FoxCull/fox-cull.catalog").is_file(), "kept, out of sight");
        // Not a catalog at all: an error, and nothing in its place.
        std::fs::write(&old, "not a database, only a file of that name").unwrap();
        std::fs::remove_file(&new).unwrap();
        assert!(adopt_catalog(&old, &new).is_err());
        assert!(old.is_file() && !new.exists());
        drop(live);
        let _ = std::fs::remove_dir_all(&d);
    }
}
