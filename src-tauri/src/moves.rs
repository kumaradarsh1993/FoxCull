//! Files and their marks change place together (`docs/design/safe-files.md`).
//!
//! Everything that moves a file which can have marks goes through a batch here:
//! moving on one drive, into the Trash and back (`rename_batch`), and to another
//! drive or as a copy (`carry_batch`). A batch writes down what it is about to do,
//! does it, and crosses it out in the same transaction that gives the marks their
//! new place. If the marks can't be written, the files go back.
//!
//! What a crash leaves half done is in the table `moving`, in the catalog of
//! every drive that takes part, and `finish` completes it when that drive is
//! opened. It goes by what is on the disk and never deletes a file.

use std::cell::RefCell;
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, MutexGuard};
use rusqlite::{params, Connection};

use crate::away::has_marks;
use crate::catalog::{Catalog, MediaMeta};
use crate::commands::{file_stamp, now};
use crate::library::Drive;
use crate::place;
use crate::relink::{same_file, Stamp};

/// How many files go together: few enough to be done in a moment, enough not to
/// wait for the disk after each.
pub(crate) const TOGETHER: usize = 25;

// ── the lock ────────────────────────────────────────────────────────────────

static FILES: Mutex<()> = Mutex::new(());

/// Held while files and their marks change place, and by whatever compares the
/// two (listing the Trash, relinking). For a batch at a time, and never while
/// bytes are copied. The functions of this file take it themselves.
pub(crate) fn files() -> MutexGuard<'static, ()> {
    FILES.lock()
}

/// FoxCull is closing: wait for the batch at hand, and let no other one begin.
/// Asked more than once on the way out.
pub(crate) fn last_one() {
    static KEPT: Mutex<bool> = Mutex::new(false);
    if !keep(&FILES, &KEPT, Duration::from_secs(20)) {
        crate::log::line("QUIT a batch of files is still under way; it is finished the next time");
    }
}

/// Take a lock for good. Whoever asks again finds that it is taken already.
fn keep(lock: &'static Mutex<()>, kept: &Mutex<bool>, wait: Duration) -> bool {
    let mut kept = kept.lock();
    if !*kept {
        if let Some(hold) = lock.try_lock_for(wait) {
            std::mem::forget(hold);
            *kept = true;
        }
    }
    *kept
}

// In tests: where the power goes out.
#[cfg(test)]
thread_local!(static CRASH: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") });

fn crash(_at: &str) -> bool {
    #[cfg(test)]
    return CRASH.with(|c| c.get() == _at);
    #[cfg(not(test))]
    false
}

// ── what is under way ───────────────────────────────────────────────────────

pub(crate) const TABLE: &str = "CREATE TABLE IF NOT EXISTS moving (
    kind   TEXT NOT NULL,
    src    TEXT NOT NULL,
    dst    TEXT NOT NULL,
    other  TEXT,
    volume TEXT,
    marks  TEXT,
    across INTEGER NOT NULL DEFAULT 0,
    size   INTEGER NOT NULL,
    mtime  INTEGER NOT NULL,
    at     INTEGER NOT NULL,
    undo   INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (kind, src)
);";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    /// To another folder of the drive.
    Move,
    /// Into the Trash; `dst` is the name there.
    Trash,
    /// Out of it; `src` is the name there.
    Back,
    /// To another drive, noted on the drive it leaves.
    Out,
    /// The same, noted on the drive it goes to; `src` and `dst` are both its key there.
    In,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Move => "move",
            Kind::Trash => "trash",
            Kind::Back => "back",
            Kind::Out => "out",
            Kind::In => "in",
        }
    }
    fn of(word: &str) -> Option<Self> {
        [Kind::Move, Kind::Trash, Kind::Back, Kind::Out, Kind::In].into_iter().find(|k| k.word() == word)
    }
}

/// One file on its way.
#[derive(Clone, Debug)]
pub(crate) struct Open {
    pub kind: Kind,
    pub src: String,
    pub dst: String,
    /// The drive it goes to (`Out`): its root, and its number if it has one.
    pub other: Option<String>,
    pub volume: Option<String>,
    /// Its marks, for a drive that is opened without the other one.
    pub marks: Option<MediaMeta>,
    /// The other drive's catalog has the marks (`Out`).
    pub across: bool,
    pub stamp: Stamp,
    pub at: i64,
    /// Out of the Trash as an undo: the reject comes back as well.
    pub undo: bool,
}

