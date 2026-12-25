//! `_FoxCull/faces.sqlite`: every face found on a drive, and who it is.
//!
//! Apart from the catalog on purpose: it is large, it can be made again, and
//! deleting it must not touch a rating. Files are keyed like the catalog's rows
//! (path from the drive's root, checked against size and date), so nothing is
//! looked at twice, and a moved file keeps its names.
//!
//! What the owner said (`how = SAID`, `not_this`) is only ever changed by the
//! owner. Everything else is worked out again whenever there is more to go on.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::assign::Vector;

/// How a face got its person.
pub const NONE: i64 = 0;
/// Named by likeness.
pub const MATCHED: i64 = 1;
/// In a group of strangers.
pub const GROUPED: i64 = 2;
/// The owner said so.
pub const SAID: i64 = 3;

/// The one "person" that collects posters, statues and mistakes.
pub const THING: i64 = 1;

pub struct Store {
    conn: Mutex<Connection>,
}

#[derive(Clone, Debug)]
pub struct Pending {
    pub id: i64,
    pub rel: String,
    pub size: i64,
    pub video: bool,
}

/// One file as the scan found it.
#[derive(Clone, Debug)]
pub struct Seen {
    pub rel: String,
    pub size: i64,
    pub mtime: i64,
    pub video: bool,
}

/// A face as the engine hands it over.
#[derive(Clone, Debug)]
pub struct NewFace {
    /// left, top, width, height as parts of the upright picture
    pub at: [f32; 4],
    pub score: f32,
    pub quality: f32,
    /// Seconds into the video of the best frame.
    pub t: Option<f64>,
    /// That frame was found among the ones stored whole: `source::still` has to
    /// look for it the same way.
    pub keyed: bool,
    /// When this person is on screen, `[[from, to], …]` in seconds.
    pub spans: Vec<(f64, f64)>,
    pub vector: Vector,
}

