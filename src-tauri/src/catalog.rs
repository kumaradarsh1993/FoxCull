//! Culling catalog: ratings, color labels, and pick/reject flags.
//!
//! Keyed by **path relative to the library root** (not absolute), so the same
//! SQLite file stays valid when the SSD is mounted under a different drive
//! letter / mount point on another machine (Alienware `E:\` vs Mac
//! `/Volumes/...`). Nothing here is written next to the user's originals.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::develop::Develop;

pub struct Catalog {
    pub(crate) conn: Mutex<Connection>,
    /// The open library's catalog, whose developed photos `developed` knows. The
    /// catalog of another drive, opened for a moment to move files there, isn't.
    main: AtomicBool,
    /// Only looked at: its drive can't be written to (`away.rs`).
    look: AtomicBool,
}

#[derive(Serialize, Clone, Default)]
pub struct Decision {
    pub rel: String,
    pub rating: i64,
    pub label: Option<String>,
    pub flag: Option<String>, // "pick" | "reject" | None
}

/// A marked part of a video.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct VideoSegment {
    pub in_s: f64,
    pub out_s: f64,
    #[serde(flatten)]
    pub more: SegmentMore,
}

/// What a part can have besides its two ends. Kept as JSON in one column, so
/// that an older version of the app still reads the ends.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct SegmentMore {
    /// 1 to 5; 0 = none.
    #[serde(skip_serializing_if = "is_zero")]
    pub stars: u8,
    /// Not wanted. The video isn't touched by it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reject: bool,
    /// Where it is cropped to another shape.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<CropFrame>,
}
fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// The middle of a crop, in parts of the picture as shown, and how far it is
/// zoomed in. The shape is chosen when exporting.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct CropFrame {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

impl SegmentMore {
    fn json(&self) -> Option<String> {
        (*self != SegmentMore::default()).then(|| serde_json::to_string(self).unwrap_or_default())
    }
    fn read(json: Option<String>) -> Self {
        json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
    }
}

/// One file's catalog record, detached from its rel-path: what travels when a
/// file is copied, or moved to another drive (whose catalog is a different
/// SQLite file).
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaMeta {
    /// (rating, label, flag)
    pub decision: Option<(i64, Option<String>, Option<String>)>,
    pub tags: Vec<String>,
    pub trim: Option<(f64, f64)>,
    /// Develop settings, as stored.
    pub develop: Option<String>,
    /// (idx, in_s, out_s)
    pub segments: Vec<(i64, f64, f64)>,
    /// What those have besides (`SegmentMore`), as stored; by idx.
    pub segments_more: Vec<(i64, String)>,
    /// (captured, mtime, size): still valid after a copy, which keeps the mtime.
    pub capture: Option<(i64, i64, i64)>,
    /// (duration, mtime, size)
    pub duration: Option<(f64, i64, i64)>,
    /// Event names (ids differ between catalogs).
    pub events: Vec<String>,
    /// Which camera took it (`library_db.rs`).
    pub camera: Option<crate::library_db::CameraRow>,
    /// The video this clip was made of, and from where to where (`clips.rs`).
    pub clip: Option<(String, f64, f64)>,
    /// Taken out of its stack for good.
    pub apart: bool,
    /// Events that show this file on their cover, by name.
    pub covers: Vec<String>,
}

/// Every photo's Develop settings. One that can't be read (written by a later
/// version, say) is left in the catalog and simply not applied.
fn develops_in(conn: &Connection) -> HashMap<String, Arc<Develop>> {
    let Ok(mut st) = conn.prepare("SELECT rel, json FROM develops") else { return HashMap::new() };
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)));
    let Ok(rows) = rows else { return HashMap::new() };
    rows.flatten().filter_map(|(rel, json)| Some((rel, develop_from(&json)?))).collect()
}

/// Settings as they are applied; none for a row that does nothing or can't be read.
fn develop_from(json: &str) -> Option<Arc<Develop>> {
    let d = serde_json::from_str::<Develop>(json).ok()?.clean();
    (!d.is_neutral()).then(|| Arc::new(d))
}

#[derive(Serialize, Clone)]
pub struct TrashRow {
    pub stored: String,
    pub orig: String,
    pub name: String,
    pub deleted_at: i64,
}

/// An **event** — a virtual collection sitting at the same level as tags
/// ("Monar trip", "Mum's birthday"). Membership is metadata, not a folder, so
/// the same event spans any number of directories; the grid groups by it.
#[derive(Serialize, Clone)]
pub struct EventInfo {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    /// Rel-path of the member chosen as the block's cover ("album art"), if set.
    /// `None` means the UI picks the first member.
    pub cover_rel: Option<String>,
    pub count: i64,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Open a catalog that isn't ours to touch. Even read-only, SQLite puts its
/// `-wal` and `-shm` files beside a database it opens, so this reads a copy in
/// the temp folder (a megabyte or two) and leaves the drive as it was.
fn open_copy(db: &Path) -> Option<(Connection, PathBuf)> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("foxcull-look-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let copy = dir.join("catalog.sqlite");
    let beside = |p: &Path| PathBuf::from(format!("{}-wal", p.to_string_lossy()));
    let conn = std::fs::copy(db, &copy).ok().and_then(|_| {
        // What a crash or an unplugged drive left out of the main file.
        if beside(db).is_file() {
            std::fs::copy(beside(db), beside(&copy)).ok()?;
        }
        Connection::open(&copy).ok()
    });
    match conn {
        Some(c) => Some((c, dir)),
        None => {
            let _ = std::fs::remove_dir_all(&dir);
            None
        }
    }
}

/// Files named like `names` in the catalog at `db`: the index in `names` and
/// the path it knows. Any connected drive can be asked: nothing is written there.
pub fn names_in(db: &Path, names: &[String]) -> Vec<(usize, String)> {
    let Some((conn, dir)) = open_copy(db) else { return Vec::new() };
    let out = names_from(&conn, names);
    drop(conn);
    let _ = std::fs::remove_dir_all(dir);
    out
}
fn names_from(conn: &Connection, names: &[String]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    // Every video ever listed has a length or a shape here, marked or not.
    for table in ["durations", "shapes", "captures", "decisions"] {
        let Ok(mut q) = conn.prepare(&format!("SELECT rel FROM {table} WHERE rel = ?1 COLLATE NOCASE OR rel LIKE ?2 ESCAPE '\\'")) else { continue };
        for (i, name) in names.iter().enumerate() {
            let like = format!("%/{}", name.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
            let rows = q.query_map([name, &like], |r| r.get::<_, String>(0));
            out.extend(rows.into_iter().flatten().flatten().map(|rel| (i, rel)));
        }
    }
    out.sort();
    out.dedup();
    out
}

impl Catalog {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Ok(Self {
            conn: Mutex::new(Self::open_conn(path)?),
            main: AtomicBool::new(false),
            look: AtomicBool::new(false),
        })
    }

    /// This is the open library's catalog from now on.
    pub fn lead(&self) {
        self.main.store(true, Ordering::SeqCst);
        self.tell_developed(&self.conn.lock());
    }

    /// Keep the copy in memory in step (see `developed.rs`).
    pub(crate) fn tell_developed(&self, conn: &Connection) {
        if self.main.load(Ordering::SeqCst) {
            crate::developed::set_all(develops_in(conn));
        }
    }

    /// The same after a save: only the photos it was about are read again.
    fn tell_changed<'a>(&self, conn: &Connection, rels: impl IntoIterator<Item = &'a String>) {
        if !self.main.load(Ordering::SeqCst) {
            return;
        }
        let Ok(mut st) = conn.prepare("SELECT json FROM develops WHERE rel = ?1") else { return };
        let rows = rels
            .into_iter()
            .map(|rel| {
                let json = st.query_row([rel], |r| r.get::<_, String>(0)).ok();
                (rel.clone(), json.and_then(|j| develop_from(&j)))
            })
            .collect();
        crate::developed::changed(rows);
    }

    /// The same one again, after its drive was away.
    pub fn reopen_same(&self, path: &Path) -> rusqlite::Result<()> {
        self.reopen_as(path, self.look.load(Ordering::SeqCst))
    }