/// A file that went into the Trash: its name there, where it was, its name, when.
pub(crate) type Trashed = (String, String, String, i64);

/// Does the catalog have marks for this file?
pub(crate) fn marked_in(conn: &Connection, rel: &str) -> rusqlite::Result<bool> {
    conn.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM decisions WHERE rel = ?1 AND (rating <> 0 OR label IS NOT NULL OR flag IS NOT NULL))
             OR EXISTS(SELECT 1 FROM tags WHERE rel = ?1) OR EXISTS(SELECT 1 FROM trims WHERE rel = ?1)
             OR EXISTS(SELECT 1 FROM develops WHERE rel = ?1) OR EXISTS(SELECT 1 FROM video_segments WHERE rel = ?1)
             OR EXISTS(SELECT 1 FROM event_members WHERE rel = ?1) OR EXISTS(SELECT 1 FROM apart WHERE rel = ?1)
             OR EXISTS(SELECT 1 FROM clips WHERE rel = ?1)",
    )?
    .query_row([rel], |r| r.get(0))
}

pub(crate) fn cross_out_in(conn: &Connection, kind: Kind, src: &str) -> rusqlite::Result<()> {
    conn.prepare_cached("DELETE FROM moving WHERE kind = ?1 AND src = ?2")?.execute(params![kind.word(), src])?;
    Ok(())
}

impl Catalog {
    pub(crate) fn marked(&self, rel: &str) -> rusqlite::Result<bool> {
        marked_in(&self.conn.lock(), rel)
    }

    /// Several changes as one: all of them, or none.
    fn at_once<T>(&self, change: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let out = change(&tx)?;
        tx.commit()?;
        self.tell_developed(&conn);
        Ok(out)
    }

