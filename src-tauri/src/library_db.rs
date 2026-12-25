//! Per-drive tables that sit beside the culling catalog: which camera took each
//! file, which files were deleted (the list for Google Photos), and the marks of
//! files in the Trash, so a restored one comes back as it was. Same
//! SQLite file, same keys (path relative to the drive, forward slashes) as
//! `catalog.rs`.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::cameras::Shot;
use crate::catalog::{Catalog, MediaMeta};

/// Rises when `cameras.rs` learns to read more, so files it once found nothing
/// in are read again.
const READER: i64 = 1;

/// A file's tags as remembered, valid while its date and size stay the same.
#[derive(Clone, Default, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CameraRow {
    pub shot: Shot,
    pub mtime: i64,
    pub size: i64,
}

/// One deleted file.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct RemovedRow {
    pub id: i64,
    /// Its name inside the FoxCull Trash while it is still there.
    pub stored: Option<String>,
    /// Where it was.
    pub rel: String,
    pub name: String,
    pub size: i64,
    pub shot: Shot,
    /// Size of the picture as shown (turned upright).
    pub shape: Option<(u32, u32)>,
    /// Standard base64 of the SHA-1 of its bytes. None = still to be read from
    /// the file in the Trash; "" = it was gone before it could be read.
    pub sha1: Option<String>,
    pub removed_at: i64,
}

