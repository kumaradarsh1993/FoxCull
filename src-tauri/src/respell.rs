//! Marks under two spellings of one file.
//!
//! Rename a folder in letter case only ("trip" to "Trip") and Windows and macOS
//! still find every file under the old name, so nothing is missing. But the
//! catalog compares letters: the stars are under "trip/", the grid asks for
//! "Trip/", and shows none. Here they come together again (`put_right`), after a
//! copy of the catalog was put beside it.
//!
//! When both spellings have marks (the folder was rated again) they are joined:
//! every tag and event, cuts from whichever has them, and for stars, colour,
//! pick or reject and Develop the later change where both say something.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use tauri::AppHandle;

use crate::away::has_marks;
use crate::catalog::{Catalog, MediaMeta};
use crate::drives;
use crate::library::Drive;

fn when(conn: &Connection, table: &str, column: &str, rel: &str) -> rusqlite::Result<i64> {
    let at = conn.query_row(&format!("SELECT {column} FROM {table} WHERE rel = ?1"), [rel], |r| r.get::<_, Option<i64>>(0)).optional()?;
    Ok(at.flatten().unwrap_or(0))
}

/// `b` is what the file has, `a` what it had under its other name; `a_later` says
/// which stars were given last, `a_newer` which Develop settings. What comes out,
/// and whether anything of the two had to give way.
fn joined(a: MediaMeta, b: MediaMeta, a_later: bool, a_newer: bool) -> (MediaMeta, bool) {
    let mut lost = false;
    let mut m = b.clone();
    let none = (0, None, None);
    let (x, y) = (a.decision.unwrap_or(none.clone()), b.decision.unwrap_or(none));
    let (first, then) = if a_later { (&x, &y) } else { (&y, &x) };
    lost |= x.0 != 0 && y.0 != 0 && x.0 != y.0;
    lost |= x.1.is_some() && y.1.is_some() && x.1 != y.1;
    lost |= x.2.is_some() && y.2.is_some() && x.2 != y.2;
    let d = (if first.0 != 0 { first.0 } else { then.0 }, first.1.clone().or(then.1.clone()), first.2.clone().or(then.2.clone()));
    m.decision = (d != (0, None, None)).then_some(d);
    for (into, from) in [(&mut m.tags, a.tags), (&mut m.events, a.events), (&mut m.covers, a.covers)] {
        for t in from {
            if !into.contains(&t) {
                into.push(t);
            }
        }
    }
    lost |= a.trim.is_some() && m.trim.is_some() && a.trim != m.trim;
    m.trim = m.trim.or(a.trim);
    lost |= !a.segments.is_empty() && !m.segments.is_empty() && (&a.segments, &a.segments_more) != (&m.segments, &m.segments_more);
    if m.segments.is_empty() {
        m.segments = a.segments;
        m.segments_more = a.segments_more;
    }
    lost |= a.develop.is_some() && m.develop.is_some() && a.develop != m.develop;
    m.develop = if a_newer { a.develop.or(m.develop) } else { m.develop.or(a.develop) };
    m.apart |= a.apart;
    m.clip = m.clip.or(a.clip);
    m.capture = m.capture.or(a.capture);
    m.duration = m.duration.or(a.duration);
    m.camera = m.camera.or(a.camera);
    (m, lost)
}

impl Catalog {
    /// The marks of `from` go to `to`, where there may be some already. How many
    /// files had marks that contradicted each other.
    pub(crate) fn join_entries(&self, pairs: &[(String, String)]) -> rusqlite::Result<usize> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let mut gave_way = 0;
        for (from, to) in pairs {
            let mut both = Self::export_in(&tx, &[from.clone(), to.clone()])?.into_iter();
            let (a, b) = (both.next().unwrap_or_default(), both.next().unwrap_or_default());
            if from == to || !has_marks(&a) || !has_marks(&b) {
                Self::move_in(&tx, &[(from.clone(), to.clone())])?;
                continue;
            }
            let (ta, tb) = (when(&tx, "decisions", "updated_at", from)?, when(&tx, "decisions", "updated_at", to)?);
            let (da, db) = (when(&tx, "develops", "updated", from)?, when(&tx, "develops", "updated", to)?);
            let (m, lost) = joined(a, b, ta > tb, da > db);
            gave_way += usize::from(lost);
            tx.execute("UPDATE events SET cover_rel = ?2 WHERE cover_rel = ?1", params![from, to])?;
            Self::import_in(&tx, &[(to.clone(), m)])?;
            tx.execute("UPDATE decisions SET updated_at = ?2 WHERE rel = ?1", params![to, ta.max(tb)])?;
            crate::library_db::move_caches(&tx, from, to)?;
            Self::forget_in(&tx, from)?;
        }
        tx.execute("DELETE FROM dir_counts", [])?;
        tx.commit()?;
        self.tell_developed(&conn);
        Ok(gave_way)
    }

    /// A copy of the whole catalog in `file`, whatever else is writing to it.
    pub(crate) fn copy_to(&self, file: &Path) -> Result<(), String> {
        let part = file.with_extension("part");
        let _ = std::fs::remove_file(&part);
        self.conn.lock().execute("VACUUM INTO ?1", [part.to_string_lossy()]).map_err(|e| e.to_string())?;
        crate::place::rename_new(&part, file).map_err(|e| e.to_string())
    }
}