    fn write_down(&self, rows: &[Open]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for r in rows {
            let marks = r.marks.as_ref().and_then(|m| serde_json::to_string(m).ok());
            tx.prepare_cached(
                "INSERT OR REPLACE INTO moving(kind, src, dst, other, volume, marks, across, size, mtime, at, undo)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?
            .execute(params![r.kind.word(), r.src, r.dst, r.other, r.volume, marks, r.across, r.stamp.1, r.stamp.0, r.at, r.undo])?;
        }
        tx.commit()
    }

    fn cross_out(&self, kind: Kind, srcs: &[String]) -> rusqlite::Result<()> {
        if srcs.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for s in srcs {
            cross_out_in(&tx, kind, s)?;
        }
        tx.commit()
    }

    pub(crate) fn under_way(&self) -> rusqlite::Result<Vec<Open>> {
        let conn = self.conn.lock();
        let mut st = conn.prepare("SELECT kind, src, dst, other, volume, marks, across, size, mtime, at, undo FROM moving ORDER BY at, src")?;
        let rows = st.query_map([], |r| {
            let marks: Option<String> = r.get(5)?;
            Ok(Kind::of(&r.get::<_, String>(0)?).map(|kind| (kind, marks)).map(|(kind, marks)| -> rusqlite::Result<Open> {
                Ok(Open {
                    kind,
                    src: r.get(1)?,
                    dst: r.get(2)?,
                    other: r.get(3)?,
                    volume: r.get(4)?,
                    marks: marks.and_then(|j| serde_json::from_str(&j).ok()),
                    across: r.get(6)?,
                    stamp: (r.get(8)?, r.get(7)?),
                    at: r.get(9)?,
                    undo: r.get(10)?,
                })
            }))
        })?;
        // (A kind that a later version adds is left to that version.)
        rows.filter_map(|r| r.transpose()).map(|r| r.and_then(|r| r)).collect()
    }

    /// The other drive's catalog has these marks now.
    fn note_across(&self, srcs: &[String]) -> rusqlite::Result<()> {
        self.at_once(|tx| {
            for s in srcs {
                tx.execute("UPDATE moving SET across = 1 WHERE kind = 'out' AND src = ?1", [s])?;
            }
            Ok(())
        })
    }

    /// These files are on the other drive, marks and all: nothing of them here.
    fn left(&self, srcs: &[String]) -> rusqlite::Result<()> {
        self.at_once(|tx| {
            for s in srcs {
                Self::forget_in(tx, s)?;
                cross_out_in(tx, Kind::Out, s)?;
            }
            tx.execute("DELETE FROM dir_counts", [])?;
            Ok(())
        })
    }

    /// Files from another drive are here now, or copies are: their marks.
    fn arrived(&self, rows: &[(String, MediaMeta)]) -> rusqlite::Result<()> {
        self.at_once(|tx| {
            Self::import_in(tx, rows)?;
            for (rel, _) in rows {
                cross_out_in(tx, Kind::In, rel)?;
            }
            Ok(())
        })
    }

    /// Files went into the Trash: where they were, the marks they had, a row on
    /// the list of deleted ones, and nothing of them at their old place. All of
    /// it or nothing: what couldn't be kept isn't forgotten.
    pub(crate) fn trashed(&self, rows: &[Trashed]) -> rusqlite::Result<()> {
        self.at_once(|tx| {
            for (stored, orig, name, at) in rows {
                // The Trash can hand out a name again whose first file is long gone.
                tx.execute("UPDATE removed SET stored = NULL WHERE stored = ?1", [stored])?;
                tx.execute(
                    "INSERT INTO trash(stored, orig, name, deleted_at) VALUES(?1, ?2, ?3, ?4)
                     ON CONFLICT(stored) DO UPDATE SET orig = ?2, name = ?3, deleted_at = ?4",
                    params![stored, orig, name, at],
                )?;
                let marks = Self::export_in(tx, std::slice::from_ref(orig))?.pop().unwrap_or_default();
                let json = serde_json::to_string(&marks).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
                tx.execute("INSERT OR REPLACE INTO trash_marks(stored, marks) VALUES(?1, ?2)", params![stored, json])?;
                Self::forget_in(tx, orig)?;
                cross_out_in(tx, Kind::Trash, orig)?;
            }
            crate::library_db::add_removed_in(tx, &crate::library_db::rows_of(rows))?;
            Ok(())
        })
    }

    /// Files came out of the Trash, as (their name there, where they are). Their
    /// marks come back; the reject only with an undo.
    pub(crate) fn back(&self, rows: &[(String, String)], undo: bool) -> rusqlite::Result<()> {
        self.at_once(|tx| {
            let marks = crate::library_db::trash_marks_in(tx, rows, undo)?;
            Self::import_in(tx, &marks)?;
            for (stored, _) in rows {
                for sql in ["DELETE FROM trash WHERE stored = ?1", "DELETE FROM trash_marks WHERE stored = ?1", "DELETE FROM removed WHERE stored = ?1"] {
                    tx.execute(sql, [stored])?;
                }
                cross_out_in(tx, Kind::Back, stored)?;
            }
            tx.execute("DELETE FROM dir_counts", [])?;
            Ok(())
        })
    }

    /// Files that left the Trash for good. Their row on the list of deleted ones
    /// stays; their name is free again.
    pub(crate) fn purged(&self, stored: &[String]) -> rusqlite::Result<()> {
        self.at_once(|tx| {
            for s in stored {
                for sql in ["DELETE FROM trash WHERE stored = ?1", "DELETE FROM trash_marks WHERE stored = ?1", "UPDATE removed SET stored = NULL WHERE stored = ?1"] {
                    tx.execute(sql, [s])?;
                }
            }
            Ok(())
        })
    }
}

// ── one drive ───────────────────────────────────────────────────────────────

/// A file to be put somewhere else on its drive.
#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub src: PathBuf,
    /// Its key; in the Trash its name there.
    pub key: String,
    /// The folder it goes to, on the disk and as a key ("" = the top, and the Trash).
    pub dir: PathBuf,
    pub dir_key: String,
    pub name: String,
}

/// Where a file is now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Done {
    pub to: PathBuf,
    pub key: String,
}

/// How long a batch waits for files that are in use. Most often it is FoxCull itself
/// that is reading one, for a thumbnail or in the player, and only for a moment.
const IN_USE: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Patience(std::cell::Cell<Option<Instant>>);