pub(crate) fn create_tables(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS cameras (
            rel      TEXT PRIMARY KEY,
            make     TEXT NOT NULL,
            model    TEXT NOT NULL,
            taken    INTEGER,
            taken_ms INTEGER,
            mtime    INTEGER NOT NULL,
            size     INTEGER NOT NULL,
            reader   INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS removed (
            id         INTEGER PRIMARY KEY AUTOINCREMENT,
            stored     TEXT,
            rel        TEXT NOT NULL,
            name       TEXT NOT NULL,
            size       INTEGER NOT NULL,
            make       TEXT NOT NULL DEFAULT '',
            model      TEXT NOT NULL DEFAULT '',
            taken      INTEGER,
            taken_ms   INTEGER,
            width      INTEGER,
            height     INTEGER,
            sha1       TEXT,
            removed_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_removed_stored ON removed(stored);
        CREATE TABLE IF NOT EXISTS apart (
            rel TEXT PRIMARY KEY
        );
        CREATE TABLE IF NOT EXISTS trash_marks (
            stored TEXT PRIMARY KEY,
            marks  TEXT NOT NULL
        );",
    )?;
    conn.execute_batch(crate::clips::TABLE)
}

fn camera_row(r: &Row<'_>, at: usize) -> rusqlite::Result<CameraRow> {
    Ok(CameraRow {
        shot: Shot { make: r.get(at)?, model: r.get(at + 1)?, taken: r.get(at + 2)?, taken_ms: r.get(at + 3)? },
        mtime: r.get(at + 4)?,
        size: r.get(at + 5)?,
    })
}

/// One file's row, for `Catalog::export_entries`.
pub(crate) fn camera_of(conn: &Connection, rel: &str) -> Option<CameraRow> {
    conn.query_row(
        "SELECT make, model, taken, taken_ms, mtime, size FROM cameras WHERE rel = ?1 AND reader = ?2",
        params![rel, READER],
        |r| camera_row(r, 0),
    )
    .optional()
    .ok()
    .flatten()
}

pub(crate) fn put_camera(conn: &Connection, rel: &str, c: &CameraRow) -> rusqlite::Result<()> {
    conn.prepare_cached(
        "INSERT OR REPLACE INTO cameras(rel, make, model, taken, taken_ms, mtime, size, reader)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?
    .execute(params![rel, c.shot.make, c.shot.model, c.shot.taken, c.shot.taken_ms, c.mtime, c.size, READER])?;
    Ok(())
}

/// The caches a moved file takes along (`Catalog::move_media_entries`): its
/// camera, its length and its shape. Without this a move would read them again.
/// And that it was taken out of its stack.
pub(crate) fn move_caches(conn: &Connection, from: &str, to: &str) -> rusqlite::Result<()> {
    for table in ["cameras", "durations", "shapes", "apart"] {
        conn.execute(&format!("UPDATE OR REPLACE {table} SET rel = ?2 WHERE rel = ?1"), params![from, to])?;
    }
    crate::clips::moved(conn, from, to)
}

pub(crate) fn forget_caches(conn: &Connection, rel: &str) {
    for table in ["cameras", "durations", "shapes", "apart"] {
        let _ = conn.execute(&format!("DELETE FROM {table} WHERE rel = ?1"), params![rel]);
    }
    let _ = conn.execute("DELETE FROM clips WHERE rel = ?1", params![rel]);
}

const REMOVED: &str =
    "SELECT id, stored, rel, name, size, make, model, taken, taken_ms, sha1, removed_at, width, height FROM removed";

fn removed_row(r: &Row<'_>) -> rusqlite::Result<RemovedRow> {
    Ok(RemovedRow {
        id: r.get(0)?,
        stored: r.get(1)?,
        rel: r.get(2)?,
        name: r.get(3)?,
        size: r.get(4)?,
        shot: Shot { make: r.get(5)?, model: r.get(6)?, taken: r.get(7)?, taken_ms: r.get(8)? },
        sha1: r.get(9)?,
        shape: r.get::<_, Option<u32>>(11)?.zip(r.get::<_, Option<u32>>(12)?),
        removed_at: r.get(10)?,
    })
}

impl Catalog {
    // ── stacks ──────────────────────────────────────────────────────────────

    /// Files that were taken out of their stack for good.
    pub fn apart_all(&self) -> HashSet<String> {
        let conn = self.conn.lock();
        let Ok(mut st) = conn.prepare("SELECT rel FROM apart") else { return HashSet::new() };
        let rows = st.query_map([], |r| r.get(0));
        rows.map(|it| it.flatten().collect()).unwrap_or_default()
    }

    pub fn set_apart(&self, rels: &[String], on: bool) -> rusqlite::Result<()> {
        let sql = if on { "INSERT OR IGNORE INTO apart(rel) VALUES(?1)" } else { "DELETE FROM apart WHERE rel = ?1" };
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for rel in rels {
            tx.execute(sql, params![rel])?;
        }
        tx.commit()
    }

    // ── cameras ─────────────────────────────────────────────────────────────

    /// Every remembered camera under a folder ("" = the whole drive).
    pub fn cameras_under(&self, prefix: &str) -> HashMap<String, CameraRow> {
        let conn = self.conn.lock();
        // A range on the key, not LIKE: LIKE walks the whole table every time.
        // '0' is the character after '/'.
        let (from, to) = if prefix.is_empty() {
            (String::new(), "\u{10FFFF}".to_string())
        } else {
            (format!("{prefix}/"), format!("{prefix}0"))
        };
        let Ok(mut st) = conn.prepare(
            "SELECT rel, make, model, taken, taken_ms, mtime, size FROM cameras
              WHERE rel >= ?1 AND rel < ?2 AND reader = ?3",
        ) else {
            return HashMap::new();
        };
        let rows = st.query_map(params![from, to, READER], |r| Ok((r.get::<_, String>(0)?, camera_row(r, 1)?)));
        rows.map(|it| it.flatten().collect()).unwrap_or_default()
    }

    pub fn set_camera_many(&self, rows: &[(String, CameraRow)]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for (rel, c) in rows {
            put_camera(&tx, rel, c)?;
        }
        tx.commit()
    }

    // ── deleted files ───────────────────────────────────────────────────────

    /// Note files as deleted. Rows with no SHA-1 yet are finished from the
    /// Trash (`removed_pending`); returns the new ids in order.
    pub fn add_removed(&self, rows: &[RemovedRow]) -> rusqlite::Result<Vec<i64>> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let mut ids = Vec::with_capacity(rows.len());
        for r in rows {
            tx.prepare_cached(
                "INSERT INTO removed(stored, rel, name, size, make, model, taken, taken_ms, sha1, removed_at, width, height)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            )?
            .execute(params![
                r.stored, r.rel, r.name, r.size, r.shot.make, r.shot.model, r.shot.taken, r.shot.taken_ms, r.sha1, r.removed_at,
                r.shape.map(|s| s.0), r.shape.map(|s| s.1)
            ])?;
            ids.push(tx.last_insert_rowid());
        }
        tx.commit()?;
        Ok(ids)
    }

    /// What was read from a noted file, once: a row that has it is left alone.
    pub fn set_removed_read(&self, id: i64, r: &RemovedRow) -> rusqlite::Result<()> {
        self.conn.lock().execute(
            "UPDATE removed SET sha1 = ?2, make = ?3, model = ?4, taken = ?5, taken_ms = ?6, size = ?7, width = ?8, height = ?9
             WHERE id = ?1 AND sha1 IS NULL",
            params![
                id, r.sha1, r.shot.make, r.shot.model, r.shot.taken, r.shot.taken_ms, r.size,
                r.shape.map(|s| s.0), r.shape.map(|s| s.1)
            ],
        )?;
        Ok(())
    }

    /// Deleted files whose bytes haven't been read yet (they are in the Trash).
    pub fn removed_pending(&self) -> Vec<RemovedRow> {
        self.removed_where("WHERE sha1 IS NULL ORDER BY id")
    }

    pub fn list_removed(&self) -> Vec<RemovedRow> {
        self.removed_where("ORDER BY id")
    }

    fn removed_where(&self, rest: &str) -> Vec<RemovedRow> {
        let conn = self.conn.lock();
        let Ok(mut st) = conn.prepare(&format!("{REMOVED} {rest}")) else { return Vec::new() };
        let rows = st.query_map([], removed_row);
        rows.map(|it| it.flatten().collect()).unwrap_or_default()
    }

    /// Which of these Trash names already have a row.
    pub fn removed_known(&self, stored: &[String]) -> HashSet<String> {
        let conn = self.conn.lock();
        let Ok(mut st) = conn.prepare("SELECT 1 FROM removed WHERE stored = ?1") else { return HashSet::new() };
        stored.iter().filter(|s| st.exists(params![s]).unwrap_or(false)).cloned().collect()
    }

    /// Files that came into the Trash, as (Trash name, where it was, its name).
    /// Ones already noted are left alone, so this can be called again and again.
    pub fn note_trashed(&self, files: &[(String, String, String, i64)]) -> rusqlite::Result<()> {
        let names: Vec<String> = files.iter().map(|f| f.0.clone()).collect();
        let known = self.removed_known(&names);
        let rows: Vec<RemovedRow> = files
            .iter()
            .filter(|f| !known.contains(&f.0))
            .map(|(stored, orig, name, at)| RemovedRow {
                stored: Some(stored.clone()),
                rel: orig.clone(),
                name: name.clone(),
                removed_at: *at,
                ..RemovedRow::default()
            })
            .collect();
        if rows.is_empty() {
            return Ok(());
        }
        self.add_removed(&rows).map(|_| ())
    }

    /// The same small change for many names, in one write to the disk. (One write
    /// each is a wait for the disk each: seconds for a few hundred on a hard drive.)
    pub(crate) fn for_each(&self, sql: &str, names: &[String]) {
        let mut guard = self.conn.lock();
        let Ok(tx) = guard.transaction() else { return };
        for n in names {
            let _ = tx.execute(sql, params![n]);
        }
        let _ = tx.commit();
    }

    /// Back from the Trash: not deleted after all.
    pub fn removed_restored(&self, stored: &[String]) {
        self.for_each("DELETE FROM removed WHERE stored = ?1", stored);
    }

    /// Gone from the Trash for good. The row stays; its Trash name is free again.
    pub fn removed_purged(&self, stored: &[String]) {
        self.for_each("UPDATE removed SET stored = NULL WHERE stored = ?1", stored);
    }

    // ── marks of files in the Trash ─────────────────────────────────────────

    /// Keep what the catalog knew about files before `forget` drops it.
    pub fn keep_trash_marks(&self, rows: &[(String, MediaMeta)]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for (stored, m) in rows {
            if let Ok(json) = serde_json::to_string(m) {
                tx.execute("INSERT OR REPLACE INTO trash_marks(stored, marks) VALUES(?1, ?2)", params![stored, json])?;
            }
        }
        tx.commit()
    }

    /// Files restored from the Trash, as (Trash name, where they are now): their
    /// stars, colours, tags, events and cuts come back. The reject only when a
    /// delete is undone: taking a file out of the Trash is the opposite of it.
    pub fn return_trash_marks(&self, back: &[(String, String)], reject_too: bool) -> rusqlite::Result<()> {
        let mut rows = Vec::new();
        {
            let conn = self.conn.lock();
            for (stored, rel) in back {
                let json: Option<String> =
                    conn.query_row("SELECT marks FROM trash_marks WHERE stored = ?1", params![stored], |r| r.get(0)).optional()?;
                if let Some(mut m) = json.and_then(|j| serde_json::from_str::<MediaMeta>(&j).ok()) {
                    if let Some((_, _, flag)) = &mut m.decision {
                        if !reject_too {
                            *flag = None;
                        }
                    }
                    rows.push((rel.clone(), m));
                }
            }
        }
        self.import_entries(&rows)?;
        self.drop_trash_marks(&back.iter().map(|b| b.0.clone()).collect::<Vec<_>>());
        Ok(())
    }

    pub fn drop_trash_marks(&self, stored: &[String]) {
        self.for_each("DELETE FROM trash_marks WHERE stored = ?1", stored);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> Catalog {
        let path = std::env::temp_dir().join(format!("foxcull-{}-{name}.sqlite", std::process::id()));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
        Catalog::open(&path).unwrap()
    }
    fn cam(model: &str, taken: Option<i64>) -> CameraRow {
        CameraRow { shot: Shot { make: "samsung".into(), model: model.into(), taken, taken_ms: None }, mtime: 5, size: 9 }
    }

    #[test]
    fn a_file_taken_out_of_its_stack_stays_out() {
        let c = temp("apart");
        c.set_apart(&["a/1.NEF".into(), "a/1.JPG".into()], true).unwrap();
        c.move_media_entries(&[("a/1.NEF".into(), "b/1.NEF".into())]).unwrap();
        c.forget(&["a/1.JPG".into()]);
        assert_eq!(c.apart_all(), HashSet::from(["b/1.NEF".to_string()]));
        c.set_apart(&["b/1.NEF".into()], false).unwrap();
        assert!(c.apart_all().is_empty());
    }

    #[test]
    fn cameras_are_kept_per_folder_and_follow_the_file() {
        let c = temp("cams");
        c.set_camera_many(&[
            ("Pics/2023/a.jpg".into(), cam("SM-S918B", Some(100))),
            ("Pics/2023 trip/b.jpg".into(), cam("SM-S911B", Some(100))),
            ("Pics/2023/sub/c.jpg".into(), cam("", None)),
        ])
        .unwrap();
        // "2023 trip" is not inside "2023".
        let mut got: Vec<_> = c.cameras_under("Pics/2023").into_keys().collect();
        got.sort();
        assert_eq!(got, ["Pics/2023/a.jpg", "Pics/2023/sub/c.jpg"]);
        assert_eq!(c.cameras_under("").len(), 3);

        c.move_media_entries(&[("Pics/2023/a.jpg".into(), "Keep/a.jpg".into())]).unwrap();
        assert_eq!(c.cameras_under("Keep")["Keep/a.jpg"], cam("SM-S918B", Some(100)));
        assert_eq!(c.cameras_under("Pics/2023").len(), 1);

        // To another drive and back out of the catalog.
        let other = temp("cams2");
        let metas = c.export_entries(&["Keep/a.jpg".into()]);
        other.import_entries(&[("x/a.jpg".into(), metas[0].clone())]).unwrap();
        assert_eq!(other.cameras_under("x")["x/a.jpg"], cam("SM-S918B", Some(100)));
        c.forget(&["Keep/a.jpg".into()]);
        assert!(c.cameras_under("Keep").is_empty());
    }

    #[test]
    fn deleted_files_are_finished_restored_and_purged() {
        let c = temp("removed");
        let row = |name: &str, sha1: Option<&str>| RemovedRow {
            stored: Some(name.into()),
            rel: format!("Pics/{name}"),
            name: name.into(),
            size: 3,
            sha1: sha1.map(Into::into),
            removed_at: 7,
            ..RemovedRow::default()
        };
        let ids = c.add_removed(&[row("a.jpg", None), row("b.jpg", Some("qqq")), row("c.jpg", None)]).unwrap();
        assert_eq!(c.removed_pending().iter().map(|r| r.id).collect::<Vec<_>>(), [ids[0], ids[2]]);
        let read = RemovedRow { size: 11, shot: cam("SM-S918B", Some(50)).shot, shape: Some((4, 3)), ..row("a.jpg", Some("aaa")) };
        c.set_removed_read(ids[0], &read).unwrap();
        c.set_removed_read(ids[0], &row("a.jpg", Some(""))).unwrap(); // too late: it was read
        assert_eq!(c.removed_pending().len(), 1);
        assert_eq!(c.removed_known(&["a.jpg".into(), "zz".into()]).len(), 1);

        c.removed_restored(&["b.jpg".into()]);
        c.removed_purged(&["a.jpg".into()]);
        let left = c.list_removed();
        assert_eq!(left.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["a.jpg", "c.jpg"]);
        assert_eq!((left[0].stored.clone(), left[0].sha1.as_deref(), left[0].shot.taken), (None, Some("aaa"), Some(50)));
        // A new file given the same Trash name later is another file.
        c.removed_restored(&["a.jpg".into()]);
        assert_eq!(c.list_removed().len(), 2);
        assert_eq!((left[0].size, left[0].shape, left[0].sha1.as_deref()), (11, Some((4, 3)), Some("aaa")));
        // Noting the Trash's files again adds only the new one.
        let t = |n: &str| (n.to_string(), format!("Pics/{n}"), n.to_string(), 9);
        c.note_trashed(&[t("c.jpg"), t("d.jpg")]).unwrap();
        c.note_trashed(&[t("c.jpg"), t("d.jpg")]).unwrap();
        assert_eq!(c.list_removed().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["a.jpg", "c.jpg", "d.jpg"]);
        assert_eq!(c.removed_pending().len(), 2);
    }

    #[test]
    fn a_restored_file_gets_its_marks_back() {
        let c = temp("marks");
        c.set_rating("Pics/a.jpg", 4).unwrap();
        c.set_flag("Pics/a.jpg", Some("reject".into())).unwrap();
        c.add_tag_many(&["Pics/a.jpg".into()], "family").unwrap();
        let ev = c.create_event("Trip").unwrap();
        c.add_to_event(ev, &["Pics/a.jpg".into()]).unwrap();
        let metas = c.export_entries(&["Pics/a.jpg".into()]);
        c.keep_trash_marks(&[("a.jpg".into(), metas[0].clone())]).unwrap();
        c.forget(&["Pics/a.jpg".into()]);
        c.prune_empty_events();
        assert_eq!(c.export_entries(&["Pics/a.jpg".into()])[0], MediaMeta::default());

        // Restored beside a file that took its name meanwhile.
        c.return_trash_marks(&[("a.jpg".into(), "Pics/a (2).jpg".into())], false).unwrap();
        let m = &c.export_entries(&["Pics/a (2).jpg".into()])[0];
        assert_eq!(m.decision, Some((4, None, None)));
        assert_eq!((m.tags.clone(), m.events.clone()), (vec!["family".to_string()], vec!["Trip".to_string()]));
        // A clip goes on belonging to its video.
        c.set_clip("Clips/x 1.mp4", "Trip/x.mp4", 3.0, 7.0).unwrap();
        c.keep_trash_marks(&[("x 1.mp4".into(), c.export_entries(&["Clips/x 1.mp4".into()])[0].clone())]).unwrap();
        c.forget(&["Clips/x 1.mp4".into()]);
        assert!(c.clip_sources().is_empty());
        c.return_trash_marks(&[("x 1.mp4".into(), "Clips/x 1.mp4".into())], true).unwrap();
        assert_eq!(c.clip_sources(), [("Clips/x 1.mp4".to_string(), "Trip/x.mp4".to_string())]);
        assert_eq!(c.export_entries(&["Clips/x 1.mp4".into()])[0].clip, Some(("Trip/x.mp4".into(), 3.0, 7.0)));
        // What an earlier version kept has no such thing in it.
        assert_eq!(serde_json::from_str::<MediaMeta>("{\"tags\":[\"a\"]}").unwrap().clip, None);
        // Once only, and nothing for a file it never kept marks of.
        c.return_trash_marks(&[("a.jpg".into(), "Pics/b.jpg".into()), ("zz".into(), "Pics/c.jpg".into())], true).unwrap();
        assert_eq!(c.export_entries(&["Pics/b.jpg".into()])[0], MediaMeta::default());
    }
}