    /// Re-point the catalog at a different file (another drive was opened). The
    /// in-flight connection is swapped under the lock. `look`: to look at only
    /// (`away.rs`): every save then fails, so nothing is marked that would be
    /// gone again later.
    pub fn reopen_as(&self, path: &Path, look: bool) -> rusqlite::Result<()> {
        // Leave the outgoing drive's catalog complete on its own: it may be
        // unplugged next, or copied without its `-wal`.
        self.checkpoint();
        let conn = Self::open_conn(path)?;
        if look {
            conn.execute_batch("PRAGMA query_only=ON;")?;
        }
        self.tell_developed(&conn);
        *self.conn.lock() = conn;
        self.look.store(look, Ordering::SeqCst);
        Ok(())
    }

    /// Let go of the file: another card is at its path now, and what is written
    /// next would go there.
    pub fn let_go(&self) {
        if let Ok(none) = Self::open_conn(Path::new(":memory:")) {
            *self.conn.lock() = none;
        }
    }

    /// Fold the WAL back into the main file so a plain file-copy relocation is
    /// complete (no orphaned `-wal`/`-shm`).
    pub fn checkpoint(&self) {
        let conn = self.conn.lock();
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }

    fn open_conn(path: &Path) -> rusqlite::Result<Connection> {
        let mut conn = Connection::open(path)?;
        // A change waits for its turn at the start. One that begins by reading and
        // then finds that somebody has written is refused at once, without waiting.
        conn.set_transaction_behavior(rusqlite::TransactionBehavior::Immediate);
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS decisions (
                rel        TEXT PRIMARY KEY,
                rating     INTEGER NOT NULL DEFAULT 0,
                label      TEXT,
                flag       TEXT,
                updated_at INTEGER NOT NULL DEFAULT 0
            )",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_decisions_flag ON decisions(flag)",
            [],
        )?;
        // Free-form per-file tags (many-to-many), keyed by the same rel-path so
        // the catalog stays portable. Cull-relevant for "Diwali across S23U/2026".
        conn.execute(
            "CREATE TABLE IF NOT EXISTS tags (
                rel TEXT NOT NULL,
                tag TEXT NOT NULL,
                PRIMARY KEY (rel, tag)
            )",
            [],
        )?;
        conn.execute("CREATE INDEX IF NOT EXISTS idx_tags_tag ON tags(tag)", [])?;
        // Per-video trim in/out points (seconds), for the lossless cut feature.
        conn.execute(
            "CREATE TABLE IF NOT EXISTS trims (
                rel   TEXT PRIMARY KEY,
                in_s  REAL NOT NULL,
                out_s REAL NOT NULL
            )",
            [],
        )?;
        // Per-photo Develop settings, as JSON (`develop::Develop`).
        conn.execute(
            "CREATE TABLE IF NOT EXISTS develops (
                rel     TEXT PRIMARY KEY,
                json    TEXT NOT NULL,
                updated INTEGER NOT NULL
            )",
            [],
        )?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS video_segments (
                rel   TEXT NOT NULL,
                idx   INTEGER NOT NULL,
                in_s  REAL NOT NULL,
                out_s REAL NOT NULL,
                PRIMARY KEY (rel, idx)
            )",
            [],
        )?;
        // Since 2026-12-25: stars, reject and crop of a part (`SegmentMore`).
        if conn.prepare("SELECT more FROM video_segments LIMIT 0").is_err() {
            conn.execute("ALTER TABLE video_segments ADD COLUMN more TEXT", [])?;
        }
        // Cached capture timestamps (EXIF DateTimeOriginal / video creation_time),
        // keyed by rel-path and validated against (mtime, size) so a replaced file
        // re-indexes. Lets folder-open stay instant (no eager EXIF) while sorting
        // and month-grouping use the real capture date, filled in the background.
        conn.execute(
            "CREATE TABLE IF NOT EXISTS captures (
                rel      TEXT PRIMARY KEY,
                captured INTEGER NOT NULL,
                mtime    INTEGER NOT NULL,
                size     INTEGER NOT NULL
            )",
            [],
        )?;
        // Cached video lengths in seconds, for the grid's duration badge and the
        // merge dialog. Same (mtime, size) validation as `captures`, so a
        // re-exported or replaced clip is measured again.
        conn.execute(
            "CREATE TABLE IF NOT EXISTS durations (
                rel      TEXT PRIMARY KEY,
                duration REAL NOT NULL,
                mtime    INTEGER NOT NULL,
                size     INTEGER NOT NULL
            )",
            [],
        )?;
        // Each photo's and clip's size as displayed, so the grid can lay them
        // out in their own shape before decoding anything. Same (mtime, size)
        // validation as `captures`.
        conn.execute(
            "CREATE TABLE IF NOT EXISTS shapes (
                rel    TEXT PRIMARY KEY,
                w      INTEGER NOT NULL,
                h      INTEGER NOT NULL,
                mtime  INTEGER NOT NULL,
                size   INTEGER NOT NULL
            )",
            [],
        )?;
        // In-app Trash: files moved into the per-drive recycle folder by a
        // folder-mode delete. `stored` = path within the recycle dir; `orig` =
        // original path relative to the drive root (for Restore); `deleted_at`
        // drives the "most recently rejected first" sort. Permanent purge or a
        // successful restore removes the row.
        conn.execute(
            "CREATE TABLE IF NOT EXISTS trash (
                stored     TEXT PRIMARY KEY,
                orig       TEXT NOT NULL,
                name       TEXT NOT NULL,
                deleted_at INTEGER NOT NULL
            )",
            [],
        )?;
        // Cached recursive media counts per folder, for the left-pane badges
        // (Lightroom-style "Folder (123)"). Keyed by ABSOLUTE path — this is a
        // machine-local performance cache, not portable culling data, so it's
        // cheap to regenerate and never needs to survive a drive-letter change.
        // The user refreshes it manually; we don't auto-invalidate.
        conn.execute(
            "CREATE TABLE IF NOT EXISTS dir_counts (
                path        TEXT PRIMARY KEY,
                count       INTEGER NOT NULL,
                computed_at INTEGER NOT NULL
            )",
            [],
        )?;
        // Events: named virtual collections, peers of tags rather than folders.
        // `cover_rel` is the member that fronts the event's block in the grid.
        // NOCASE on the name so "Monar Trip" and "monar trip" are one event.
        conn.execute(
            "CREATE TABLE IF NOT EXISTS events (
                id         INTEGER PRIMARY KEY AUTOINCREMENT,
                name       TEXT NOT NULL UNIQUE COLLATE NOCASE,
                created_at INTEGER NOT NULL,
                cover_rel  TEXT
            )",
            [],
        )?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS event_members (
                event_id INTEGER NOT NULL REFERENCES events(id) ON DELETE CASCADE,
                rel      TEXT NOT NULL,
                PRIMARY KEY (event_id, rel)
            )",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_event_members_rel ON event_members(rel)",
            [],
        )?;
        // Catalog integrity: rel-paths that carry metadata but whose file was not
        // on disk at the last scan. Deliberately a *flag*, never a delete — the
        // metadata survives so the file can be relinked (Lightroom's "?" state).
        conn.execute(
            "CREATE TABLE IF NOT EXISTS missing (
                rel   TEXT PRIMARY KEY,
                since INTEGER NOT NULL
            )",
            [],
        )?;
        crate::library_db::create_tables(&conn)?;
        conn.execute_batch(crate::moves::TABLE)?;
        conn.execute_batch(crate::drives::TABLE)?;
        Ok(conn)
    }

    // ── events (virtual collections) ─────────────────────────────────────────

    /// Delete every event that has no members left.
    ///
    /// Events are meant to feel like tags, and a tag is not a record — it is the
    /// existence of rows referencing it, so removing the last one makes the tag
    /// disappear on its own. An event IS a record, so without this it lingers
    /// forever in the "Add to…" menu after its last photo is removed, and the
    /// list only ever grows. Called after any removal and before any listing.
    pub fn prune_empty_events(&self) {
        let conn = self.conn.lock();
        let _ = conn.execute(
            "DELETE FROM events
             WHERE NOT EXISTS (SELECT 1 FROM event_members m WHERE m.event_id = events.id)",
            [],
        );
    }

    /// Every event with its member count, newest-used ordering left to the UI.
    /// Ordered by id so "primary event" (the one a multi-membership item groups
    /// under) is stable and equals the first event the item was added to.
    pub fn list_events(&self) -> Vec<EventInfo> {
        let conn = self.conn.lock();
        let mut stmt = match conn.prepare(
            "SELECT e.id, e.name, e.created_at, e.cover_rel,
                    (SELECT COUNT(*) FROM event_members m WHERE m.event_id = e.id)
             FROM events e
             WHERE EXISTS (SELECT 1 FROM event_members m WHERE m.event_id = e.id)
             ORDER BY e.id",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], |r| {
            Ok(EventInfo {
                id: r.get(0)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
                cover_rel: r.get(3)?,
                count: r.get(4)?,
            })
        });
        match rows {
            Ok(it) => it.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Create an event, or return the existing one's id when the name is taken
    /// (case-insensitively). Idempotent so "New event…" can't produce twins.
    pub fn create_event(&self, name: &str) -> rusqlite::Result<i64> {
        let conn = self.conn.lock();
        if let Ok(id) = conn.query_row(
            "SELECT id FROM events WHERE name = ?1",
            params![name],
            |r| r.get::<_, i64>(0),
        ) {
            return Ok(id);
        }
        conn.execute(
            "INSERT INTO events(name, created_at) VALUES(?1, ?2)",
            params![name, now()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn rename_event(&self, id: i64, name: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        conn.execute("UPDATE events SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    pub fn delete_event(&self, id: i64) {
        let conn = self.conn.lock();
        let _ = conn.execute("DELETE FROM event_members WHERE event_id = ?1", params![id]);
        let _ = conn.execute("DELETE FROM events WHERE id = ?1", params![id]);
    }

    pub fn set_event_cover(&self, id: i64, rel: Option<&str>) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE events SET cover_rel = ?2 WHERE id = ?1",
            params![id, rel],
        )?;
        Ok(())
    }

    pub fn add_to_event(&self, id: i64, rels: &[String]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt =
                tx.prepare("INSERT OR IGNORE INTO event_members(event_id, rel) VALUES(?1, ?2)")?;
            for rel in rels {
                stmt.execute(params![id, rel])?;
            }
        }
        tx.commit()
    }

    pub fn remove_from_event(&self, id: i64, rels: &[String]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt =
                tx.prepare("DELETE FROM event_members WHERE event_id = ?1 AND rel = ?2")?;
            for rel in rels {
                stmt.execute(params![id, rel])?;
            }
            // Tag-like lifecycle: removing the last photo removes the event.
            tx.execute(
                "DELETE FROM events
                 WHERE id = ?1
                   AND NOT EXISTS (SELECT 1 FROM event_members m WHERE m.event_id = ?1)",
                params![id],
            )?;
        }
        tx.commit()
    }

    /// Event names per rel-path at or under a prefix, in one query. Ordered by
    /// event id, so `[0]` is each item's primary (first-joined) event.
    pub fn events_under(&self, prefix: &str) -> HashMap<String, Vec<String>> {
        let conn = self.conn.lock();
        let (sql, bind): (&str, Option<String>) = if prefix.is_empty() {
            (
                "SELECT m.rel, e.name FROM event_members m
                 JOIN events e ON e.id = m.event_id ORDER BY e.id",
                None,
            )
        } else {
            (
                "SELECT m.rel, e.name FROM event_members m
                 JOIN events e ON e.id = m.event_id
                 WHERE m.rel = ?1 OR m.rel LIKE ?2 ORDER BY e.id",
                Some(format!("{prefix}/%")),
            )
        };
        let mut stmt = match conn.prepare(sql) {
            Ok(s) => s,
            Err(_) => return HashMap::new(),
        };
        let map = |r: &rusqlite::Row<'_>| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?));
        let rows = match &bind {
            None => stmt.query_map([], map),
            Some(like) => stmt.query_map(params![prefix, like], map),
        };
        let mut out: HashMap<String, Vec<String>> = HashMap::new();
        if let Ok(it) = rows {
            for (rel, name) in it.flatten() {
                out.entry(rel).or_default().push(name);
            }
        }
        out
    }

    // ── catalog integrity (missing files / relink) ───────────────────────────

    /// Every rel-path the catalog holds USER metadata for — the set worth
    /// protecting across a manual file move. Deliberately excludes `captures`
    /// and `dir_counts` (regenerable caches) and rows whose decision is entirely
    /// default, so an unrated file that was merely looked at never becomes a
    /// "missing photo" the user has to resolve.
    pub fn tracked_rels(&self) -> Vec<String> {
        let conn = self.conn.lock();
        let mut stmt = match conn.prepare(
            "SELECT rel FROM decisions
               WHERE rating <> 0 OR label IS NOT NULL OR flag IS NOT NULL
             UNION SELECT rel FROM tags
             UNION SELECT rel FROM trims
             UNION SELECT rel FROM develops
             UNION SELECT rel FROM video_segments
             UNION SELECT rel FROM event_members",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], |r| r.get::<_, String>(0));
        match rows {
            Ok(it) => it.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// When each file was changed and how large it was, in seconds and bytes, as
    /// noted when its date, length or shape was read. Files never read aren't in it.
    pub fn stamps(&self) -> HashMap<String, (i64, i64)> {
        let conn = self.conn.lock();
        let read = || -> rusqlite::Result<HashMap<String, (i64, i64)>> {
            let mut st = conn.prepare(
                "SELECT rel, mtime, size FROM shapes UNION ALL SELECT rel, mtime, size FROM durations
                 UNION ALL SELECT rel, mtime, size FROM captures",
            )?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
            rows.collect()
        };
        read().unwrap_or_default()
    }

    /// Replace the whole missing set with `rels`, preserving the `since`
    /// timestamp of entries that were already flagged.
    pub fn set_missing(&self, rels: &[String]) -> rusqlite::Result<()> {
        let ts = now();
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt =
                tx.prepare("INSERT OR IGNORE INTO missing(rel, since) VALUES(?1, ?2)")?;
            for rel in rels {
                stmt.execute(params![rel, ts])?;
            }
            // Anything no longer in the set has been found again.
            let mut keep = tx.prepare("SELECT rel FROM missing")?;
            let existing: Vec<String> = keep
                .query_map([], |r| r.get::<_, String>(0))?
                .filter_map(|r| r.ok())
                .collect();
            drop(keep);
            let wanted: std::collections::HashSet<&String> = rels.iter().collect();
            let mut del = tx.prepare("DELETE FROM missing WHERE rel = ?1")?;
            for rel in existing.iter().filter(|r| !wanted.contains(r)) {
                del.execute(params![rel])?;
            }
        }
        tx.commit()
    }

    pub fn clear_missing(&self, rels: &[String]) {
        let conn = self.conn.lock();
        for rel in rels {
            let _ = conn.execute("DELETE FROM missing WHERE rel = ?1", params![rel]);
        }
    }

    /// Missing rel-paths at or under a prefix ("" = the whole catalog).
    pub fn missing_under(&self, prefix: &str) -> Vec<String> {
        let conn = self.conn.lock();
        // Compared, not LIKE: there `_` stands for any letter, so "Trip_1" had
        // the files of "TripA1" as well. '0' is the character after '/'.
        let Ok(mut stmt) = conn.prepare("SELECT rel FROM missing WHERE ?1 = '' OR rel = ?1 OR (rel >= ?1 || '/' AND rel < ?1 || '0') ORDER BY rel") else {
            return Vec::new();
        };
        let rows = stmt.query_map([prefix], |r| r.get::<_, String>(0));
        rows.map(|it| it.flatten().collect()).unwrap_or_default()
    }

    // ── per-folder media counts (left-pane badges) ──────────────────────────

    /// All cached folder counts: absolute path → recursive media count. Small
    /// (one row per folder ever counted); the caller picks the paths it needs.
    pub fn get_counts(&self) -> HashMap<String, i64> {
        let conn = self.conn.lock();
        let mut stmt = match conn.prepare("SELECT path, count FROM dir_counts") {
            Ok(s) => s,
            Err(_) => return HashMap::new(),
        };
        let rows =
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)));
        match rows {
            Ok(it) => it.filter_map(|r| r.ok()).collect(),
            Err(_) => HashMap::new(),
        }
    }

    /// Upsert many (absolute path, count) rows in one transaction.
    pub fn set_counts(&self, rows: &[(String, i64)]) -> rusqlite::Result<()> {
        let ts = now();
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO dir_counts(path, count, computed_at) VALUES(?1, ?2, ?3)
                 ON CONFLICT(path) DO UPDATE SET count = ?2, computed_at = ?3",
            )?;
            for (path, c) in rows {
                stmt.execute(params![path, c, ts])?;
            }
        }
        tx.commit()
    }

    /// Drop every cached count (the user asked to recompute folder badges).
    pub fn clear_counts(&self) {
        let conn = self.conn.lock();
        let _ = conn.execute("DELETE FROM dir_counts", []);
    }

    /// Every clip's marked ranges at or under a rel-prefix, in one pass: its
    /// subclip segments if it has any, else its trim as one range. What the
    /// library shows as "✂ 2" on a tile and hands to the Edit window on a drag.
    pub fn ranges_under(&self, prefix: &str) -> HashMap<String, Vec<VideoSegment>> {
        let conn = self.conn.lock();
        let like = format!("{prefix}/%");
        let all = prefix.is_empty();
        let mut out: HashMap<String, Vec<VideoSegment>> = HashMap::new();
        let filter = if all { "" } else { " WHERE rel = ?1 OR rel LIKE ?2" };
        if let Ok(mut st) = conn.prepare(&format!("SELECT rel, in_s, out_s, more FROM video_segments{filter} ORDER BY rel, idx")) {
            let row = |r: &rusqlite::Row<'_>| Ok((r.get::<_, String>(0)?, VideoSegment { in_s: r.get(1)?, out_s: r.get(2)?, more: SegmentMore::read(r.get(3)?) }));
            let rows = if all {
                st.query_map([], row).map(|it| it.flatten().collect::<Vec<_>>())
            } else {
                st.query_map(params![prefix, like], row).map(|it| it.flatten().collect::<Vec<_>>())
            };
            for (rel, seg) in rows.unwrap_or_default() {
                out.entry(rel).or_default().push(seg);
            }
        }
        let with_segments: std::collections::HashSet<String> = out.keys().cloned().collect();
        let mut trims: HashMap<String, Vec<VideoSegment>> = HashMap::new();
        if let Ok(mut st) = conn.prepare(&format!("SELECT rel, in_s, out_s FROM trims{filter}")) {
            let rows = if all {
                st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?)))
                    .map(|it| it.flatten().collect::<Vec<_>>())
            } else {
                st.query_map(params![prefix, like], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?)))
                    .map(|it| it.flatten().collect::<Vec<_>>())
            };
            if let Ok(rows) = rows {
                for (rel, in_s, out_s) in rows {
                    if !with_segments.contains(&rel) {
                        trims.insert(rel, vec![VideoSegment { in_s, out_s, ..Default::default() }]);
                    }
                }
            }
        }
        out.extend(trims);
        out
    }

    /// Stored trim in/out (seconds) for a clip, if any.
    pub fn get_trim(&self, rel: &str) -> Option<(f64, f64)> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT in_s, out_s FROM trims WHERE rel = ?1",
            params![rel],
            |r| Ok((r.get::<_, f64>(0)?, r.get::<_, f64>(1)?)),
        )
        .ok()
    }

    pub fn set_trim(&self, rel: &str, in_s: f64, out_s: f64) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO trims(rel, in_s, out_s) VALUES(?1, ?2, ?3)
             ON CONFLICT(rel) DO UPDATE SET in_s = ?2, out_s = ?3",
            params![rel, in_s, out_s],
        )?;
        Ok(())
    }

    pub fn clear_trim(&self, rel: &str) {
        let conn = self.conn.lock();
        let _ = conn.execute("DELETE FROM trims WHERE rel = ?1", params![rel]);
    }

    /// Save Develop settings for photos, or take them away (`None`).
    pub fn set_develops(&self, rows: &[(String, Option<Develop>)]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let t = now();
        for (rel, d) in rows {
            match d {
                Some(d) => tx.execute(
                    "INSERT INTO develops(rel, json, updated) VALUES(?1, ?2, ?3)
                     ON CONFLICT(rel) DO UPDATE SET json = ?2, updated = ?3",
                    params![rel, serde_json::to_string(d).unwrap_or_default(), t],
                )?,
                None => tx.execute("DELETE FROM develops WHERE rel = ?1", params![rel])?,
            };
        }
        tx.commit()?;
        self.tell_changed(&conn, rows.iter().map(|(rel, _)| rel));
        Ok(())
    }

    /// An error is not "none": what is shown here is written back as a whole.
    pub fn get_video_segments(&self, rel: &str) -> rusqlite::Result<Vec<VideoSegment>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT in_s, out_s, more FROM video_segments WHERE rel = ?1 ORDER BY idx")?;
        let rows = stmt.query_map(params![rel], |r| Ok(VideoSegment { in_s: r.get(0)?, out_s: r.get(1)?, more: SegmentMore::read(r.get(2)?) }))?;
        rows.collect()
    }

    pub fn set_video_segments(&self, rel: &str, segments: &[VideoSegment]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM video_segments WHERE rel = ?1", params![rel])?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO video_segments(rel, idx, in_s, out_s, more) VALUES(?1, ?2, ?3, ?4, ?5)",
            )?;
            for (idx, segment) in segments.iter().enumerate() {
                stmt.execute(params![rel, idx as i64, segment.in_s, segment.out_s, segment.more.json()])?;
            }
        }
        tx.commit()
    }

    // ── capture-date cache ───────────────────────────────────────────────────

    /// Cached captures at or under a rel-prefix: rel → (captured, mtime, size).
    /// One query for the whole subtree (mirrors `get_under`); the caller checks
    /// (mtime, size) to decide whether a row is still valid.
    pub fn captures_under(&self, prefix: &str) -> HashMap<String, (i64, i64, i64)> {
        let conn = self.conn.lock();
        let (sql, like): (&str, String) = if prefix.is_empty() {
            (
                "SELECT rel, captured, mtime, size FROM captures",
                String::new(),
            )
        } else {
            (
                "SELECT rel, captured, mtime, size FROM captures WHERE rel = ?1 OR rel LIKE ?2",
                format!("{prefix}/%"),
            )
        };
        let mut stmt = match conn.prepare(sql) {
            Ok(s) => s,
            Err(_) => return HashMap::new(),
        };
        let map = |r: &rusqlite::Row<'_>| {
            Ok((
                r.get::<_, String>(0)?,
                (r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?),
            ))
        };
        let rows = if prefix.is_empty() {
            stmt.query_map([], map)
        } else {
            stmt.query_map(params![prefix, like], map)
        };
        match rows {
            Ok(it) => it.filter_map(|r| r.ok()).collect(),
            Err(_) => HashMap::new(),
        }
    }

    /// Cached video lengths at or under a rel-path prefix: rel → (duration, mtime, size).
    pub fn durations_under(&self, prefix: &str) -> HashMap<String, (f64, i64, i64)> {
        let conn = self.conn.lock();
        let (sql, like): (&str, String) = if prefix.is_empty() {
            ("SELECT rel, duration, mtime, size FROM durations", String::new())
        } else {
            (
                "SELECT rel, duration, mtime, size FROM durations WHERE rel = ?1 OR rel LIKE ?2",
                format!("{prefix}/%"),
            )
        };
        let mut stmt = match conn.prepare(sql) {
            Ok(s) => s,
            Err(_) => return HashMap::new(),
        };
        let map = |r: &rusqlite::Row<'_>| {
            Ok((
                r.get::<_, String>(0)?,
                (r.get::<_, f64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?),
            ))
        };
        let rows = if prefix.is_empty() {
            stmt.query_map([], map)
        } else {
            stmt.query_map(params![prefix, like], map)
        };
        match rows {
            Ok(it) => it.filter_map(|r| r.ok()).collect(),
            Err(_) => HashMap::new(),
        }
    }

    /// Upsert many duration rows (rel, duration, mtime, size) in one transaction.
    pub fn set_duration_many(&self, rows: &[(String, f64, i64, i64)]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO durations(rel, duration, mtime, size) VALUES(?1, ?2, ?3, ?4)
                 ON CONFLICT(rel) DO UPDATE SET duration = ?2, mtime = ?3, size = ?4",
            )?;
            for (rel, duration, mtime, size) in rows {
                stmt.execute(params![rel, duration, mtime, size])?;
            }
        }
        tx.commit()
    }

    /// Cached display sizes at or under a rel-path prefix: rel → (w, h, mtime, size).
    pub fn shapes_under(&self, prefix: &str) -> HashMap<String, (u32, u32, i64, i64)> {
        let conn = self.conn.lock();
        let read = || -> rusqlite::Result<HashMap<String, (u32, u32, i64, i64)>> {
            let mut stmt = conn.prepare(
                "SELECT rel, w, h, mtime, size FROM shapes WHERE ?1 = '' OR rel = ?1 OR rel LIKE ?2",
            )?;
            let rows = stmt.query_map(params![prefix, format!("{prefix}/%")], |r| {
                Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            })?;
            rows.collect()
        };
        read().unwrap_or_default()
    }

    /// Upsert many (rel, w, h, mtime, size) rows in one transaction.
    pub fn set_shape_many(&self, rows: &[(String, u32, u32, i64, i64)]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO shapes(rel, w, h, mtime, size) VALUES(?1, ?2, ?3, ?4, ?5)",
            )?;
            for (rel, w, h, mtime, size) in rows {
                stmt.execute(params![rel, w, h, mtime, size])?;
            }
        }
        tx.commit()
    }

    /// Upsert many capture rows (rel, captured, mtime, size) in one transaction.
    pub fn set_capture_many(&self, rows: &[(String, i64, i64, i64)]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO captures(rel, captured, mtime, size) VALUES(?1, ?2, ?3, ?4)
                 ON CONFLICT(rel) DO UPDATE SET captured = ?2, mtime = ?3, size = ?4",
            )?;
            for (rel, captured, mtime, size) in rows {
                stmt.execute(params![rel, captured, mtime, size])?;
            }
        }
        tx.commit()
    }

    /// Fetch every decision at or under a rel-path prefix in a SINGLE query.
    /// `prefix` is the selected folder relative to the library root ("" = root).
    /// This replaces the old per-file loop, which did thousands of queries for a
    /// big folder. Matches the folder itself and everything beneath it.
    pub fn get_under(&self, prefix: &str) -> Vec<Decision> {
        let conn = self.conn.lock();
        let (sql, like): (&str, String) = if prefix.is_empty() {
            ("SELECT rel, rating, label, flag FROM decisions", String::new())
        } else {
            (
                "SELECT rel, rating, label, flag FROM decisions WHERE rel = ?1 OR rel LIKE ?2",
                format!("{prefix}/%"),
            )
        };
        let mut stmt = match conn.prepare(sql) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let map = |r: &rusqlite::Row<'_>| {
            Ok(Decision {
                rel: r.get(0)?,
                rating: r.get(1)?,
                label: r.get(2)?,
                flag: r.get(3)?,
            })
        };
        let rows = if prefix.is_empty() {
            stmt.query_map([], map)
        } else {
            stmt.query_map(params![prefix, like], map)
        };
        match rows {
            Ok(it) => it.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn set_rating(&self, rel: &str, rating: i64) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO decisions(rel, rating, updated_at) VALUES(?1, ?2, ?3)
             ON CONFLICT(rel) DO UPDATE SET rating = ?2, updated_at = ?3",
            params![rel, rating, now()],
        )?;
        Ok(())
    }

    pub fn set_label(&self, rel: &str, label: Option<String>) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO decisions(rel, label, updated_at) VALUES(?1, ?2, ?3)
             ON CONFLICT(rel) DO UPDATE SET label = ?2, updated_at = ?3",
            params![rel, label, now()],
        )?;
        Ok(())
    }

    pub fn set_flag(&self, rel: &str, flag: Option<String>) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO decisions(rel, flag, updated_at) VALUES(?1, ?2, ?3)
             ON CONFLICT(rel) DO UPDATE SET flag = ?2, updated_at = ?3",
            params![rel, flag, now()],
        )?;
        Ok(())
    }

    /// Batch upsert one column for many rel-paths in a single transaction —
    /// avoids firing thousands of IPC calls / writes on a "select all → reject".
    fn set_col_many(
        &self,
        col: &str,
        rels: &[String],
        val: rusqlite::types::Value,
    ) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let sql = format!(
                "INSERT INTO decisions(rel, {col}, updated_at) VALUES(?1, ?2, ?3)
                 ON CONFLICT(rel) DO UPDATE SET {col} = ?2, updated_at = ?3"
            );
            let mut stmt = tx.prepare(&sql)?;
            let t = now();
            for rel in rels {
                stmt.execute(params![rel, val, t])?;
            }
        }
        tx.commit()
    }

    pub fn set_rating_many(&self, rels: &[String], rating: i64) -> rusqlite::Result<()> {
        self.set_col_many("rating", rels, rating.into())
    }

    pub fn set_label_many(&self, rels: &[String], label: Option<String>) -> rusqlite::Result<()> {
        self.set_col_many("label", rels, label.into())
    }

    pub fn set_flag_many(&self, rels: &[String], flag: Option<String>) -> rusqlite::Result<()> {
        self.set_col_many("flag", rels, flag.into())
    }

    /// All rel-paths currently carrying a given flag (e.g. "reject"), across the
    /// whole catalog. Used to build the delete-sweep list.
    pub fn list_by_flag(&self, flag: &str) -> Vec<String> {
        let conn = self.conn.lock();
        let mut stmt = match conn.prepare("SELECT rel FROM decisions WHERE flag = ?1") {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map(params![flag], |r| r.get::<_, String>(0));
        match rows {
            Ok(it) => it.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Drop the catalog rows of files that are gone for good. All of them or, when
    /// that fails, none.
    pub fn forget(&self, rels: &[String]) -> rusqlite::Result<()> {
        // One write to the disk for all of them. On its own, every row dropped
        // waits for the disk: 300 files took 50 seconds on a hard drive.
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for rel in rels {
            Self::forget_in(&tx, rel)?;
        }
        tx.commit()?;
        self.tell_changed(&conn, rels);
        Ok(())
    }

    pub(crate) fn forget_in(conn: &Connection, rel: &str) -> rusqlite::Result<()> {
        for table in ["decisions", "tags", "trims", "develops", "video_segments", "captures", "event_members", "missing"] {
            conn.prepare_cached(&format!("DELETE FROM {table} WHERE rel = ?1"))?.execute([rel])?;
        }
        conn.execute("UPDATE events SET cover_rel = NULL WHERE cover_rel = ?1", params![rel])?;
        crate::library_db::forget_caches(conn, rel)
    }

    /// Move per-file metadata after the original file is physically moved.
    /// Existing rows at the destination are replaced because the filesystem move
    /// has already uniquified the target path, so any destination row is stale.
    /// But never by nothing: a file without marks leaves the ones there alone.
    pub fn move_media_entries(&self, pairs: &[(String, String)]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        Self::move_in(&tx, pairs)?;
        tx.commit()?;
        self.tell_changed(&conn, pairs.iter().flat_map(|(from, to)| [from, to]));
        Ok(())
    }

    pub(crate) fn move_in(tx: &Connection, pairs: &[(String, String)]) -> rusqlite::Result<()> {
        {
            let t = now();
            for (from, to) in pairs {
                crate::moves::cross_out_in(tx, crate::moves::Kind::Move, from)?;
                if from == to {
                    // Found where it was. (Clearing the "destination" first used
                    // to wipe its marks here.)
                    tx.execute("DELETE FROM missing WHERE rel = ?1", params![from])?;
                    continue;
                }
                if !crate::moves::marked_in(tx, from)? {
                    tx.execute("DELETE FROM decisions WHERE rel = ?1", params![from])?;
                    tx.execute("UPDATE OR REPLACE captures SET rel = ?2 WHERE rel = ?1", params![from, to])?;
                    crate::library_db::move_caches(tx, from, to)?;
                    tx.execute("DELETE FROM missing WHERE rel = ?1 OR rel = ?2", params![from, to])?;
                    continue;
                }
                tx.execute("DELETE FROM decisions WHERE rel = ?1", params![to])?;
                tx.execute(
                    "UPDATE decisions SET rel = ?2, updated_at = ?3 WHERE rel = ?1",
                    params![from, to, t],
                )?;

                tx.execute("DELETE FROM tags WHERE rel = ?1", params![to])?;
                tx.execute(
                    "INSERT OR IGNORE INTO tags(rel, tag)
                     SELECT ?2, tag FROM tags WHERE rel = ?1",
                    params![from, to],
                )?;
                tx.execute("DELETE FROM tags WHERE rel = ?1", params![from])?;

                tx.execute("DELETE FROM trims WHERE rel = ?1", params![to])?;
                tx.execute(
                    "INSERT INTO trims(rel, in_s, out_s)
                     SELECT ?2, in_s, out_s FROM trims WHERE rel = ?1",
                    params![from, to],
                )?;
                tx.execute("DELETE FROM trims WHERE rel = ?1", params![from])?;

                tx.execute("DELETE FROM develops WHERE rel = ?1", params![to])?;
                tx.execute("UPDATE develops SET rel = ?2 WHERE rel = ?1", params![from, to])?;

                tx.execute("DELETE FROM video_segments WHERE rel = ?1", params![to])?;
                tx.execute(
                    "INSERT INTO video_segments(rel, idx, in_s, out_s, more)
                     SELECT ?2, idx, in_s, out_s, more FROM video_segments WHERE rel = ?1",
                    params![from, to],
                )?;
                tx.execute("DELETE FROM video_segments WHERE rel = ?1", params![from])?;

                tx.execute("DELETE FROM captures WHERE rel = ?1", params![to])?;
                tx.execute(
                    "INSERT INTO captures(rel, captured, mtime, size)
                     SELECT ?2, captured, mtime, size FROM captures WHERE rel = ?1",
                    params![from, to],
                )?;
                tx.execute("DELETE FROM captures WHERE rel = ?1", params![from])?;
                crate::library_db::move_caches(tx, from, to)?;

                // Event membership travels with the file, and an event whose
                // cover was this file keeps its cover. Both are why a move made
                // through FoxCull is safe where a move made in Explorer is not.
                tx.execute("DELETE FROM event_members WHERE rel = ?1", params![to])?;
                tx.execute(
                    "UPDATE event_members SET rel = ?2 WHERE rel = ?1",
                    params![from, to],
                )?;
                tx.execute(
                    "UPDATE events SET cover_rel = ?2 WHERE cover_rel = ?1",
                    params![from, to],
                )?;
                // The file is accounted for at its new home — clear any "?" flag
                // on either end so a relink resolves the entry immediately.
                tx.execute(
                    "DELETE FROM missing WHERE rel = ?1 OR rel = ?2",
                    params![from, to],
                )?;
            }
            tx.execute("DELETE FROM dir_counts", [])?;
        }
        Ok(())
    }

    /// Everything the catalog knows about each rel, for carrying it to another
    /// path or another drive's catalog (`import_entries`). Rels with nothing
    /// recorded come back with an empty `MediaMeta`. What can't be read is an
    /// error, never an empty record: that one would be written over the marks.
    pub fn export_entries(&self, rels: &[String]) -> rusqlite::Result<Vec<MediaMeta>> {
        Self::export_in(&self.conn.lock(), rels)
    }

    pub(crate) fn export_in(conn: &Connection, rels: &[String]) -> rusqlite::Result<Vec<MediaMeta>> {
        rels.iter()
            .map(|rel| {
                let one = |sql: &str| -> rusqlite::Result<Vec<String>> {
                    conn.prepare_cached(sql)?.query_map(params![rel], |r| r.get::<_, String>(0))?.collect()
                };
                Ok(MediaMeta {
                    decision: conn
                        .query_row(
                            "SELECT rating, label, flag FROM decisions WHERE rel = ?1",
                            params![rel],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                        )
                        .optional()?,
                    tags: one("SELECT tag FROM tags WHERE rel = ?1")?,
                    trim: conn
                        .query_row("SELECT in_s, out_s FROM trims WHERE rel = ?1", params![rel], |r| {
                            Ok((r.get(0)?, r.get(1)?))
                        })
                        .optional()?,
                    develop: one("SELECT json FROM develops WHERE rel = ?1")?.pop(),
                    segments: conn
                        .prepare_cached("SELECT idx, in_s, out_s FROM video_segments WHERE rel = ?1 ORDER BY idx")?
                        .query_map(params![rel], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                        .collect::<rusqlite::Result<_>>()?,
                    segments_more: conn
                        .prepare_cached("SELECT idx, more FROM video_segments WHERE rel = ?1 AND more IS NOT NULL ORDER BY idx")?
                        .query_map(params![rel], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<rusqlite::Result<_>>()?,
                    capture: conn
                        .query_row("SELECT captured, mtime, size FROM captures WHERE rel = ?1", params![rel], |r| {
                            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                        })
                        .optional()?,
                    duration: conn
                        .query_row("SELECT duration, mtime, size FROM durations WHERE rel = ?1", params![rel], |r| {
                            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                        })
                        .optional()?,
                    events: one(
                        "SELECT e.name FROM event_members m JOIN events e ON e.id = m.event_id
                          WHERE m.rel = ?1 ORDER BY e.id",
                    )?,
                    camera: crate::library_db::camera_of(conn, rel),
                    clip: conn
                        .prepare_cached("SELECT source, in_s, out_s FROM clips WHERE rel = ?1")?
                        .query_row(params![rel], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                        .optional()?,
                    apart: !one("SELECT rel FROM apart WHERE rel = ?1")?.is_empty(),
                    covers: one("SELECT name FROM events WHERE cover_rel = ?1 ORDER BY id")?,
                })
            })
            .collect()
    }

    /// Write `MediaMeta` under new rels, replacing whatever those rels had. Events
    /// are matched by name (created here if this catalog has no such event), so
    /// a trip's photos moved to another drive stay in their trip.
    /// A record without marks replaces none: it only brings its caches.
    pub fn import_entries(&self, rows: &[(String, MediaMeta)]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        Self::import_in(&tx, rows)?;
        tx.commit()?;
        self.tell_changed(&conn, rows.iter().map(|(rel, _)| rel));
        Ok(())
    }

    pub(crate) fn import_in(tx: &Connection, rows: &[(String, MediaMeta)]) -> rusqlite::Result<()> {
        {
            let t = now();
            for (rel, m) in rows {
                let marks: &[&str] = if crate::away::has_marks(m) { &["decisions", "tags", "trims", "develops", "video_segments", "event_members", "apart", "clips"] } else { &[] };
                for table in marks.iter().chain(&["captures", "durations", "missing", "cameras"]) {
                    tx.prepare_cached(&format!("DELETE FROM {table} WHERE rel = ?1"))?.execute(params![rel])?;
                }
                if let (Some((rating, label, flag)), false) = (&m.decision, marks.is_empty()) {
                    tx.execute(
                        "INSERT INTO decisions(rel, rating, label, flag, updated_at) VALUES(?1, ?2, ?3, ?4, ?5)",
                        params![rel, rating, label, flag, t],
                    )?;
                }
                for tag in &m.tags {
                    tx.execute("INSERT OR IGNORE INTO tags(rel, tag) VALUES(?1, ?2)", params![rel, tag])?;
                }
                if let Some((a, b)) = m.trim {
                    tx.execute("INSERT INTO trims(rel, in_s, out_s) VALUES(?1, ?2, ?3)", params![rel, a, b])?;
                }
                if let Some(json) = &m.develop {
                    tx.execute("INSERT INTO develops(rel, json, updated) VALUES(?1, ?2, ?3)", params![rel, json, t])?;
                }
                for (idx, a, b) in &m.segments {
                    let more = m.segments_more.iter().find(|(i, _)| i == idx).map(|(_, j)| j);
                    tx.execute(
                        "INSERT INTO video_segments(rel, idx, in_s, out_s, more) VALUES(?1, ?2, ?3, ?4, ?5)",
                        params![rel, idx, a, b, more],
                    )?;
                }
                if let Some((c, mt, sz)) = m.capture {
                    tx.execute(
                        "INSERT INTO captures(rel, captured, mtime, size) VALUES(?1, ?2, ?3, ?4)",
                        params![rel, c, mt, sz],
                    )?;
                }
                if let Some((d, mt, sz)) = m.duration {
                    tx.execute(
                        "INSERT INTO durations(rel, duration, mtime, size) VALUES(?1, ?2, ?3, ?4)",
                        params![rel, d, mt, sz],
                    )?;
                }
                if let Some(c) = &m.camera {
                    crate::library_db::put_camera(tx, rel, c)?;
                }
                if let Some((source, a, b)) = &m.clip {
                    tx.execute("INSERT OR REPLACE INTO clips(rel, source, in_s, out_s) VALUES(?1, ?2, ?3, ?4)", params![rel, source, a, b])?;
                }
                for name in &m.events {
                    tx.execute(
                        "INSERT OR IGNORE INTO events(name, created_at) VALUES(?1, ?2)",
                        params![name, t],
                    )?;
                    tx.execute(
                        "INSERT OR IGNORE INTO event_members(event_id, rel)
                         SELECT id, ?2 FROM events WHERE name = ?1",
                        params![name, rel],
                    )?;
                }
                if m.apart {
                    tx.execute("INSERT OR IGNORE INTO apart(rel) VALUES(?1)", params![rel])?;
                }
                // Its cover, unless the event was given another one meanwhile.
                for name in &m.covers {
                    tx.execute("UPDATE events SET cover_rel = ?2 WHERE name = ?1 AND cover_rel IS NULL", params![name, rel])?;
                }
            }
            tx.execute("DELETE FROM dir_counts", [])?;
        }
        Ok(())
    }

    /// Out of the catalog and in again, for tests.
    #[cfg(test)]
    pub fn copy_media_entries(&self, pairs: &[(String, String)]) -> rusqlite::Result<()> {
        let froms: Vec<String> = pairs.iter().map(|(f, _)| f.clone()).collect();
        let mut metas = self.export_entries(&froms)?;
        crate::clips::along(&mut metas, pairs);
        let rows: Vec<(String, MediaMeta)> = pairs.iter().map(|(_, to)| to.clone()).zip(metas).collect();
        self.import_entries(&rows)
    }

    // ── tags ────────────────────────────────────────────────────────────────

    /// Every tag at or under a rel-prefix, grouped by rel-path, in one query.
    pub fn tags_under(&self, prefix: &str) -> HashMap<String, Vec<String>> {
        let conn = self.conn.lock();
        let (sql, bind): (&str, Option<String>) = if prefix.is_empty() {
            ("SELECT rel, tag FROM tags ORDER BY tag", None)
        } else {
            (
                "SELECT rel, tag FROM tags WHERE rel = ?1 OR rel LIKE ?2 ORDER BY tag",
                Some(format!("{prefix}/%")),
            )
        };
        let mut stmt = match conn.prepare(sql) {
            Ok(s) => s,
            Err(_) => return HashMap::new(),
        };
        let map = |r: &rusqlite::Row<'_>| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?));
        let rows = match &bind {
            None => stmt.query_map([], map),
            Some(like) => stmt.query_map(params![prefix, like], map),
        };
        let mut out: HashMap<String, Vec<String>> = HashMap::new();
        if let Ok(it) = rows {
            for (rel, tag) in it.flatten() {
                out.entry(rel).or_default().push(tag);
            }
        }
        out
    }

    /// Distinct tag names across the whole catalog (for the filter UI), with usage
    /// counts, most-used first.
    pub fn all_tags(&self) -> Vec<(String, i64)> {
        let conn = self.conn.lock();
        let mut stmt = match conn
            .prepare("SELECT tag, COUNT(*) FROM tags GROUP BY tag ORDER BY COUNT(*) DESC, tag")
        {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)));
        match rows {
            Ok(it) => it.flatten().collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Add `tag` to many rel-paths in one transaction (idempotent).
    pub fn add_tag_many(&self, rels: &[String], tag: &str) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt =
                tx.prepare("INSERT OR IGNORE INTO tags(rel, tag) VALUES(?1, ?2)")?;
            for rel in rels {
                stmt.execute(params![rel, tag])?;
            }
        }
        tx.commit()
    }

    /// Remove `tag` from many rel-paths in one transaction.
    pub fn remove_tag_many(&self, rels: &[String], tag: &str) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare("DELETE FROM tags WHERE rel = ?1 AND tag = ?2")?;
            for rel in rels {
                stmt.execute(params![rel, tag])?;
            }
        }
        tx.commit()
    }

    // ── trash (in-app, per-drive recycle) ─────────────────────────────────────

    /// Files in the Trash that have no row, as (stored, orig, name, at). One that
    /// has a row meanwhile keeps it: that one knows where the file came from.
    pub fn add_trash_many(
        &self,
        rows: &[(String, String, String, i64)],
    ) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO trash(stored, orig, name, deleted_at) VALUES(?1, ?2, ?3, ?4)",
            )?;
            for (stored, orig, name, at) in rows {
                stmt.execute(params![stored, orig, name, at])?;
            }
        }
        tx.commit()
    }

    /// All trashed files, most recently rejected first.
    pub fn list_trash(&self) -> Vec<TrashRow> {
        self.trash_rows().unwrap_or_default()
    }

    /// The same, for what must not take an error for an empty Trash.
    pub fn trash_rows(&self) -> rusqlite::Result<Vec<TrashRow>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT stored, orig, name, deleted_at FROM trash ORDER BY deleted_at DESC")?;
        let rows = stmt.query_map([], |r| {
            Ok(TrashRow {
                stored: r.get(0)?,
                orig: r.get(1)?,
                name: r.get(2)?,
                deleted_at: r.get(3)?,
            })
        })?;
        rows.collect()
    }
}