impl Patience {
    /// Try, and again while the file is in use and this batch has time left.
    fn with(&self, mut what: impl FnMut() -> io::Result<()>) -> io::Result<()> {
        loop {
            match what() {
                Err(e) if place::in_use(&e) => {
                    let until = self.0.get().unwrap_or_else(|| Instant::now() + IN_USE);
                    self.0.set(Some(until));
                    if Instant::now() >= until {
                        return Err(e);
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                done => return done,
            }
        }
    }
}

/// How a file gets its new name: `place::rename_new`, or that with something
/// tried in between.
pub(crate) type Rename<'a> = &'a dyn Fn(&Path, &Path) -> io::Result<()>;

fn joined(dir_key: &str, p: &Path) -> String {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if dir_key.is_empty() { name } else { format!("{dir_key}/{name}") }
}

fn stamp_of(p: &Path) -> io::Result<Stamp> {
    std::fs::metadata(p).map(|_| file_stamp(p))
}

/// Chooses free names: not on the disk, not chosen before, and no name that the
/// catalog keeps for a file that is missing (its marks would end up on this one).
struct Names<'a> {
    db: Option<&'a Catalog>,
    chosen: RefCell<HashSet<String>>,
    trouble: RefCell<Option<rusqlite::Error>>,
}

impl<'a> Names<'a> {
    fn new(db: Option<&'a Catalog>) -> Self {
        Self { db, chosen: RefCell::default(), trouble: RefCell::default() }
    }
    fn next(&self, dir: &Path, dir_key: &str, name: &str) -> rusqlite::Result<Done> {
        let to = place::free_name(dir.join(name), &|p| {
            let key = joined(dir_key, p);
            if p.exists() || self.chosen.borrow().contains(&key.to_lowercase()) {
                return true;
            }
            self.db.is_some_and(|db| {
                db.marked(&key).unwrap_or_else(|e| {
                    self.trouble.replace(Some(e));
                    false
                })
            })
        });
        if let Some(e) = self.trouble.take() {
            return Err(e);
        }
        let key = joined(dir_key, &to);
        self.chosen.borrow_mut().insert(key.to_lowercase());
        Ok(Done { to, key })
    }
}

/// Move files on one drive, and their marks with them. The answer has one entry
/// for each of `items`. An error is about the drive: nothing was moved, and the
/// next batch wouldn't fare better.
pub(crate) fn rename_batch(d: &Drive, kind: Kind, undo: bool, items: &[Item], rename: Rename) -> Result<Vec<io::Result<Done>>, String> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let _hold = files();
    d.same_as_before()?;
    let said = |e: rusqlite::Error| crate::away::said(&d.root, &e.to_string());
    let names = Names::new((kind != Kind::Trash).then_some(&d.db));
    let at = now();
    let mut each: Vec<io::Result<(Done, Open)>> = Vec::with_capacity(items.len());
    for it in items {
        each.push(match stamp_of(&it.src) {
            Err(e) => Err(e),
            Ok(stamp) => {
                let to = names.next(&it.dir, &it.dir_key, &it.name).map_err(said)?;
                let row = Open { kind, src: it.key.clone(), dst: to.key.clone(), other: None, volume: None, marks: None, across: false, stamp, at, undo };
                Ok((to, row))
            }
        });
    }
    let rows: Vec<Open> = each.iter().flatten().map(|e| e.1.clone()).collect();
    d.db.write_down(&rows).map_err(said)?;
    if crash("written") {
        return Err("crash".into());
    }
    let patience = Patience::default();
    for (it, e) in items.iter().zip(&mut each) {
        while let Ok((to, row)) = e {
            match patience.with(|| rename(&it.src, &to.to)) {
                Ok(()) => break,
                // The name was free a moment ago. The next one. (Without a note of
                // it this file stays; the ones before it go on to their marks.)
                Err(why) if why.kind() == io::ErrorKind::AlreadyExists => {
                    let next = names.next(&it.dir, &it.dir_key, &it.name).and_then(|next| {
                        row.dst = next.key.clone();
                        d.db.write_down(std::slice::from_ref(row)).map(|_| next)
                    });
                    match next {
                        Ok(next) => *to = next,
                        Err(why) => *e = Err(io::Error::other(said(why))),
                    }
                }
                Err(why) => *e = Err(why),
            }
        }
    }
    if crash("placed") {
        return Err("crash".into());
    }
    let pairs: Vec<(String, String)> = each.iter().flatten().map(|(to, row)| (row.src.clone(), to.key.clone())).collect();
    let saved = match kind {
        Kind::Trash => {
            let gone: Vec<Trashed> = items.iter().zip(&each).filter_map(|(it, e)| e.as_ref().ok().map(|(to, _)| (to.key.clone(), it.key.clone(), it.name.clone(), at))).collect();
            d.db.trashed(&gone)
        }
        Kind::Back => d.db.back(&pairs, undo),
        _ => d.db.move_media_entries(&pairs),
    };
    if let Err(e) = saved {
        // Their marks can't follow, so they go back. One that won't is finished
        // the next time the drive is opened: it is still written down.
        let mut home = Vec::new();
        for (it, e) in items.iter().zip(&each) {
            if let Ok((to, row)) = e {
                match place::rename_new(&to.to, &it.src) {
                    Ok(()) => home.push(row.src.clone()),
                    Err(e) => crate::log::line(&format!("MOVE {:?} couldn't be put back: {e}", to.to)),
                }
            }
        }
        let _ = d.db.cross_out(kind, &home);
        return Err(said(e));
    }
    let stayed: Vec<String> = items.iter().zip(&each).filter(|(_, e)| e.is_err()).map(|(it, _)| it.key.clone()).collect();
    let _ = d.db.cross_out(kind, &stayed);
    if crate::faces::cmds::on(&d.root) {
        match kind {
            Kind::Move => crate::faces::cmds::moved(&pairs),
            Kind::Trash => crate::faces::cmds::forgotten(&pairs.iter().map(|p| p.0.clone()).collect::<Vec<_>>()),
            _ => {}
        }
    }
    Ok(each.into_iter().map(|e| e.map(|(to, _)| to)).collect())
}