/// A face with what is needed to decide who it is.
#[derive(Clone)]
pub struct Known {
    pub id: i64,
    pub file: i64,
    pub vector: Vector,
    pub quality: f32,
    pub spans: Vec<(f64, f64)>,
    pub person: Option<i64>,
    pub how: i64,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Face {
    pub id: i64,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub t: Option<f64>,
    pub spans: Vec<(f64, f64)>,
    pub person: Option<i64>,
    pub name: Option<String>,
    pub thing: bool,
    /// The owner said so (not only likeness).
    pub said: bool,
    /// Not sure enough to name: who it might be.
    pub maybe: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct PersonRow {
    pub id: i64,
    pub name: Option<String>,
    /// Files this person is in.
    pub count: i64,
    pub cover: Option<i64>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Counts {
    pub files: i64,
    pub done: i64,
    pub failed: i64,
    pub photos_left: i64,
    pub videos_left: i64,
    pub video_bytes_left: i64,
    pub faces: i64,
    pub named: i64,
    pub teachers: i64,
    pub bytes: i64,
}

#[derive(Debug, Default, PartialEq)]
pub struct Synced {
    pub added: usize,
    pub changed: usize,
    pub moved: usize,
    pub gone: usize,
}

/// A question for the owner: "Is this <name>?", about one face or a whole group.
#[derive(Serialize, Clone, Debug)]
pub struct Question {
    pub person: i64,
    pub name: String,
    /// The faces the answer settles, closest first (all of a group's).
    pub faces: Vec<i64>,
    pub group: Option<i64>,
    pub sim: f64,
}

type Sql<T> = rusqlite::Result<T>;

/// What a question counts at least when they are sorted.
const ASK_FLOOR: f64 = 0.3;

fn spans_text(s: &[(f64, f64)]) -> Option<String> {
    (!s.is_empty()).then(|| serde_json::to_string(s).unwrap_or_default())
}
fn read_spans(s: Option<String>) -> Vec<(f64, f64)> {
    s.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

const RAWS: &[&str] = &["nef", "dng", "cr2", "cr3", "arw", "raf", "rw2", "orf", "srw", "pef"];

/// `rel` starts with the folder `prefix` (either case, as on Windows).
const UNDER: &str = "(?1 = '' OR substr(f.rel, 1, length(?1) + 1) COLLATE NOCASE = ?1 || '/')";

impl Store {
    pub fn open(path: &Path) -> Sql<Store> {
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        Self::with(Connection::open(path)?)
    }

    fn with(conn: Connection) -> Sql<Store> {
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS files (
                id INTEGER PRIMARY KEY, rel TEXT NOT NULL UNIQUE, size INTEGER NOT NULL, mtime INTEGER NOT NULL,
                video INTEGER NOT NULL, model TEXT, err TEXT, tries INTEGER NOT NULL DEFAULT 0, done_at INTEGER, gone_at INTEGER,
                twin INTEGER REFERENCES files(id) ON DELETE SET NULL);
             CREATE INDEX IF NOT EXISTS files_todo ON files(video, mtime) WHERE model IS NULL AND gone_at IS NULL;
             CREATE INDEX IF NOT EXISTS files_same ON files(size, mtime);
             CREATE TABLE IF NOT EXISTS people (
                id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT COLLATE NOCASE, kind INTEGER NOT NULL DEFAULT 0,
                cover INTEGER, made_at INTEGER NOT NULL);
             CREATE UNIQUE INDEX IF NOT EXISTS people_name ON people(name) WHERE name IS NOT NULL;
             CREATE TABLE IF NOT EXISTS faces (
                id INTEGER PRIMARY KEY AUTOINCREMENT, file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
                x REAL NOT NULL, y REAL NOT NULL, w REAL NOT NULL, h REAL NOT NULL, t REAL, keyed INTEGER NOT NULL DEFAULT 0, spans TEXT,
                score REAL NOT NULL, quality REAL NOT NULL, vector BLOB NOT NULL,
                person INTEGER REFERENCES people(id) ON DELETE SET NULL, how INTEGER NOT NULL DEFAULT 0, sim REAL,
                ask INTEGER, ask_sim REAL);
             -- With what the lists ask for in them: half a kilobyte of numbers a
             -- face would be read for nothing otherwise.
             DROP INDEX IF EXISTS faces_file;
             DROP INDEX IF EXISTS faces_person;
             CREATE INDEX IF NOT EXISTS faces_in ON faces(file, person, quality);
             CREATE INDEX IF NOT EXISTS faces_who ON faces(person, file, quality, how, sim);
             CREATE TABLE IF NOT EXISTS not_this (
                face INTEGER NOT NULL REFERENCES faces(id) ON DELETE CASCADE,
                person INTEGER NOT NULL REFERENCES people(id) ON DELETE CASCADE, PRIMARY KEY (face, person));
             CREATE TABLE IF NOT EXISTS teachers (
                id INTEGER PRIMARY KEY, person INTEGER NOT NULL REFERENCES people(id) ON DELETE CASCADE,
                src TEXT NOT NULL, quality REAL NOT NULL, vector BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS teacher_src (src TEXT PRIMARY KEY, model TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS teachers_src ON teachers(src);
             CREATE TABLE IF NOT EXISTS listed (
                name TEXT NOT NULL COLLATE NOCASE, size INTEGER NOT NULL, people TEXT NOT NULL, PRIMARY KEY (name, size));
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        Ok(Store { conn: Mutex::new(conn) })
    }

    pub fn checkpoint(&self) {
        let _ = self.conn.lock().execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }

    pub fn meta(&self, key: &str) -> Option<String> {
        self.conn.lock().query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Sql<()> {
        self.conn.lock().execute("INSERT OR REPLACE INTO meta VALUES (?1, ?2)", [key, value]).map(|_| ())
    }

    // ── files ───────────────────────────────────────────────────────────────

    /// Take in what a scan of `under` (a folder from the root, "" for all of the
    /// drive) found. New files wait to be looked at. A file that is gone while
    /// one of the same size and date has turned up elsewhere was moved: its faces
    /// go along. `complete` = the scan saw everything, so what it did not see is
    /// gone (marked, never erased: the file may be in the Trash). An unpacked
    /// Google Takeout is a second copy of everything: it is only taken in when it
    /// is what was scanned.
    pub fn sync(&self, under: &str, seen: &[Seen], complete: bool, model: &str) -> Sql<Synced> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let mut out = Synced::default();
        // Rows by lower-case path: Windows doesn't tell IMG_1.JPG from img_1.jpg.
        type Row = (i64, i64, i64, Option<String>, bool, String);
        let mut rows: HashMap<String, Row> = HashMap::new();
        {
            let mut st = tx.prepare(&format!(
                "SELECT id, size, mtime, model, gone_at IS NOT NULL, rel FROM files f WHERE {UNDER}"
            ))?;
            let it = st.query_map([under], |r| {
                Ok((r.get::<_, String>(5)?.to_lowercase(), (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
            })?;
            for r in it {
                let (k, v) = r?;
                rows.insert(k, v);
            }
        }
        let copies = |rel: &str| super::takeout::inside(rel) && !super::takeout::inside(&format!("{under}/"));
        let mut new: Vec<&Seen> = Vec::new();
        let mut here: HashSet<i64> = HashSet::new();
        {
            let mut again = tx.prepare(
                "UPDATE files SET size = ?2, mtime = ?3, video = ?4, model = NULL, err = NULL, tries = 0, gone_at = NULL WHERE id = ?1",
            )?;
            let mut back = tx.prepare("UPDATE files SET gone_at = NULL WHERE id = ?1")?;
            let mut clear = tx.prepare("DELETE FROM faces WHERE file = ?1")?;
            for s in seen {
                match rows.get(&s.rel.to_lowercase()) {
                    None if copies(&s.rel) => {}
                    None => new.push(s),
                    Some((id, size, mtime, with, gone, _)) => {
                        here.insert(*id);
                        if *size != s.size || *mtime != s.mtime || with.as_deref().is_some_and(|m| m != model) {
                            clear.execute([id])?;
                            again.execute(params![id, s.size, s.mtime, s.video])?;
                            out.changed += 1;
                        } else if *gone {
                            back.execute([id])?;
                        }
                    }
                }
            }
        }
        if complete {
            let mut gone = tx.prepare("UPDATE files SET gone_at = ?2 WHERE id = ?1")?;
            for (id, _, _, _, already, _) in rows.values() {
                if !here.contains(id) && !*already {
                    gone.execute(params![id, now()])?;
                    out.gone += 1;
                }
            }
        }
        {
            let mut lost = tx.prepare(
                "SELECT id, rel FROM files WHERE size = ?1 AND mtime = ?2 AND gone_at IS NOT NULL AND model IS NOT NULL",
            )?;
            let mut take = tx.prepare("UPDATE files SET rel = ?2, gone_at = NULL WHERE id = ?1")?;
            let mut add = tx.prepare("INSERT INTO files(rel, size, mtime, video) VALUES (?1, ?2, ?3, ?4)")?;
            let mut taken: HashSet<i64> = HashSet::new();
            for s in new {
                let same: Vec<(i64, String)> = lost
                    .query_map([s.size, s.mtime], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .filter_map(|r| r.ok())
                    .filter(|(id, _)| !taken.contains(id))
                    .collect();
                let named = same.iter().find(|(_, rel)| file_name(rel).eq_ignore_ascii_case(file_name(&s.rel)));
                match named.or(if same.len() == 1 { same.first() } else { None }) {
                    Some((id, _)) => {
                        take.execute(params![id, s.rel])?;
                        taken.insert(*id);
                        out.moved += 1;
                    }
                    None => {
                        add.execute(params![s.rel, s.size, s.mtime, s.video])?;
                        out.added += 1;
                    }
                }
            }
        }
        // A RAW beside the camera's own JPEG of the same moment: the faces are the
        // JPEG's, looked at once.
        {
            let stem = |rel: &str| rel.rsplit_once('.').map_or(rel, |r| r.0).to_lowercase();
            let is = |rel: &str, exts: &[&str]| {
                rel.rsplit_once('.').is_some_and(|r| exts.iter().any(|e| r.1.eq_ignore_ascii_case(e)))
            };
            let jpegs: HashMap<String, &Seen> =
                seen.iter().filter(|s| is(&s.rel, &["jpg", "jpeg"])).map(|s| (stem(&s.rel), s)).collect();
            let mut set = tx.prepare(
                "UPDATE files SET twin = (SELECT id FROM files WHERE rel = ?2) WHERE rel = ?1 AND model IS NULL",
            )?;
            for s in seen.iter().filter(|s| is(&s.rel, RAWS)) {
                if let Some(j) = jpegs.get(&stem(&s.rel)).filter(|j| (j.mtime - s.mtime).abs() <= 2) {
                    set.execute([&s.rel, &j.rel])?;
                }
            }
        }
        tx.commit()?;
        Ok(out)
    }

    /// The next files to look at: under `first` before anything else, photos
    /// before videos, newest first. Three failures and a file is left alone.
    pub fn pending(&self, first: &str, limit: usize) -> Sql<Vec<Pending>> {
        let conn = self.conn.lock();
        let mut st = conn.prepare_cached(&format!(
            "SELECT id, rel, size, video FROM files f
              WHERE model IS NULL AND gone_at IS NULL AND tries < 3 AND twin IS NULL
              ORDER BY tries, (?1 <> '' AND {UNDER}) DESC, video, mtime DESC, id LIMIT ?2"
        ))?;
        let rows = st.query_map(params![first, limit as i64], |r| {
            Ok(Pending { id: r.get(0)?, rel: r.get(1)?, size: r.get(2)?, video: r.get(3)? })
        })?;
        rows.collect()
    }

    /// Finished: these are the faces in it (perhaps none). Returns their ids.
    pub fn save(&self, file: i64, model: &str, faces: &[NewFace]) -> Sql<Vec<i64>> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let mut ids = Vec::with_capacity(faces.len());
        // Deleted or changed while it was being looked at: nothing to add to.
        let n = tx.execute(
            "UPDATE files SET model = ?2, err = NULL, done_at = ?3 WHERE id = ?1",
            params![file, model, now()],
        )?;
        if n == 1 {
            tx.execute("DELETE FROM faces WHERE file = ?1", [file])?;
            let mut st = tx.prepare_cached(
                "INSERT INTO faces(file, x, y, w, h, t, spans, score, quality, vector, keyed) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            )?;
            for f in faces {
                st.execute(params![
                    file, f.at[0], f.at[1], f.at[2], f.at[3], f.t, spans_text(&f.spans), f.score, f.quality, f.vector.bytes(), f.keyed
                ])?;
                ids.push(tx.last_insert_rowid());
            }
        }
        tx.commit()?;
        Ok(ids)
    }

    pub fn failed(&self, file: i64, why: &str) -> Sql<()> {
        self.conn
            .lock()
            .execute("UPDATE files SET err = ?2, tries = tries + 1 WHERE id = ?1", params![file, why])
            .map(|_| ())
    }

    /// Files moved or renamed by FoxCull.
    pub fn moved(&self, pairs: &[(String, String)]) -> Sql<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for (from, to) in pairs {
            if from != to {
                tx.execute("DELETE FROM files WHERE rel = ?1 AND rel <> ?2", params![to, from])?;
                tx.execute("UPDATE files SET rel = ?2, gone_at = NULL WHERE rel = ?1", params![from, to])?;
            }
        }
        tx.commit()
    }

    /// Files deleted through FoxCull: hidden, and back if they come back.
    pub fn forgotten(&self, rels: &[String]) -> Sql<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for r in rels {
            tx.execute("UPDATE files SET gone_at = ?2 WHERE rel = ?1", params![r, now()])?;
            // A RAW whose JPEG is gone stands for itself again.
            tx.execute("UPDATE files SET twin = NULL WHERE twin = (SELECT id FROM files WHERE rel = ?1)", [r])?;
        }
        tx.commit()
    }

    pub fn counts(&self) -> Sql<Counts> {
        let conn = self.conn.lock();
        let mut c = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(model IS NOT NULL), 0), COALESCE(SUM(model IS NULL AND tries >= 3), 0),
                    COALESCE(SUM(model IS NULL AND tries < 3 AND NOT video), 0), COALESCE(SUM(model IS NULL AND tries < 3 AND video), 0),
                    COALESCE(SUM(size * (model IS NULL AND tries < 3 AND video)), 0)
               FROM files WHERE gone_at IS NULL AND twin IS NULL",
            [],
            |r| {
                Ok(Counts {
                    files: r.get(0)?,
                    done: r.get(1)?,
                    failed: r.get(2)?,
                    photos_left: r.get(3)?,
                    videos_left: r.get(4)?,
                    video_bytes_left: r.get(5)?,
                    ..Default::default()
                })
            },
        )?;
        (c.faces, c.named) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(p.name IS NOT NULL), 0) FROM faces a JOIN files f ON f.id = a.file AND f.gone_at IS NULL
               LEFT JOIN people p ON p.id = a.person",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        c.teachers = conn.query_row("SELECT COUNT(*) FROM teachers", [], |r| r.get(0))?;
        c.bytes = conn.query_row("SELECT page_count * page_size FROM pragma_page_count, pragma_page_size", [], |r| r.get(0))?;
        Ok(c)
    }

    /// Why files could not be read: (reason, how many, one of them).
    pub fn failures(&self) -> Sql<Vec<(String, i64, String)>> {
        let conn = self.conn.lock();
        let mut st = conn.prepare(
            "SELECT err, COUNT(*), MIN(rel) FROM files WHERE err IS NOT NULL AND model IS NULL AND gone_at IS NULL GROUP BY err ORDER BY 2 DESC LIMIT 40",
        )?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect();
        v
    }

    // ── who is who ──────────────────────────────────────────────────────────

    pub fn faces(&self, only: Option<&[i64]>) -> Sql<Vec<Known>> {
        let conn = self.conn.lock();
        let read = |r: &rusqlite::Row| {
            Ok(Known {
                id: r.get(0)?,
                file: r.get(1)?,
                vector: Vector::read(r.get_ref(2)?.as_blob()?),
                quality: r.get(3)?,
                spans: read_spans(r.get(4)?),
                person: r.get(5)?,
                how: r.get(6)?,
            })
        };
        const COLS: &str = "SELECT a.id, a.file, a.vector, a.quality, a.spans, a.person, a.how FROM faces a";
        match only {
            None => {
                let mut st = conn.prepare(&format!("{COLS} JOIN files f ON f.id = a.file WHERE f.gone_at IS NULL ORDER BY a.file, a.id"))?;
                let v = st.query_map([], read)?.collect();
                v
            }
            Some(files) => {
                let mut st = conn.prepare_cached(&format!("{COLS} WHERE a.file = ?1 ORDER BY a.id"))?;
                let mut out = Vec::new();
                for f in files {
                    for k in st.query_map([f], read)? {
                        out.push(k?);
                    }
                }
                Ok(out)
            }
        }
    }

    /// (person, vector, quality, the owner said so) for everyone with a name,
    /// and the faces marked "not a person".
    pub fn teachers(&self) -> Sql<(Vec<(i64, Vector, f32, bool)>, Vec<Vector>)> {
        let conn = self.conn.lock();
        let mut all: Vec<(i64, Vector, f32, bool)> = Vec::new();
        let mut st = conn.prepare(
            "SELECT person, vector, quality, 0 FROM teachers
             UNION ALL
             SELECT a.person, a.vector, a.quality, 1 FROM faces a JOIN people p ON p.id = a.person
              WHERE a.how = 3 AND p.name IS NOT NULL AND p.kind = 0",
        )?;
        for r in st.query_map([], |r| Ok((r.get(0)?, Vector::read(r.get_ref(1)?.as_blob()?), r.get(2)?, r.get(3)?)))? {
            all.push(r?);
        }
        let mut st = conn.prepare("SELECT a.vector FROM faces a JOIN people p ON p.id = a.person WHERE a.how = 3 AND p.kind = 1")?;
        let things = st.query_map([], |r| Ok(Vector::read(r.get_ref(0)?.as_blob()?)))?.collect::<Sql<_>>()?;
        Ok((all, things))
    }

    pub fn not_this(&self) -> Sql<HashMap<i64, Vec<i64>>> {
        let conn = self.conn.lock();
        let mut st = conn.prepare("SELECT face, person FROM not_this")?;
        let mut out: HashMap<i64, Vec<i64>> = HashMap::new();
        for r in st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
            let (f, p) = r?;
            out.entry(f).or_default().push(p);
        }
        Ok(out)
    }

    /// Names Google Photos gave to files, by file id: matched by file name and
    /// size, which a copy keeps wherever it lies.
    pub fn listed(&self, only: Option<&[i64]>) -> Sql<HashMap<i64, Vec<i64>>> {
        let conn = self.conn.lock();
        let people: HashMap<String, i64> = {
            let mut st = conn.prepare("SELECT name, id FROM people WHERE name IS NOT NULL")?;
            let v = st.query_map([], |r| Ok((r.get::<_, String>(0)?.to_lowercase(), r.get(1)?)))?.collect::<Sql<_>>()?;
            v
        };
        let mut by: HashMap<(String, i64), Vec<i64>> = HashMap::new();
        let mut st = conn.prepare_cached("SELECT name, size, people FROM listed")?;
        for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)))? {
            let (name, size, who) = r?;
            let who: Vec<String> = serde_json::from_str(&who).unwrap_or_default();
            by.insert((name.to_lowercase(), size), who.iter().filter_map(|n| people.get(&n.to_lowercase()).copied()).collect());
        }
        let mut out = HashMap::new();
        if by.is_empty() {
            return Ok(out);
        }
        let mut put = |id: i64, rel: String, size: i64| {
            if let Some(v) = by.get(&(file_name(&rel).to_lowercase(), size)) {
                out.insert(id, v.clone());
            }
        };
        match only {
            None => {
                let mut st = conn.prepare("SELECT id, rel, size FROM files WHERE gone_at IS NULL AND model IS NOT NULL")?;
                for r in st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
                    let (a, b, c) = r?;
                    put(a, b, c);
                }
            }
            Some(ids) => {
                for id in ids {
                    let r = conn.query_row("SELECT rel, size FROM files WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)));
                    if let Some((rel, size)) = r.optional()? {
                        put(*id, rel, size);
                    }
                }
            }
        }
        Ok(out)
    }

    /// Write down what was worked out: (face, person, how, closeness, might be,
    /// closeness of that). Never touches what the owner said.
    #[allow(clippy::type_complexity)]
    pub fn decide(&self, rows: &[(i64, Option<i64>, i64, f32, Option<(i64, f32)>)]) -> Sql<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut st = tx.prepare_cached(
                "UPDATE faces SET person = ?2, how = ?3, sim = ?4, ask = ?5, ask_sim = ?6 WHERE id = ?1 AND how <> 3
                    AND NOT EXISTS (SELECT 1 FROM not_this n WHERE n.face = ?1 AND n.person = ?2)",
            )?;
            for (id, person, how, sim, ask) in rows {
                st.execute(params![id, person, how, sim, ask.map(|a| a.0), ask.map(|a| a.1)])?;
            }
        }
        tx.commit()
    }

    /// A new group of strangers.
    pub fn new_group(&self) -> Sql<i64> {
        let conn = self.conn.lock();
        conn.execute("INSERT INTO people(name, kind, made_at) VALUES (NULL, 0, ?1)", [now()])?;
        Ok(conn.last_insert_rowid())
    }

    /// Groups nobody is in any more.
    pub fn sweep_groups(&self) -> Sql<usize> {
        self.conn.lock().execute(
            "DELETE FROM people WHERE name IS NULL AND kind = 0 AND id NOT IN (SELECT person FROM faces WHERE person IS NOT NULL)",
            [],
        )
    }

    /// The person of that name, made if there is none.
    pub fn person_named(&self, name: &str) -> Sql<i64> {
        let conn = self.conn.lock();
        let have = conn.query_row("SELECT id FROM people WHERE name = ?1", [name], |r| r.get(0)).optional()?;
        if let Some(id) = have {
            return Ok(id);
        }
        conn.execute("INSERT INTO people(name, kind, made_at) VALUES (?1, 0, ?2)", params![name, now()])?;
        Ok(conn.last_insert_rowid())
    }

    fn thing(conn: &Connection) -> Sql<i64> {
        if let Some(id) = conn.query_row("SELECT id FROM people WHERE kind = 1", [], |r| r.get(0)).optional()? {
            return Ok(id);
        }
        conn.execute("INSERT INTO people(name, kind, made_at) VALUES (NULL, 1, ?1)", [now()])?;
        Ok(conn.last_insert_rowid())
    }

    // ── what Google Photos knew ─────────────────────────────────────────────

    pub fn set_listed(&self, rows: &[(String, i64, Vec<String>)]) -> Sql<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut st = tx.prepare("INSERT OR REPLACE INTO listed VALUES (?1, ?2, ?3)")?;
            for (name, size, who) in rows {
                st.execute(params![name, size, serde_json::to_string(who).unwrap_or_default()])?;
            }
        }
        tx.commit()
    }

    /// Whether this Takeout photo was looked at before, whatever came of it.
    pub fn looked_for_teacher(&self, src: &str, model: &str) -> Sql<bool> {
        let conn = self.conn.lock();
        let mut st = conn.prepare_cached("SELECT 1 FROM teacher_src WHERE src = ?1 AND model = ?2")?;
        st.exists([src, model])
    }

    /// The faces learned from one Takeout photo (perhaps none).
    pub fn add_teachers(&self, src: &str, model: &str, found: &[(i64, &NewFace)]) -> Sql<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM teachers WHERE src = ?1", [src])?;
        tx.execute("INSERT OR REPLACE INTO teacher_src VALUES (?1, ?2)", [src, model])?;
        for (person, f) in found {
            tx.execute(
                "INSERT INTO teachers(person, src, quality, vector) VALUES (?1, ?2, ?3, ?4)",
                params![person, src, f.quality, f.vector.bytes()],
            )?;
        }
        tx.commit()
    }

    /// There is more to go on than before: a run in progress picks it up.
    pub fn taught_something(&self) -> Sql<()> {
        let n: i64 = self.meta("taught").and_then(|v| v.parse().ok()).unwrap_or(0);
        self.set_meta("taught", &(n + 1).to_string())
    }

    // ── what the owner says ─────────────────────────────────────────────────

    /// These faces are this person.
    pub fn say(&self, faces: &[i64], person: i64) -> Sql<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for f in faces {
            tx.execute("UPDATE faces SET person = ?2, how = 3, sim = 1, ask = NULL, ask_sim = NULL WHERE id = ?1", [f, &person])?;
            tx.execute("DELETE FROM not_this WHERE face = ?1 AND person = ?2", [f, &person])?;
        }
        tx.commit()
    }

    /// These faces are not this person. Whoever they are is open again.
    pub fn deny(&self, faces: &[i64], person: i64) -> Sql<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for f in faces {
            tx.execute("INSERT OR IGNORE INTO not_this(face, person) SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM faces WHERE id = ?1)", [f, &person])?;
            tx.execute("UPDATE faces SET person = NULL, how = 0, sim = NULL WHERE id = ?1 AND person = ?2", [f, &person])?;
            tx.execute("UPDATE faces SET ask = NULL, ask_sim = NULL WHERE id = ?1 AND ask = ?2", [f, &person])?;
        }
        tx.execute("UPDATE people SET cover = NULL WHERE id = ?1 AND cover IN (SELECT face FROM not_this WHERE person = ?1)", [person])?;
        tx.commit()
    }

    /// Take back what was said about these faces: they are open again, and asked
    /// about `person` as before.
    pub fn unsay(&self, faces: &[i64], person: i64) -> Sql<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for f in faces {
            tx.execute("UPDATE faces SET person = NULL, how = 0, sim = NULL, ask = ?2, ask_sim = 0.4 WHERE id = ?1", [f, &person])?;
            tx.execute("DELETE FROM not_this WHERE face = ?1 AND person = ?2", [f, &person])?;
        }
        tx.commit()
    }

    pub fn not_a_person(&self, faces: &[i64]) -> Sql<()> {
        let id = Self::thing(&self.conn.lock())?;
        self.say(faces, id)
    }

    /// Name a group, or rename a person. A name somebody already has joins the
    /// two. Returns the person it is now.
    pub fn name(&self, person: i64, name: &str) -> Sql<i64> {
        let taken: Option<i64> = self
            .conn
            .lock()
            .query_row("SELECT id FROM people WHERE name = ?1 AND id <> ?2", params![name, person], |r| r.get(0))
            .optional()?;
        if let Some(other) = taken {
            self.join(person, other)?;
            return Ok(other);
        }
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        // Naming a group answers for every face in it.
        tx.execute(
            "UPDATE faces SET how = 3 WHERE person = ?1 AND (SELECT name IS NULL FROM people WHERE id = ?1)",
            [person],
        )?;
        tx.execute("UPDATE people SET name = ?2, kind = 0 WHERE id = ?1", params![person, name])?;
        tx.commit()?;
        Ok(person)
    }

    /// `from` and `into` are one person: everything goes to `into`.
    pub fn join(&self, from: i64, into: i64) -> Sql<()> {
        if from == into {
            return Ok(());
        }
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE faces SET person = ?2, how = CASE WHEN (SELECT name IS NULL FROM people WHERE id = ?1) THEN 3 ELSE how END
              WHERE person = ?1",
            [from, into],
        )?;
        tx.execute("UPDATE teachers SET person = ?2 WHERE person = ?1", [from, into])?;
        tx.execute("UPDATE OR IGNORE not_this SET person = ?2 WHERE person = ?1", [from, into])?;
        tx.execute("UPDATE faces SET ask = ?2 WHERE ask = ?1", [from, into])?;
        // Said to be one of them and denied as the other: what was said counts.
        tx.execute("DELETE FROM not_this WHERE person = ?1 AND face IN (SELECT id FROM faces WHERE person = ?1 AND how = 3)", [into])?;
        // Google's lists still use the old name.
        let names: Vec<Option<String>> = [from, into]
            .iter()
            .map(|p| tx.query_row("SELECT name FROM people WHERE id = ?1", [p], |r| r.get(0)).optional().map(Option::flatten))
            .collect::<Sql<_>>()?;
        if let [Some(a), Some(b)] = &names[..] {
            let (a, b) = (serde_json::to_string(a).unwrap_or_default(), serde_json::to_string(b).unwrap_or_default());
            tx.execute("UPDATE listed SET people = replace(people, ?1, ?2)", [a, b])?;
        }
        tx.execute("DELETE FROM people WHERE id = ?1", [from])?;
        tx.commit()
    }

    pub fn set_cover(&self, person: i64, face: i64) -> Sql<()> {
        self.conn.lock().execute("UPDATE people SET cover = ?2 WHERE id = ?1", [person, face]).map(|_| ())
    }

    // ── for the screen ──────────────────────────────────────────────────────

    /// Everyone under `prefix`: named people first, most photos first, then the
    /// groups of strangers seen in at least `min_group` files.
    pub fn people(&self, prefix: &str, min_group: i64) -> Sql<Vec<PersonRow>> {
        let conn = self.conn.lock();
        let mut st = conn.prepare_cached(&format!(
            "SELECT p.id, p.name, COUNT(DISTINCT a.file) n,
                    COALESCE(p.cover, (SELECT b.id FROM faces b JOIN files g ON g.id = b.file AND g.gone_at IS NULL
                                        WHERE b.person = p.id ORDER BY b.quality * (b.how = 3 OR b.sim > 0.55) DESC, b.quality DESC, b.id LIMIT 1))
               FROM people p JOIN faces a ON a.person = p.id JOIN files f ON f.id = a.file AND f.gone_at IS NULL
              WHERE p.kind = 0 AND {UNDER}
              GROUP BY p.id HAVING p.name IS NOT NULL OR n >= ?2
              ORDER BY p.name IS NULL, n DESC, p.id"
        ))?;
        let v = st
            .query_map(params![prefix, min_group], |r| Ok(PersonRow { id: r.get(0)?, name: r.get(1)?, count: r.get(2)?, cover: r.get(3)? }))?
            .collect();
        v
    }

    /// Who is in each file under `prefix`: rel -> (people, how many others).
    /// Files not looked at yet are left out.
    pub fn view(&self, prefix: &str) -> Sql<HashMap<String, (Vec<i64>, i64)>> {
        let conn = self.conn.lock();
        let mut st = conn.prepare_cached(&format!(
            "SELECT f.rel, a.person, p.name IS NOT NULL, a.quality FROM files f JOIN files d ON d.id = COALESCE(f.twin, f.id)
               LEFT JOIN faces a ON a.file = d.id LEFT JOIN people p ON p.id = a.person
              WHERE f.gone_at IS NULL AND d.model IS NOT NULL AND (p.kind IS NULL OR p.kind = 0) AND {UNDER}"
        ))?;
        let mut out: HashMap<String, (Vec<i64>, i64)> = HashMap::new();
        let mut rows = st.query([prefix])?;
        while let Some(r) = rows.next()? {
            let e = out.entry(r.get(0)?).or_default();
            let person: Option<i64> = r.get(1)?;
            let named: bool = r.get::<_, Option<bool>>(2)?.unwrap_or(false);
            if let Some(p) = person {
                if !e.0.contains(&p) {
                    e.0.push(p);
                }
            }
            // A blurred face in the background doesn't make it "not only them".
            if !named && r.get::<_, Option<f64>>(3)?.is_some_and(|q| q >= 0.25) {
                e.1 += 1;
            }
        }
        Ok(out)
    }

    pub fn in_file(&self, rel: &str) -> Sql<Vec<Face>> {
        let conn = self.conn.lock();
        let mut st = conn.prepare_cached(
            "SELECT a.id, a.x, a.y, a.w, a.h, a.t, a.spans, a.person, p.name, COALESCE(p.kind, 0), a.how,
                    (SELECT name FROM people WHERE id = a.ask)
               FROM faces a JOIN files f ON a.file = COALESCE(f.twin, f.id) LEFT JOIN people p ON p.id = a.person WHERE f.rel = ?1 ORDER BY a.x",
        )?;
        let v = st
            .query_map([rel], |r| {
                Ok(Face {
                    id: r.get(0)?,
                    x: r.get(1)?,
                    y: r.get(2)?,
                    w: r.get(3)?,
                    h: r.get(4)?,
                    t: r.get(5)?,
                    spans: read_spans(r.get(6)?),
                    person: r.get(7)?,
                    name: r.get(8)?,
                    thing: r.get::<_, i64>(9)? == THING,
                    said: r.get::<_, i64>(10)? == SAID,
                    maybe: r.get(11)?,
                })
            })?
            .collect();
        v
    }

    /// The faces of a person, best first: (face, rel).
    pub fn faces_of(&self, person: i64, limit: i64) -> Sql<Vec<(i64, String)>> {
        let conn = self.conn.lock();
        let mut st = conn.prepare_cached(
            "SELECT a.id, f.rel FROM faces a JOIN files f ON f.id = a.file AND f.gone_at IS NULL WHERE a.person = ?1
              ORDER BY a.quality DESC LIMIT ?2",
        )?;
        let v = st.query_map([person, limit], |r| Ok((r.get(0)?, r.get(1)?)))?.collect();
        v
    }

    /// (rel, box, seconds and whether `keyed`) to cut a face's picture out of its
    /// file.
    pub fn place(&self, face: i64) -> Sql<Option<(String, [f64; 4], Option<(f64, bool)>)>> {
        self.conn
            .lock()
            .query_row(
                "SELECT f.rel, a.x, a.y, a.w, a.h, a.t, a.keyed FROM faces a JOIN files f ON f.id = a.file WHERE a.id = ?1",
                [face],
                |r| Ok((r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?], r.get::<_, Option<f64>>(5)?.map(|t| (t, r.get(6).unwrap_or(false))))),
            )
            .optional()
    }

    /// The questions worth asking, the ones that settle most first: whole groups
    /// that look like somebody, then single faces.
    pub fn questions(&self, limit: usize) -> Sql<Vec<Question>> {
        let conn = self.conn.lock();
        let mut st = conn.prepare_cached(
            "SELECT a.id, a.ask, p.name, a.ask_sim, a.person, a.quality FROM faces a JOIN files f ON f.id = a.file AND f.gone_at IS NULL
               JOIN people p ON p.id = a.ask
              WHERE a.how <> 3 AND NOT EXISTS (SELECT 1 FROM not_this n WHERE n.face = a.id AND n.person = a.ask)
              ORDER BY a.ask_sim DESC",
        )?;
        let mut groups: HashMap<(i64, i64), Question> = HashMap::new();
        let mut single: Vec<Question> = Vec::new();
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let (id, ask, name, sim): (i64, i64, String, f64) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
            let group: Option<i64> = r.get(4)?;
            match group {
                Some(g) => groups
                    .entry((g, ask))
                    .or_insert_with(|| Question { person: ask, name, faces: Vec::new(), group: Some(g), sim })
                    .faces
                    .push(id),
                None if r.get::<_, f64>(5)? >= 0.2 => {
                    single.push(Question { person: ask, name, faces: vec![id], group: None, sim })
                }
                None => {}
            }
        }
        // One question a group: about the person most of its faces point to.
        let mut best: HashMap<i64, Question> = HashMap::new();
        for ((g, _), q) in groups {
            match best.get(&g) {
                Some(b) if b.faces.len() >= q.faces.len() => {}
                _ => {
                    best.insert(g, q);
                }
            }
        }
        let mut out: Vec<Question> = best.into_values().chain(single).collect();
        // A name from Google Photos can come with next to no likeness: still worth it.
        let worth = |q: &Question| q.faces.len() as f64 * q.sim.max(ASK_FLOOR);
        out.sort_by(|a, b| worth(b).total_cmp(&worth(a)).then(a.faces[0].cmp(&b.faces[0])));
        out.truncate(limit);
        Ok(out)
    }

    /// A file with its faces, from another drive. Names the owner gave come along;
    /// the rest is worked out here again.
    pub fn take(&self, seen: &Seen, model: &str, faces: &[(NewFace, Option<String>, i64)]) -> Sql<()> {
        self.sync("", std::slice::from_ref(seen), false, model)?;
        let id: i64 =
            self.conn.lock().query_row("SELECT id FROM files WHERE rel = ?1 COLLATE NOCASE", [&seen.rel], |r| r.get(0))?;
        let new: Vec<NewFace> = faces.iter().map(|f| f.0.clone()).collect();
        let ids = self.save(id, model, &new)?;
        for (face, (_, name, how)) in ids.iter().zip(faces) {
            if let (Some(n), SAID) = (name, *how) {
                let p = self.person_named(n)?;
                self.say(&[*face], p)?;
            }
        }
        Ok(())
    }

    /// A copy of all of it at `to`, whole even while something is being written.
    pub fn copy_to(&self, to: &Path) -> Sql<()> {
        self.conn.lock().execute("VACUUM INTO ?1", [to.to_string_lossy()]).map(|_| ())
    }

    /// Whether this is a Faces database at all, and how many files it knows.
    pub fn check(path: &Path) -> Sql<i64> {
        let c = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        c.prepare("SELECT vector, keyed, ask FROM faces")?;
        c.query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
    }

    /// The pictures' own file rows, for carrying to another drive.
    pub fn file_faces(&self, rel: &str) -> Sql<Option<(Seen, String, Vec<(NewFace, Option<String>, i64)>)>> {
        let conn = self.conn.lock();
        let f = conn
            .query_row("SELECT id, size, mtime, video, model FROM files WHERE rel = ?1 AND model IS NOT NULL", [rel], |r| {
                Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, String>(4)?))
            })
            .optional()?;
        let Some((id, size, mtime, video, model)) = f else { return Ok(None) };
        let mut st = conn.prepare_cached(
            "SELECT a.x, a.y, a.w, a.h, a.t, a.spans, a.score, a.quality, a.vector, p.name, a.how, a.keyed FROM faces a
               LEFT JOIN people p ON p.id = a.person WHERE a.file = ?1",
        )?;
        let faces = st
            .query_map([id], |r| {
                Ok((
                    NewFace {
                        at: [r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?],
                        t: r.get(4)?,
                        spans: read_spans(r.get(5)?),
                        score: r.get(6)?,
                        quality: r.get(7)?,
                        vector: Vector::read(r.get_ref(8)?.as_blob()?),
                        keyed: r.get(11)?,
                    },
                    r.get(9)?,
                    r.get(10)?,
                ))
            })?
            .collect::<Sql<_>>()?;
        Ok(Some((Seen { rel: rel.into(), size, mtime, video }, model, faces)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        Store::with(Connection::open_in_memory().unwrap()).unwrap()
    }
    fn seen(rel: &str, size: i64) -> Seen {
        Seen { rel: rel.into(), size, mtime: 100, video: rel.ends_with("mp4") }
    }
    fn face(x: f32) -> NewFace {
        NewFace { at: [x, 0.1, 0.2, 0.2], score: 0.9, quality: 0.8, t: None, keyed: false, spans: vec![], vector: Vector::new(&[1.0, x]) }
    }
    /// A store with these files looked at, one face each. Returns the face ids.
    fn filled(s: &Store, rels: &[&str]) -> Vec<i64> {
        let v: Vec<Seen> = rels.iter().enumerate().map(|(i, r)| seen(r, i as i64 + 1)).collect();
        s.sync("", &v, true, "m").unwrap();
        let todo = s.pending("", 99).unwrap();
        rels.iter()
            .map(|r| {
                let p = todo.iter().find(|p| p.rel == *r).unwrap();
                s.save(p.id, "m", &[face(0.5)]).unwrap()[0]
            })
            .collect()
    }

    #[test]
    fn nothing_is_looked_at_twice_and_a_changed_file_is() {
        let s = store();
        filled(&s, &["a/1.jpg", "a/2.jpg"]);
        assert!(s.pending("", 9).unwrap().is_empty());
        let r = s.sync("", &[seen("a/1.jpg", 1), seen("a/2.jpg", 77)], true, "m").unwrap();
        assert_eq!((r.added, r.changed, r.gone), (0, 1, 0));
        assert_eq!(s.pending("", 9).unwrap()[0].rel, "a/2.jpg");
        assert!(s.in_file("a/2.jpg").unwrap().is_empty(), "its old faces are gone");
        // Another recogniser: everything again.
        s.sync("", &[seen("a/1.jpg", 1)], false, "m2").unwrap();
        assert_eq!(s.pending("", 9).unwrap().len(), 2);
    }

    #[test]
    fn a_raw_shares_the_faces_of_its_jpeg() {
        let s = store();
        let all = [seen("a/1.JPG", 1), seen("a/1.nef", 2), seen("a/2.nef", 3), seen("a/3.jpg", 4), Seen { mtime: 900, ..seen("a/3.nef", 5) }];
        s.sync("", &all, true, "m").unwrap();
        let todo: Vec<String> = s.pending("", 9).unwrap().into_iter().map(|p| p.rel).collect();
        assert_eq!(todo, ["a/3.nef", "a/1.JPG", "a/2.nef", "a/3.jpg"], "an export made later is its own picture");
        let j = s.pending("", 9).unwrap()[1].id;
        s.save(j, "m", &[face(0.5)]).unwrap();
        assert_eq!(s.in_file("a/1.nef").unwrap().len(), 1);
        assert_eq!(s.view("a").unwrap().len(), 2);
        s.forgotten(&["a/1.JPG".into()]).unwrap();
        assert!(s.pending("", 9).unwrap().iter().any(|p| p.rel == "a/1.nef"), "without the JPEG it is looked at itself");
        assert_eq!(s.counts().unwrap().files, 4);
    }

    #[test]
    fn a_takeout_is_only_taken_in_for_itself() {
        let s = store();
        let f = |rel: &str| Seen { rel: rel.into(), size: rel.len() as i64, mtime: 5, video: false };
        let all = [f("Pics/a.jpg"), f("x/Takeout/Google Photos/2019/a.jpg"), f("Takeout/notes/b.jpg")];
        assert_eq!(s.sync("", &all, true, "m").unwrap().added, 2);
        assert_eq!(s.sync("x/Takeout/Google Photos", &all[1..2], true, "m").unwrap().added, 1);
        assert_eq!(s.sync("", &all, true, "m").unwrap(), Synced::default(), "and it stays");
    }

    #[test]
    fn a_slip_of_the_finger_can_be_taken_back() {
        let s = store();
        let f = filled(&s, &["a.jpg", "b.jpg"]);
        let p = s.person_named("P1").unwrap();
        s.say(&[f[0]], p).unwrap();
        s.deny(&[f[1]], p).unwrap();
        s.unsay(&f, p).unwrap();
        assert!(s.in_file("a.jpg").unwrap()[0].person.is_none());
        assert_eq!(s.questions(9).unwrap().iter().filter(|q| q.person == p).count(), 2, "both are asked again");
        assert!(s.not_this().unwrap().is_empty());
    }

    #[test]
    fn what_was_denied_a_moment_ago_is_not_written_down_after_all() {
        let s = store();
        let f = filled(&s, &["a.jpg"])[0];
        let p = s.person_named("P1").unwrap();
        s.deny(&[f], p).unwrap();
        s.decide(&[(f, Some(p), MATCHED, 0.9, None)]).unwrap();
        assert_eq!(s.in_file("a.jpg").unwrap()[0].person, None);
    }

    #[test]
    fn a_file_carried_to_another_drive_keeps_what_the_owner_said() {
        let (a, b) = (store(), store());
        let f = filled(&a, &["x/1.jpg", "x/2.jpg"]);
        let p = a.person_named("P1").unwrap();
        a.say(&[f[0]], p).unwrap();
        a.decide(&[(f[1], Some(p), MATCHED, 0.9, None)]).unwrap();
        for (from, to) in [("x/1.jpg", "y/1.jpg"), ("x/2.jpg", "y/2.jpg")] {
            let (_, model, faces) = a.file_faces(from).unwrap().unwrap();
            b.take(&seen(to, 5 + to.len() as i64), &model, &faces).unwrap();
        }
        assert_eq!(b.in_file("y/1.jpg").unwrap()[0].name.as_deref(), Some("P1"));
        assert_eq!(b.in_file("y/2.jpg").unwrap()[0].name, None, "worked out there, with what is known there");
        assert!(b.pending("", 9).unwrap().is_empty(), "nothing is looked at again");
    }

    #[test]
    fn faces_follow_a_moved_file_and_survive_the_trash() {
        let s = store();
        let id = filled(&s, &["a/1.jpg", "a/2.jpg"]);
        let p = s.person_named("P1").unwrap();
        s.say(&id, p).unwrap();
        // By FoxCull.
        s.moved(&[("a/1.jpg".into(), "b/1.jpg".into())]).unwrap();
        assert_eq!(s.in_file("b/1.jpg").unwrap()[0].name.as_deref(), Some("P1"));
        // In the Explorer: same size and date elsewhere, even renamed.
        let r = s.sync("", &[seen("b/1.jpg", 1), seen("c/other.jpg", 2)], true, "m").unwrap();
        assert_eq!((r.moved, r.added), (1, 0));
        assert_eq!(s.in_file("c/other.jpg").unwrap()[0].name.as_deref(), Some("P1"));
        // Deleted, then restored from the Trash.
        s.forgotten(&["b/1.jpg".into()]).unwrap();
        assert_eq!(s.people("", 1).unwrap()[0].count, 1);
        s.sync("", &[seen("b/1.jpg", 1), seen("c/other.jpg", 2)], true, "m").unwrap();
        assert_eq!(s.people("", 1).unwrap()[0].count, 2);
    }

    #[test]
    fn a_scan_of_one_folder_says_nothing_about_the_others() {
        let s = store();
        filled(&s, &["a/1.jpg", "ab/2.jpg"]);
        let r = s.sync("a", &[], true, "m").unwrap();
        assert_eq!(r.gone, 1);
        assert_eq!(s.view("").unwrap().len(), 1);
        // An unplugged drive: an incomplete scan loses nothing.
        s.sync("", &[], false, "m").unwrap();
        assert_eq!(s.view("").unwrap().len(), 1);
    }

    #[test]
    fn what_the_owner_said_stays() {
        let s = store();
        let id = filled(&s, &["1.jpg", "2.jpg", "3.jpg"]);
        let (a, b) = (s.person_named("P1").unwrap(), s.person_named("P2").unwrap());
        s.say(&id[..1], a).unwrap();
        s.decide(&[(id[0], Some(b), MATCHED, 0.9, None), (id[1], Some(b), MATCHED, 0.9, None)]).unwrap();
        assert_eq!(s.in_file("1.jpg").unwrap()[0].name.as_deref(), Some("P1"));
        assert_eq!(s.in_file("2.jpg").unwrap()[0].name.as_deref(), Some("P2"));
        s.deny(&id[1..2], b).unwrap();
        assert_eq!(s.in_file("2.jpg").unwrap()[0].name, None);
        assert_eq!(s.not_this().unwrap()[&id[1]], [b]);
        // Saying yes after all takes the no back.
        s.say(&id[1..2], b).unwrap();
        assert!(s.not_this().unwrap().is_empty());
        assert_eq!(s.person_named("p1").unwrap(), a, "names don't differ by capitals");
    }

    #[test]
    fn naming_a_group_answers_for_all_of_it_and_joins_a_known_name() {
        let s = store();
        let id = filled(&s, &["1.jpg", "2.jpg", "3.jpg"]);
        let g = s.new_group().unwrap();
        s.decide(&[(id[0], Some(g), GROUPED, 0.7, None), (id[1], Some(g), GROUPED, 0.7, None)]).unwrap();
        assert_eq!(s.name(g, "P1").unwrap(), g);
        assert!(s.in_file("1.jpg").unwrap()[0].said);
        let h = s.new_group().unwrap();
        s.decide(&[(id[2], Some(h), GROUPED, 0.7, None)]).unwrap();
        assert_eq!(s.name(h, "p1").unwrap(), g, "same name, same person");
        let people = s.people("", 1).unwrap();
        assert_eq!((people.len(), people[0].count), (1, 3));
        assert_eq!(s.teachers().unwrap().0.len(), 3, "and all three teach from now on");
    }

    #[test]
    fn things_are_nobody() {
        let s = store();
        let id = filled(&s, &["1.jpg", "2.jpg"]);
        s.not_a_person(&id[..1]).unwrap();
        assert!(s.people("", 1).unwrap().is_empty());
        assert!(s.in_file("1.jpg").unwrap()[0].thing);
        assert_eq!(s.teachers().unwrap().1.len(), 1);
        let v = s.view("").unwrap();
        assert_eq!(v.get("2.jpg").unwrap().1, 1, "an unnamed face counts as somebody else");
    }

    #[test]
    fn google_lists_match_by_name_and_size() {
        let s = store();
        filled(&s, &["x/IMG_1.jpg", "IMG_2.jpg"]);
        let p = s.person_named("P1").unwrap();
        s.set_listed(&[("img_1.JPG".into(), 1, vec!["P1".into(), "P9".into()]), ("IMG_2.jpg".into(), 5, vec!["P1".into()])]).unwrap();
        let l = s.listed(None).unwrap();
        assert_eq!(l.values().collect::<Vec<_>>(), [&vec![p]]);
        let other = s.person_named("P2").unwrap();
        s.join(p, other).unwrap();
        assert_eq!(s.listed(None).unwrap().values().next().unwrap(), &vec![other]);
    }

    #[test]
    fn a_group_is_one_question() {
        let s = store();
        let id = filled(&s, &["1.jpg", "2.jpg", "3.jpg"]);
        let p = s.person_named("P1").unwrap();
        let g = s.new_group().unwrap();
        s.decide(&[
            (id[0], Some(g), GROUPED, 0.7, Some((p, 0.3))),
            (id[1], Some(g), GROUPED, 0.7, Some((p, 0.35))),
            (id[2], None, NONE, 0.0, Some((p, 0.38))),
        ])
        .unwrap();
        let q = s.questions(9).unwrap();
        assert_eq!(q.iter().map(|q| q.faces.len()).collect::<Vec<_>>(), [2, 1]);
        s.deny(&[id[2]], p).unwrap();
        assert_eq!(s.questions(9).unwrap().len(), 1);
    }

    #[test]
    fn a_file_that_keeps_failing_is_left_alone() {
        let s = store();
        s.sync("", &[seen("bad.jpg", 1), seen("v.mp4", 2)], true, "m").unwrap();
        let bad = s.pending("", 1).unwrap()[0].clone();
        assert_eq!(bad.rel, "bad.jpg", "photos before videos");
        for _ in 0..3 {
            s.failed(bad.id, "no").unwrap();
        }
        assert_eq!(s.pending("", 9).unwrap().len(), 1);
        let c = s.counts().unwrap();
        assert_eq!((c.files, c.failed, c.videos_left), (2, 1, 1));
    }
}