#[cfg(test)]
mod transfer_tests {
    use super::{develops_in, Catalog, Develop, MediaMeta};

    fn temp_catalog(tag: &str) -> (Catalog, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("foxcull-cat-{tag}-{}-{}", std::process::id(), super::now()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("catalog.sqlite");
        (Catalog::open(&path).unwrap(), dir)
    }

    /// A file moved to another drive keeps everything: its marks, tags, trims,
    /// segments, cached dates and lengths, and its events (matched by name,
    /// created in the destination catalog when it has no such event).
    /// Develop settings go wherever the file goes, and go away with it.
    fn open(tag: &str) -> (super::Catalog, std::path::PathBuf) {
        let d = std::env::temp_dir().join(format!("foxcull-cat-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        (super::Catalog::open(&d.join("catalog.sqlite")).unwrap(), d)
    }

    /// Nothing known about a file is no reason to forget what is known here.
    #[test]
    fn an_empty_record_replaces_nothing() {
        let (c, d) = open("empty");
        c.set_rating("a.jpg", 5).unwrap();
        c.add_tag_many(&["a.jpg".into()], "lake").unwrap();
        c.set_missing(&["a.jpg".into()]).unwrap();
        c.import_entries(&[("a.jpg".into(), super::MediaMeta::default())]).unwrap();
        let m = c.export_entries(&["a.jpg".into()]).unwrap().remove(0);
        assert_eq!((m.decision.map(|x| x.0), m.tags), (Some(5), vec!["lake".to_string()]));
        // It is there, though: that much an empty record says.
        assert!(c.missing_under("").is_empty());
        // One that says something counts, whole.
        c.import_entries(&[("a.jpg".into(), super::MediaMeta { decision: Some((2, None, None)), ..Default::default() })]).unwrap();
        let m = c.export_entries(&["a.jpg".into()]).unwrap().remove(0);
        assert_eq!((m.decision.map(|x| x.0), m.tags.len()), (Some(2), 0));
        drop(c);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// `_` and `%` in a folder's name are letters like any other.
    #[test]
    fn missing_files_of_one_folder_only() {
        let (c, d) = open("under");
        let all = ["100%/a.jpg", "1000/a.jpg", "Trip_1/a.jpg", "Trip_1/Day/b.jpg", "Trip_10/a.jpg", "TripA1/a.jpg", "top.jpg"].map(String::from);
        c.set_missing(&all).unwrap();
        assert_eq!(c.missing_under("Trip_1"), ["Trip_1/Day/b.jpg", "Trip_1/a.jpg"]);
        assert_eq!(c.missing_under("100%"), ["100%/a.jpg"]);
        assert_eq!(c.missing_under("").len(), all.len());
        drop(c);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn develop_settings_follow_the_file() {
        let dir = std::env::temp_dir().join(format!("foxcull-develops-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let c = Catalog::open(&dir.join("a.sqlite")).unwrap();
        let d = Develop { exposure: 0.5, look: Some("clean".into()), ..Develop::default() };
        c.set_develops(&[("a.NEF".into(), Some(d.clone())), ("b.NEF".into(), Some(d.clone()))]).unwrap();
        assert!(c.tracked_rels().contains(&"a.NEF".to_string()));
        c.move_media_entries(&[("a.NEF".into(), "Trip/a.NEF".into())]).unwrap();
        let all = develops_in(&c.conn.lock());
        assert!(!all.contains_key("a.NEF") && *all["Trip/a.NEF"] == d);
        // To another drive's catalog, and as a copy.
        let other = Catalog::open(&dir.join("b.sqlite")).unwrap();
        let rows = c.export_entries(&["Trip/a.NEF".into()]).unwrap().into_iter().map(|m| ("x/a.NEF".to_string(), m)).collect::<Vec<_>>();
        other.import_entries(&rows).unwrap();
        assert_eq!(*develops_in(&other.conn.lock())["x/a.NEF"], d);
        c.copy_media_entries(&[("b.NEF".into(), "b (2).NEF".into())]).unwrap();
        c.forget(&["b.NEF".into()]).unwrap();
        let all = develops_in(&c.conn.lock());
        assert!(!all.contains_key("b.NEF") && *all["b (2).NEF"] == d);
        c.set_develops(&[("b (2).NEF".into(), None)]).unwrap();
        assert_eq!(develops_in(&c.conn.lock()).len(), 1);
        drop((c, other));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn records_travel_between_catalogs() {
        let (a, da) = temp_catalog("a");
        let (b, db) = temp_catalog("b");
        let rel = "Trip/DJI_0001.MP4".to_string();
        a.set_rating(&rel, 4).unwrap();
        a.set_label(&rel, Some("green".into())).unwrap();
        a.set_flag(&rel, Some("pick".into())).unwrap();
        a.add_tag_many(std::slice::from_ref(&rel), "seattle").unwrap();
        a.set_trim(&rel, 1.5, 9.0).unwrap();
        let part = super::SegmentMore { stars: 4, frame: Some(super::CropFrame { x: 0.25, y: 0.5, zoom: 1.5 }), ..Default::default() };
        a.set_video_segments(&rel, &[super::VideoSegment { in_s: 2.0, out_s: 3.0, more: part }]).unwrap();
        a.set_capture_many(&[(rel.clone(), 1_790_000_000, 111, 222)]).unwrap();
        a.set_duration_many(&[(rel.clone(), 334.5, 111, 222)]).unwrap();
        let ev = a.create_event("USA trip").unwrap();
        a.add_to_event(ev, std::slice::from_ref(&rel)).unwrap();

        let metas = a.export_entries(std::slice::from_ref(&rel)).unwrap();
        assert_eq!(metas.len(), 1);
        let m = &metas[0];
        assert_eq!(m.decision, Some((4, Some("green".into()), Some("pick".into()))));
        assert_eq!(m.tags, vec!["seattle".to_string()]);
        assert_eq!(m.trim, Some((1.5, 9.0)));
        assert_eq!(m.segments, vec![(0, 2.0, 3.0)]);
        assert_eq!(m.capture, Some((1_790_000_000, 111, 222)));
        assert_eq!(m.duration, Some((334.5, 111, 222)));
        assert_eq!(m.events, vec!["USA trip".to_string()]);

        let to = "Merged/DJI_0001.MP4".to_string();
        b.import_entries(&[(to.clone(), m.clone())]).unwrap();
        assert_eq!(b.export_entries(std::slice::from_ref(&to)).unwrap(), metas);
        assert_eq!(b.list_events().iter().map(|e| e.name.clone()).collect::<Vec<_>>(), vec!["USA trip".to_string()]);

        // Copy within one catalog: both rels carry the record.
        a.copy_media_entries(&[(rel.clone(), "Copy/DJI_0001.MP4".into())]).unwrap();
        assert_eq!(a.export_entries(&["Copy/DJI_0001.MP4".into()]).unwrap(), metas);

        // The library's per-clip ranges: segments win over a trim; a trim
        // alone is one range; the prefix keeps other folders out.
        a.set_video_segments("Trip/B.MP4", &[super::VideoSegment { in_s: 1.0, out_s: 2.0, ..Default::default() }, super::VideoSegment { in_s: 5.0, out_s: 7.5, ..Default::default() }]).unwrap();
        a.set_trim("Trip/B.MP4", 0.5, 9.0).unwrap();
        a.set_trim("Trip/C.MP4", 3.0, 4.0).unwrap();
        a.set_trim("Other/D.MP4", 1.0, 2.0).unwrap();
        let r = a.ranges_under("Trip");
        assert_eq!(r["Trip/B.MP4"].iter().map(|s| (s.in_s, s.out_s)).collect::<Vec<_>>(), vec![(1.0, 2.0), (5.0, 7.5)]);
        assert_eq!(r["Trip/C.MP4"].iter().map(|s| (s.in_s, s.out_s)).collect::<Vec<_>>(), vec![(3.0, 4.0)]);
        assert_eq!(r["Trip/DJI_0001.MP4"].iter().map(|s| (s.in_s, s.out_s)).collect::<Vec<_>>(), vec![(2.0, 3.0)]);
        assert!(!r.contains_key("Other/D.MP4"));
        assert!(a.ranges_under("").contains_key("Other/D.MP4"));

        // Nothing recorded → an empty record, which imports as nothing.
        assert_eq!(a.export_entries(&["nope.jpg".into()]).unwrap(), vec![MediaMeta::default()]);
        drop((a, b));
        let _ = std::fs::remove_dir_all(da);
        let _ = std::fs::remove_dir_all(db);
    }
}

#[cfg(test)]
mod look_tests {
    use super::*;

    /// Another drive's catalog can be asked without a trace: no new files, no
    /// changed ones, and what is still in its log is found too.
    #[test]
    fn looking_leaves_nothing_behind() {
        let root = std::env::temp_dir().join(format!("foxcull-look-test-{}", std::process::id()));
        let (live, drive) = (root.join("live"), root.join("drive"));
        std::fs::create_dir_all(&live).unwrap();
        std::fs::create_dir_all(&drive).unwrap();
        let conn = Connection::open(live.join("catalog.sqlite")).unwrap();
        conn.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE durations(rel TEXT); INSERT INTO durations VALUES('Trip/a_1.mp4'); PRAGMA wal_checkpoint(TRUNCATE); INSERT INTO durations VALUES('Trip/b.mp4');").unwrap();
        // As a drive that was pulled out: the last row is only in the log.
        for f in ["catalog.sqlite", "catalog.sqlite-wal"] {
            std::fs::copy(live.join(f), drive.join(f)).unwrap();
        }
        let state = || {
            let mut v: Vec<_> = std::fs::read_dir(&drive).unwrap().flatten().map(|e| (e.file_name(), std::fs::read(e.path()).unwrap(), e.metadata().unwrap().modified().unwrap())).collect();
            v.sort();
            v
        };
        let before = state();
        let names = ["b.mp4".to_string(), "aX1.mp4".into(), "a_1.mp4".into()];
        assert_eq!(names_in(&drive.join("catalog.sqlite"), &names), [(0, "Trip/b.mp4".to_string()), (2, "Trip/a_1.mp4".into())]);
        assert!(before == state());
        assert!(names_in(&drive.join("none.sqlite"), &names).is_empty());
        drop(conn);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