/// Files whose marks are under another spelling than the one the disk has, as
/// (there, as it should be). Certain only: asked for by the old name, the disk
/// answers with the new one.
pub(crate) fn astray(d: &Drive, tracked: &[String], listed: &HashSet<&str>) -> Vec<(String, String)> {
    let odd: Vec<&String> = tracked.iter().filter(|t| !listed.contains(t.as_str())).collect();
    if odd.is_empty() {
        return Vec::new();
    }
    let by_letters: HashMap<String, &str> = listed.iter().map(|l| (l.to_lowercase(), *l)).collect();
    odd.into_iter()
        .filter_map(|old| {
            let now = *by_letters.get(&old.to_lowercase())?;
            let key = drives::key(&d.root, &d.real, &d.real.join(old));
            (key == now).then(|| (old.clone(), now.to_string()))
        })
        .collect()
}

/// Bring the marks of `pairs` to the names the disk has. First the catalog is
/// copied, once a day at most; without that copy nothing is changed.
pub(crate) fn put_right(d: &Drive, pairs: &[(String, String)]) -> Result<(), String> {
    if pairs.is_empty() {
        return Ok(());
    }
    let _hold = crate::moves::files();
    let day = crate::commands::iso_utc(crate::commands::now());
    let keep: PathBuf = d.file.with_file_name(format!("catalog-before-names-{}.sqlite", &day[..10]));
    if !keep.is_file() {
        d.db.copy_to(&keep)?;
    }
    let gave_way = d.db.join_entries(pairs).map_err(|e| crate::away::said(&d.root, &e.to_string()))?;
    crate::log::line(&format!(
        "CATALOG {} files had their marks under another spelling of their name; {gave_way} had two that differ, the earlier ones are in {}",
        pairs.len(),
        keep.file_name().unwrap_or_default().to_string_lossy()
    ));
    if crate::faces::cmds::on(&d.root) {
        crate::faces::cmds::moved(pairs);
    }
    Ok(())
}