// ── to another drive, and copies ────────────────────────────────────────────

/// A file whose bytes are where it goes, but for its name.
#[derive(Clone, Debug)]
pub(crate) struct Load {
    pub src: PathBuf,
    pub key: String,
    /// The finished copy under a hidden name. `src` itself when the other
    /// "drive" is on the same disk and a rename will do.
    pub ready: PathBuf,
    pub dir: PathBuf,
    pub dir_key: String,
    pub name: String,
}

/// Whose catalog takes the marks.
pub(crate) enum There<'a> {
    /// The same one.
    Same,
    Other(&'a Drive),
    /// That drive's catalog takes none, and why.
    Shut(&'a str),
}

#[derive(Debug)]
pub(crate) struct Carried {
    pub each: Vec<io::Result<Done>>,
    /// Copies that are there without their marks, and why.
    pub note: Option<String>,
}

/// The original of a file that has arrived.
fn remove_original(p: &Path) -> io::Result<()> {
    std::fs::remove_file(p).or_else(|e| {
        let ours = e.kind() == io::ErrorKind::PermissionDenied && crate::commands::clear_readonly(p);
        if ours { std::fs::remove_file(p) } else { Err(e) }
    })
}

/// Give copied files their names and their marks, then (unless `copy`) delete
/// the originals. The answer is as for `rename_batch`. `before`: videos of the same
/// job that went earlier (from, to), for the clips that were made of them.
pub(crate) fn carry_batch(d: &Drive, there: &There, copy: bool, loads: &[Load], before: &[(String, String)]) -> Result<Carried, String> {
    if loads.is_empty() {
        return Ok(Carried { each: Vec::new(), note: None });
    }
    let _hold = files();
    d.same_as_before()?;
    let to_db = match there {
        There::Same => Some(&d.db),
        There::Other(t) => {
            t.same_as_before()?;
            Some(&t.db)
        }
        There::Shut(_) => None,
    };
    let to_root = if let There::Other(t) = there { &t.root } else { &d.root };
    let said = |e: rusqlite::Error| crate::away::said(&d.root, &e.to_string());
    let said_there = |e: rusqlite::Error| crate::away::said(to_root, &e.to_string());
    let mut metas = d.db.export_entries(&loads.iter().map(|l| l.key.clone()).collect::<Vec<_>>()).map_err(said)?;
    let mut note = None;
    let names = Names::new(to_db);
    let at = now();
    let mut each: Vec<io::Result<(Done, Stamp)>> = Vec::with_capacity(loads.len());
    for (l, m) in loads.iter().zip(&metas) {
        if let (There::Shut(why), true) = (there, has_marks(m)) {
            if !copy {
                each.push(Err(io::Error::other(why.to_string())));
                continue;
            }
            note = Some(why.to_string());
        }
        each.push(match stamp_of(&l.ready) {
            Err(e) => Err(e),
            Ok(stamp) => Ok((names.next(&l.dir, &l.dir_key, &l.name).map_err(said_there)?, stamp)),
        });
    }
    let mut went = before.to_vec();
    went.extend(loads.iter().zip(&each).filter_map(|(l, e)| e.as_ref().ok().map(|(to, _)| (l.key.clone(), to.key.clone()))));
    crate::clips::along(&mut metas, &went);

    // 1. What is about to happen, on both drives, marks and all.
    let out_kind = if matches!(there, There::Other(_)) { Kind::Out } else { Kind::Move };
    let (other, volume) = match there {
        There::Other(t) => (Some(t.root.to_string_lossy().to_string()), t.number.clone()),
        _ => (None, None),
    };
    let row_in = |to: &Done, stamp: Stamp, m: &MediaMeta| Open {
        kind: Kind::In,
        src: to.key.clone(),
        dst: to.key.clone(),
        other: None,
        volume: None,
        marks: Some(m.clone()),
        across: false,
        stamp,
        at,
        undo: false,
    };
    let row_out = |l: &Load, to: &Done, stamp: Stamp, m: &MediaMeta| Open {
        kind: out_kind,
        src: l.key.clone(),
        other: other.clone(),
        volume: volume.clone(),
        ..row_in(to, stamp, m)
    };
    let write = |rows: &[(&Load, &Done, Stamp, &MediaMeta)]| -> Result<(), String> {
        if copy {
            return Ok(());
        }
        if let There::Other(t) = there {
            t.db.write_down(&rows.iter().map(|r| row_in(r.1, r.2, r.3)).collect::<Vec<_>>()).map_err(said_there)?;
        }
        d.db.write_down(&rows.iter().map(|r| row_out(r.0, r.1, r.2, r.3)).collect::<Vec<_>>()).map_err(said)
    };
    let cross_out = |loads: &[(&Load, &Done)]| {
        if copy {
            return;
        }
        if let There::Other(t) = there {
            let _ = t.db.cross_out(Kind::In, &loads.iter().map(|l| l.1.key.clone()).collect::<Vec<_>>());
        }
        let _ = d.db.cross_out(out_kind, &loads.iter().map(|l| l.0.key.clone()).collect::<Vec<_>>());
    };
    let rows: Vec<_> = loads.iter().zip(&each).zip(&metas).filter_map(|((l, e), m)| e.as_ref().ok().map(|(to, stamp)| (l, to, *stamp, m))).collect();
    if let Err(e) = write(&rows) {
        cross_out(&rows.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>());
        return Err(e);
    }
    if crash("written") {
        return Err("crash".into());
    }

    // 2. The files get their names.
    let patience = Patience::default();
    for ((l, e), m) in loads.iter().zip(&mut each).zip(&metas) {
        while let Ok((to, stamp)) = e {
            match patience.with(|| place::rename_new(&l.ready, &to.to)) {
                Ok(()) => break,
                Err(why) if why.kind() == io::ErrorKind::AlreadyExists => {
                    cross_out(&[(l, to)]);
                    let next = names.next(&l.dir, &l.dir_key, &l.name).map_err(said_there).and_then(|next| write(&[(l, &next, *stamp, m)]).map(|_| next));
                    match next {
                        Ok(next) => *to = next,
                        Err(why) => *e = Err(io::Error::other(why)),
                    }
                }
                Err(why) => {
                    cross_out(&[(l, to)]);
                    *e = Err(why);
                }
            }
        }
    }
    if crash("placed") {
        return Err("crash".into());
    }

    // 3. Their marks.
    let placed: Vec<(&Load, Done, &MediaMeta)> = loads.iter().zip(&each).zip(&metas).filter_map(|((l, e), m)| e.as_ref().ok().map(|(to, _)| (l, to.clone(), m))).collect();
    let undo = |which: &[(&Load, Done, &MediaMeta)]| {
        for (l, to, _) in which {
            // Ours: it was put there a moment ago, under a name that was free.
            let undone = if l.ready == l.src { place::rename_new(&to.to, &l.src) } else { std::fs::remove_file(&to.to) };
            match undone {
                Ok(()) => cross_out(&[(l, to)]),
                Err(e) => crate::log::line(&format!("MOVE {:?} couldn't be taken back: {e}", to.to)),
            }
        }
    };
    let keys = |which: &[(&Load, Done, &MediaMeta)]| which.iter().map(|p| p.0.key.clone()).collect::<Vec<String>>();
    let same: Vec<(String, String)> = placed.iter().map(|(l, to, _)| (l.key.clone(), to.key.clone())).collect();
    let marks: Vec<(String, MediaMeta)> = placed.iter().map(|(_, to, m)| (to.key.clone(), (*m).clone())).collect();
    let saved = match (there, copy) {
        (There::Same, false) => d.db.move_media_entries(&same).map_err(said),
        (There::Same, true) => d.db.arrived(&marks).map_err(said),
        (There::Other(t), _) => t.db.arrived(&marks).map_err(said_there),
        (There::Shut(_), _) => Ok(()),
    };
    match saved {
        Err(e) if copy => note = Some(e),
        Err(e) => {
            undo(&placed);
            return Err(e);
        }
        Ok(()) => {}
    }
    if crash("marks") {
        return Err("crash".into());
    }
    if let (There::Other(t), false) = (there, copy) {
        if let Err(e) = d.db.note_across(&keys(&placed)) {
            undo(&placed);
            let _ = t.db.forget(&marks.iter().map(|m| m.0.clone()).collect::<Vec<_>>());
            return Err(said(e));
        }
        if crate::faces::cmds::on(&d.root) {
            crate::faces::cmds::carried(&t.lib, &t.real, &same);
        }
    }
    if crash("across") {
        return Err("crash".into());
    }

    // 4. The originals.
    if copy {
        return Ok(Carried { each: each.into_iter().map(|e| e.map(|x| x.0)).collect(), note });
    }
    let mut gone = Vec::new();
    for (l, e) in loads.iter().zip(&mut each) {
        let Ok((to, _)) = e else { continue };
        if l.ready == l.src {
            gone.push(l.key.clone());
            continue;
        }
        match patience.with(|| remove_original(&l.src)) {
            Ok(()) => gone.push(l.key.clone()),
            // It won't go, so it wasn't moved: no second one, and the marks stay.
            Err(why) => {
                match there {
                    There::Same => drop(d.db.move_media_entries(&[(to.key.clone(), l.key.clone())])),
                    There::Other(t) => drop(t.db.forget(&[to.key.clone()])),
                    There::Shut(_) => {}
                }
                let _ = std::fs::remove_file(&to.to);
                cross_out(&[(l, to)]);
                *e = Err(if place::in_use(&why) { why } else { io::Error::new(why.kind(), format!("couldn't remove the original: {why}")) });
            }
        }
    }
    if crash("deleted") {
        return Err("crash".into());
    }

    // 5. Nothing of them here any more.
    let forgotten = match there {
        There::Same => d.db.cross_out(Kind::Move, &gone),
        There::Other(_) => d.db.left(&gone),
        There::Shut(_) => d.db.forget(&gone).and_then(|_| d.db.cross_out(Kind::Move, &gone)),
    };
    if let Err(e) = forgotten {
        crate::log::line(&format!("MOVE {} files are written down as under way still: {e}", gone.len()));
    }
    if crate::faces::cmds::on(&d.root) {
        match there {
            There::Same => crate::faces::cmds::moved(&same),
            _ => crate::faces::cmds::forgotten(&gone),
        }
    }
    Ok(Carried { each: each.into_iter().map(|e| e.map(|x| x.0)).collect(), note })
}

// ── after a crash ───────────────────────────────────────────────────────────

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Finished {
    /// Files whose move was completed.
    pub done: usize,
    /// Files that were being moved to another place and are at both.
    pub twice: Vec<String>,
}

/// Complete what was under way when FoxCull ended, by what is on the disk.
/// `reach` opens the other drive of a pair, if it is certainly there.
pub(crate) fn finish(d: &Drive, reach: &dyn Fn(&Open) -> Option<Drive>) -> Finished {
    let _hold = files();
    let out = settle(d, reach);
    if out != Finished::default() {
        crate::log::line(&format!("MOVE finished after the last time on {}: {} done, {} at both places", d.root.display(), out.done, out.twice.len()));
    }
    out
}

fn settle(d: &Drive, reach: &dyn Fn(&Open) -> Option<Drive>) -> Finished {
    let mut out = Finished::default();
    let rows = match d.db.under_way() {
        Ok(rows) if d.real.is_dir() => rows,
        Ok(_) => return out,
        Err(e) => {
            crate::log::line(&format!("MOVE what was under way can't be read: {e}"));
            return out;
        }
    };
    for p in rows {
        let src = if p.kind == Kind::Back { d.recycle.join(&p.src) } else { d.real.join(&p.src) };
        let dst = if p.kind == Kind::Trash { d.recycle.join(&p.dst) } else { d.real.join(&p.dst) };
        let (is, there) = (file_stamp(&src), same_file(p.stamp, file_stamp(&dst)));
        let still_here = is != (0, 0) && p.kind != Kind::In;
        let pair = [(p.src.clone(), p.dst.clone())];
        let name = || p.src.rsplit('/').next().unwrap_or_default().to_string();
        let res = match p.kind {
            // It never left. (A copy that has got its name is beside it.)
            _ if still_here => {
                let copy = match p.kind {
                    Kind::Move => there,
                    Kind::Out => reach(&p).is_some_and(|o| same_file(p.stamp, file_stamp(&o.real.join(&p.dst)))),
                    _ => false,
                };
                if copy && same_file(p.stamp, is) {
                    out.twice.push(p.src.clone());
                }
                d.db.cross_out(p.kind, &[p.src.clone()])
            }
            Kind::Move if there => d.db.join_entries(&pair).map(|_| out.done += 1).and_then(|_| d.db.cross_out(Kind::Move, &[p.src.clone()])),
            Kind::Trash if there => d.db.trashed(&[(p.dst.clone(), p.src.clone(), name(), p.at)]).map(|_| out.done += 1),
            Kind::Back if there => d.db.back(&pair, p.undo).map(|_| out.done += 1),
            // This drive got the file, and its catalog not yet the marks.
            Kind::In if there => match (d.db.marked(&p.src), &p.marks) {
                (Ok(false), Some(m)) => d.db.arrived(&[(p.src.clone(), m.clone())]).map(|_| out.done += 1),
                (Err(e), _) => Err(e),
                _ => d.db.cross_out(Kind::In, &[p.src.clone()]),
            },
            Kind::Out => match reach(&p) {
                // The other drive isn't here. If it has the marks, they aren't
                // needed at a place where no file is any more; they stay in the
                // pair. If nobody can say whether it does, nothing is touched.
                None if p.across => d.db.forget(&[p.src.clone()]),
                None => Ok(()),
                Some(o) => {
                    let at_its_place = same_file(p.stamp, file_stamp(&o.real.join(&p.dst)));
                    settle(&o, &|_| None);
                    match (p.across, at_its_place, o.db.marked(&p.dst), &p.marks) {
                        (true, ..) => d.db.left(&[p.src.clone()]).map(|_| out.done += 1),
                        (false, true, Ok(false), Some(m)) => {
                            o.db.arrived(&[(p.dst.clone(), m.clone())]).and_then(|_| d.db.left(&[p.src.clone()])).map(|_| out.done += 1)
                        }
                        (false, true, Ok(_), _) => d.db.left(&[p.src.clone()]).map(|_| out.done += 1),
                        (false, true, Err(e), _) => Err(e),
                        // Neither here nor there: somebody took it elsewhere.
                        (false, false, ..) => d.db.cross_out(Kind::Out, &[p.src.clone()]),
                    }
                }
            },
            // At neither place, or changed since: the check for missing files
            // looks for it.
            _ => d.db.cross_out(p.kind, &[p.src.clone()]),
        };
        if let Err(e) = res {
            crate::log::line(&format!("MOVE one from the last time stays open: {e}"));
        }
    }
    out
}

#[cfg(test)]
#[path = "moves_tests.rs"]
mod tests;
