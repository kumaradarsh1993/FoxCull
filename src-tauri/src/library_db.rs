//! A per-drive table that sits beside the culling catalog: which camera took each
//! file. Same SQLite file, same keys (path relative to the drive, forward
//! slashes) as `catalog.rs`.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::cameras::Shot;
use crate::catalog::Catalog;

/// Rises when `cameras.rs` learns to read more, so files it once found nothing
/// in are read again.
const READER: i64 = 1;

/// A file's tags as remembered, valid while its date and size stay the same.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct CameraRow {
    pub shot: Shot,
    pub mtime: i64,
    pub size: i64,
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
        );",
    )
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
pub(crate) fn move_caches(conn: &Connection, from: &str, to: &str) -> rusqlite::Result<()> {
    for table in ["cameras", "durations", "shapes"] {
        conn.execute(&format!("UPDATE OR REPLACE {table} SET rel = ?2 WHERE rel = ?1"), params![from, to])?;
    }
    Ok(())
}

pub(crate) fn forget_caches(conn: &Connection, rel: &str) {
    for table in ["cameras", "durations", "shapes"] {
        let _ = conn.execute(&format!("DELETE FROM {table} WHERE rel = ?1"), params![rel]);
    }
}

impl Catalog {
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
}