/// A folder is being opened: put right what is astray among its files, so that
/// its marks show now and not after the next check for missing files.
pub(crate) fn on_opening(app: &AppHandle, tracked: &[String], listed: &HashSet<&str>) {
    // Most of what isn't listed is simply missing, or in another folder.
    let letters: HashSet<String> = listed.iter().map(|l| l.to_lowercase()).collect();
    if !tracked.iter().any(|t| !listed.contains(t.as_str()) && letters.contains(&t.to_lowercase())) {
        return;
    }
    let Ok(d) = crate::library::drive(app) else { return };
    let pairs = astray(&d, tracked, listed);
    match put_right(&d, &pairs) {
        Ok(()) if pairs.is_empty() => {}
        Ok(()) => crate::library::reread_catalog(app),
        Err(e) => crate::log::line(&format!("CATALOG {} files are spelled differently on the disk, and it stays that way: {e}", pairs.len())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> (Catalog, PathBuf) {
        let d = std::env::temp_dir().join(format!("foxcull-respell-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        (Catalog::open(&d.join("catalog.sqlite")).unwrap(), d)
    }
    fn one(c: &Catalog, rel: &str) -> MediaMeta {
        c.export_entries(&[rel.to_string()]).unwrap().remove(0)
    }
    fn at(c: &Catalog, rel: &str, t: i64) {
        c.conn.lock().execute("UPDATE decisions SET updated_at = ?2 WHERE rel = ?1", params![rel, t]).unwrap();
    }

    /// Rated, the folder renamed in letter case only, and rated again.
    #[test]
    fn both_spellings_have_marks() {
        let (c, d) = temp("both");
        let (old, new) = ("trip/a.mp4".to_string(), "Trip/a.mp4".to_string());
        c.set_rating(&old, 5).unwrap();
        c.set_flag(&old, Some("pick".into())).unwrap();
        c.add_tag_many(&[old.clone()], "lake").unwrap();
        c.set_trim(&old, 1.0, 4.0).unwrap();
        let ev = c.create_event("Summer").unwrap();
        c.add_to_event(ev, &[old.clone()]).unwrap();
        c.set_event_cover(ev, Some(&old)).unwrap();
        at(&c, &old, 100);
        c.set_rating(&new, 3).unwrap();
        c.add_tag_many(&[new.clone()], "boat").unwrap();
        at(&c, &new, 200);
        assert_eq!(c.join_entries(&[(old.clone(), new.clone())]).unwrap(), 1, "5 stars gave way to 3");
        let m = one(&c, &new);
        assert_eq!(m.decision, Some((3, None, Some("pick".into()))), "the later stars, and the pick nobody took back");
        assert_eq!((m.tags, m.events, m.covers, m.trim), (vec!["boat".into(), "lake".into()], vec!["Summer".into()], vec!["Summer".into()], Some((1.0, 4.0))));
        assert_eq!(one(&c, &old), MediaMeta::default());
        // The other way round the earlier spelling is the later rating.
        c.set_rating(&old, 1).unwrap();
        at(&c, &old, 300);
        c.join_entries(&[(old, new.clone())]).unwrap();
        assert_eq!(one(&c, &new).decision, Some((1, None, Some("pick".into()))));
        drop(c);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Nothing that agrees counts as given up, and one side alone just moves.
    #[test]
    fn nothing_to_choose_between() {
        let (c, d) = temp("one");
        c.set_rating("trip/a.jpg", 4).unwrap();
        c.set_rating("trip/b.jpg", 4).unwrap();
        c.set_rating("Trip/b.jpg", 4).unwrap();
        c.set_apart(&["trip/b.jpg".into()], true).unwrap();
        let pairs: Vec<_> = ["a", "b"].iter().map(|n| (format!("trip/{n}.jpg"), format!("Trip/{n}.jpg"))).collect();
        assert_eq!(c.join_entries(&pairs).unwrap(), 0);
        assert_eq!(one(&c, "Trip/a.jpg").decision, Some((4, None, None)));
        assert!(one(&c, "Trip/b.jpg").apart);
        assert_eq!(c.tracked_rels().len(), 2);
        drop(c);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The copy has everything as it was, and is made before anything changes.
    #[test]
    fn a_copy_of_the_catalog_first() {
        let (db, d) = temp("copy");
        std::fs::create_dir_all(d.join("Trip")).unwrap();
        std::fs::write(d.join("Trip/a.jpg"), b"1").unwrap();
        db.set_rating("trip/a.jpg", 4).unwrap();
        db.set_rating("Trip/a.jpg", 2).unwrap();
        let real = std::fs::canonicalize(&d).unwrap();
        let drive = Drive::for_tests(db, &d, &real);
        put_right(&drive, &[("trip/a.jpg".into(), "Trip/a.jpg".into())]).unwrap();
        let kept = std::fs::read_dir(&d).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("catalog-before-names-")).unwrap();
        let before = Catalog::open(&kept.path()).unwrap();
        assert_eq!((one(&before, "trip/a.jpg").decision, one(&before, "Trip/a.jpg").decision), (Some((4, None, None)), Some((2, None, None))));
        assert_eq!(drive.db.tracked_rels(), vec!["Trip/a.jpg".to_string()]);
        // On a disk that tells the letters apart these are two files.
        let listed: HashSet<&str> = ["Trip/a.jpg"].into();
        let odd = astray(&drive, &["trip/a.jpg".to_string(), "Trip/a.jpg".to_string(), "gone.jpg".to_string()], &listed);
        let expected = if d.join("trip/a.jpg").exists() { vec![("trip/a.jpg".to_string(), "Trip/a.jpg".to_string())] } else { vec![] };
        assert_eq!(odd, expected);
        drop((before, drive));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
