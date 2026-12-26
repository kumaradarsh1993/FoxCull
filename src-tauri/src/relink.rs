//! Finding a file again that isn't where the catalog has it.
//!
//! Cameras use the same names over and over, so a name proves nothing. A mark
//! follows a file only when it is certain (`find`):
//!
//! - what is known about the file (its size and time, noted when it was read)
//!   has to fit, and exactly one file may fit;
//! - when several do (the photo was copied), the folder decides: the one folder
//!   where more of its neighbours are than anywhere else;
//! - when nothing is known about a file, a whole folder has to agree, and a
//!   photo marked "reject" stays a "?": it would be deleted on a guess.
//!
//! And a file with marks of its own is never the one that is missing.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Instant;

use rayon::prelude::*;
use tauri::AppHandle;

use crate::catalog::Catalog;
use crate::commands::{collect_cancellable, emit_job, file_stamp, job_finished, job_token, warm_pool, Activity, ScanReport};
use crate::drives;
use crate::library::Drive;

/// When a file was changed and how large it is, in seconds and bytes.
pub(crate) type Stamp = (i64, i64);

/// The same moment on two drives? Cards keep it in steps of two seconds, and as
/// the time on the wall: after a change of time zone it's off by whole quarters
/// of an hour.
pub(crate) fn same_time(a: i64, b: i64) -> bool {
    let off = (a - b).abs();
    let quarter = off % 900;
    off <= 2 || (off <= 26 * 3600 && (quarter <= 2 || quarter >= 898))
}

/// As it was: the same size and the same time. (0, 0) is a file that isn't there.
pub(crate) fn same_file(a: Stamp, b: Stamp) -> bool {
    a != (0, 0) && b != (0, 0) && a.1 == b.1 && same_time(a.0, b.0)
}

/// A file that is missing.
#[derive(Clone, Debug)]
pub(crate) struct Gone {
    pub rel: String,
    /// What it was like when it was last read.
    pub was: Option<Stamp>,
    pub rejected: bool,
}

fn parent(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |x| x.0)
}
fn name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// Where each of `gone` is now, for those that are certain. `disk` is every
/// media file on the drive, without those that have marks.
pub(crate) fn find(gone: &[Gone], disk: &[(String, Stamp)]) -> Vec<(String, String)> {
    let mut by_name: HashMap<String, Vec<&(String, Stamp)>> = HashMap::new();
    for f in disk {
        by_name.entry(name(&f.0).to_lowercase()).or_default().push(f);
    }
    // Who could it be? By what is known, or for want of that by name.
    let could: Vec<Vec<&str>> = gone
        .iter()
        .map(|g| {
            let named = by_name.get(&name(&g.rel).to_lowercase()).map_or(&[][..], |v| v.as_slice());
            named.iter().filter(|f| !f.0.eq_ignore_ascii_case(&g.rel) && g.was.is_none_or(|w| same_file(w, f.1))).map(|f| f.0.as_str()).collect()
        })
        .collect();
    // Which folder has most of the files that were together?
    let mut home: HashMap<&str, HashMap<&str, usize>> = HashMap::new();
    let mut together: HashMap<&str, usize> = HashMap::new();
    for (g, c) in gone.iter().zip(&could) {
        *together.entry(parent(&g.rel)).or_default() += 1;
        let dirs: HashSet<&str> = c.iter().map(|f| parent(f)).collect();
        for d in dirs {
            *home.entry(parent(&g.rel)).or_default().entry(d).or_default() += 1;
        }
    }
    let moved_to = |old: &str| -> Option<(&str, usize)> {
        let votes = home.get(old)?;
        let best = votes.iter().max_by_key(|v| *v.1)?;
        let alone = votes.values().filter(|n| *n == best.1).count() == 1;
        alone.then_some((*best.0, *best.1))
    };
    let mut out: Vec<(String, String)> = Vec::new();
    for (g, c) in gone.iter().zip(&could) {
        let folder = moved_to(parent(&g.rel));
        let there = folder.and_then(|(d, n)| {
            let mut hits = c.iter().filter(|f| parent(f) == d);
            Some((*hits.next()?, n)).filter(|_| hits.next().is_none())
        });
        let to = match (g.was.is_some(), &c[..]) {
            (true, [one]) => Some(*one),
            // Copies of the same photo: the one its neighbours went with.
            (true, _) => there.map(|t| t.0),
            // Nothing but names: two or more files, and more than half of them.
            (false, _) => there.filter(|t| !g.rejected && t.1 >= 2 && t.1 * 2 > together[parent(&g.rel)]).map(|t| t.0),
        };
        if let Some(to) = to {
            out.push((g.rel.clone(), to.to_string()));
        }
    }
    // Two missing files can't both be the same one: then neither is certain.
    let mut claimed: HashMap<String, usize> = HashMap::new();
    for (_, to) in &out {
        *claimed.entry(to.to_lowercase()).or_default() += 1;
    }
    out.retain(|(_, to)| claimed[&to.to_lowercase()] == 1);
    out
}

/// The missing among `rels`, with what is known about them.
pub(crate) fn describe(catalog: &Catalog, rels: &[String]) -> Vec<Gone> {
    let stamps = catalog.stamps();
    let rejects: HashSet<String> = catalog.list_by_flag("reject").into_iter().collect();
    rels.iter().map(|rel| Gone { rel: rel.clone(), was: stamps.get(rel).copied(), rejected: rejects.contains(rel) }).collect()
}

/// "That folder went there": the files of `prefix` that are missing, looked for
/// in `dest` (a folder on the disk, `dest_rel` in the catalog), first where they
/// were below it, then in the folder itself. What is another file is left out.
pub(crate) fn in_folder(gone: &[Gone], prefix: &str, dest: &Path, dest_rel: &str) -> (Vec<(String, String)>, Vec<String>) {
    let (mut pairs, mut left) = (Vec::new(), Vec::new());
    let mut used: HashSet<String> = HashSet::new();
    for g in gone {
        // Missing at the top of the drive: only what was right there, not the
        // whole drive.
        let below = if prefix.is_empty() {
            (!g.rel.contains('/')).then_some(g.rel.as_str())
        } else {
            g.rel.strip_prefix(prefix).and_then(|r| r.strip_prefix('/'))
        };
        let Some(below) = below else { continue };
        let fits = |sub: &str| {
            let to = if dest_rel.is_empty() { sub.to_string() } else { format!("{dest_rel}/{sub}") };
            let is = file_stamp(&dest.join(sub));
            // Changed since, or only its time or its size: it may still be the
            // one, somebody pointed at this folder. Both: another photo.
            let other = g.was.is_some_and(|w| w.1 != is.1 && !same_time(w.0, is.0));
            (is != (0, 0) && !other && !used.contains(&to.to_lowercase())).then_some(to)
        };
        match fits(below).or_else(|| fits(name(below))) {
            Some(to) => {
                used.insert(to.to_lowercase());
                pairs.push((g.rel.clone(), to));
            }
            None => left.push(g.rel.clone()),
        }
    }
    (pairs, left)
}

/// Forget the marks of files that are gone for good. Those that are there after
/// all only lose their "?", and without the drive nothing is forgotten.
pub(crate) fn forget_gone(catalog: &Catalog, root: &Path, rels: &[String]) -> Result<Vec<String>, String> {
    if !root.is_dir() {
        return Err(format!("{} isn't connected", crate::away::drive_name(root)));
    }
    let (back, gone): (Vec<String>, Vec<String>) = rels.iter().cloned().partition(|r| root.join(r).symlink_metadata().is_ok());
    catalog.clear_missing(&back);
    // It went while they were looked for.
    if !root.is_dir() {
        return Err(format!("{} isn't connected", crate::away::drive_name(root)));
    }
    catalog.forget(&gone).map_err(|e| crate::away::said(root, &e.to_string()))?;
    Ok(gone)
}

/// Every file of a walk with its stamp, by its key.
pub(crate) fn listed(root: &Path, files: Vec<(PathBuf, i64, u64)>) -> Vec<(String, Stamp)> {
    files.into_iter().map(|(p, at, size)| (crate::commands::rel_under(root, &p), (at, size as i64))).collect()
}

// ── on the open drive ───────────────────────────────────────────────────────

impl Catalog {
    /// Marks of missing files go to the files they turned out to be. Left out,
    /// in the same step that writes them: one whose marks went elsewhere since
    /// it was looked for, and a file that has marks of its own.
    pub(crate) fn relink_entries(&self, pairs: &[(String, String)]) -> rusqlite::Result<Vec<(String, String)>> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let mut done = Vec::new();
        for (from, to) in pairs {
            if from == to || (crate::moves::marked_in(&tx, from)? && !crate::moves::marked_in(&tx, to)?) {
                Self::move_in(&tx, &[(from.clone(), to.clone())])?;
                done.push((from.clone(), to.clone()));
            }
        }
        tx.commit()?;
        self.tell_developed(&conn);
        Ok(done)
    }
}

/// Give the marks of missing files to those found for them, minutes after they
/// were looked for: each is looked at again, while nothing else moves files.
pub(crate) fn apply(app: Option<&AppHandle>, d: &Drive, pairs: &[(String, String)]) -> Result<Vec<(String, String)>, String> {
    if pairs.is_empty() {
        return Ok(Vec::new());
    }
    let _hold = crate::moves::files();
    d.same_as_before()?;
    let there = |rel: &String| d.real.join(rel).symlink_metadata().is_ok();
    // Back where it was: it only loses its "?".
    let (back, away): (Vec<_>, Vec<_>) = pairs.iter().cloned().partition(|(from, _)| there(from));
    d.db.clear_missing(&back.iter().map(|p| p.0.clone()).collect::<Vec<_>>());
    let found: Vec<_> = away.into_iter().filter(|(_, to)| there(to)).collect();
    let done = d.db.relink_entries(&found).map_err(|e| crate::away::said(&d.root, &e.to_string()))?;
    if crate::faces::cmds::on(&d.root) {
        crate::faces::cmds::moved(&done);
    }
    if let Some(app) = app {
        crate::films::moved(app, shown_pairs(d, &done));
        crate::library::reread_catalog(app);
    }
    Ok(back.into_iter().filter(|(from, to)| from == to).chain(done).collect())
}

/// Keys as the full paths the library and the films use.
pub(crate) fn shown_pairs(d: &Drive, pairs: &[(String, String)]) -> Vec<(String, String)> {
    let at = |rel: &str| drives::shown(&d.root, rel).to_string_lossy().to_string();
    pairs.iter().map(|(a, b)| (at(a), at(b))).collect()
}

/// Check that every file with marks is where the catalog has it, put right the
/// spelling of those that are, and look for the rest. Two passes, cheapest first:
///
/// 1. **Is it there?** For the files with marks. If nothing is missing the drive
///    is never walked, which is why a normal launch costs a few hundred looks.
/// 2. **Where did it go?** (`find`), only if something is missing. Marks are
///    never deleted here: what isn't certain is flagged, so the grid shows a "?"
///    and somebody can point at the file.
pub(crate) fn scan(app: &AppHandle, relink: bool) -> Result<ScanReport, String> {
    let t0 = Instant::now();
    let d = crate::library::drive(app)?;
    let mut tracked = d.db.tracked_rels();
    let stop = job_token("catalog-scan");
    let ended = |why: String| {
        job_finished("catalog-scan", &stop);
        Err(why)
    };
    let tell = |detail: String| {
        emit_job(app, Activity { id: "catalog-scan".into(), label: "Looking for moved files".into(), state: "running".into(), detail: Some(detail), cancellable: true, ..Default::default() });
    };
    // Each file's key as the disk spells it; `None` = not there. (Only "not
    // found" is missing. A file that won't say anything is there.)
    let keys: Vec<Option<String>> = warm_pool().install(|| {
        tracked
            .par_iter()
            .map(|rel| {
                let p = d.real.join(rel);
                match std::fs::canonicalize(&p) {
                    Ok(seen) => Some(drives::key_seen(&d.root, &d.real, &p, Some(&seen))),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(_) => p.symlink_metadata().ok().map(|_| rel.clone()),
                }
            })
            .collect()
    });
    let mut missing: Vec<String> = tracked.iter().zip(&keys).filter(|(_, k)| k.is_none()).map(|(rel, _)| rel.clone()).collect();
    // A drive that went meanwhile has no files at all; that is not "missing".
    if let (false, Err(why)) = (missing.is_empty(), d.same_as_before()) {
        return ended(why);
    }
    let odd: Vec<(String, String)> = tracked.iter().zip(&keys).filter_map(|(rel, k)| Some((rel.clone(), k.clone()?))).filter(|(rel, k)| rel != k).collect();
    if relink && !odd.is_empty() {
        match crate::respell::put_right(&d, &odd) {
            Ok(()) => {
                crate::library::reread_catalog(app);
                tracked = d.db.tracked_rels();
            }
            Err(e) => crate::log::line(&format!("CATALOG {} files are spelled differently on the disk, and it stays that way: {e}", odd.len())),
        }
    }
    let missing_before = missing.len();
    let mut found: Vec<(String, String)> = Vec::new();
    let mut scanned_files = 0usize;
    if !missing.is_empty() && relink {
        let mut paths: Vec<(PathBuf, i64, u64)> = Vec::new();
        let last = std::cell::Cell::new(Instant::now());
        collect_cancellable(&d.real, true, &mut paths, &|n| {
            if last.get().elapsed().as_millis() >= 400 {
                last.set(Instant::now());
                tell(format!("{missing_before} to find; {n} files looked at"));
            }
            stop.load(Ordering::SeqCst)
        });
        if stop.load(Ordering::SeqCst) {
            return ended(crate::library::STOPPED.into());
        }
        if let Err(why) = d.same_as_before() {
            return ended(why);
        }
        scanned_files = paths.len();
        // Files that already carry marks are off-limits: adopting one would
        // overwrite a second photo's marks to "fix" the first.
        let gone: HashSet<&String> = missing.iter().collect();
        let owned: HashSet<String> = tracked.iter().filter(|r| !gone.contains(r)).map(|r| r.to_lowercase()).collect();
        let disk: Vec<(String, Stamp)> = listed(&d.real, paths).into_iter().filter(|f| !owned.contains(&f.0.to_lowercase())).collect();
        found = match apply(Some(app), &d, &find(&describe(&d.db, &missing), &disk)) {
            Ok(done) => done,
            Err(why) => return ended(why),
        };
    }
    job_finished("catalog-scan", &stop);
    {
        // What a move or a delete took meanwhile has no marks here any more, and
        // what came back isn't missing.
        let _hold = crate::moves::files();
        d.same_as_before()?;
        let resolved: HashSet<&String> = found.iter().map(|f| &f.0).collect();
        missing.retain(|m| !resolved.contains(m) && d.db.marked(m).unwrap_or(true) && d.real.join(m).symlink_metadata().is_err());
        d.db.set_missing(&missing).map_err(|e| format!("could not record missing files: {e}"))?;
    }
    let report = ScanReport {
        moved: shown_pairs(&d, &found),
        tracked: tracked.len(),
        missing: missing_before,
        relinked: found.len(),
        still_missing: missing.len(),
        scanned_files,
        elapsed_ms: t0.elapsed().as_millis() as u64,
    };
    crate::log::line(&format!(
        "CATALOG-SCAN tracked={} missing={} relinked={} unresolved={} respelled={} walked={} {}ms",
        report.tracked,
        report.missing,
        report.relinked,
        report.still_missing,
        odd.len(),
        report.scanned_files,
        report.elapsed_ms
    ));
    Ok(report)
}

/// Somebody pointed at the file (`to`, a key) that `rel` is.
pub(crate) fn one(app: &AppHandle, d: &Drive, rel: &str, to: &str) -> Result<(), String> {
    let pair = [(rel.to_string(), to.to_string())];
    if rel != to && drives::same_letters(rel, to) {
        crate::respell::put_right(d, &pair)?;
        crate::library::reread_catalog(app);
        d.db.clear_missing(&[rel.to_string(), to.to_string()]);
        return Ok(());
    }
    if !apply(Some(app), d, &pair)?.is_empty() {
        return Ok(());
    }
    if d.real.join(rel).symlink_metadata().is_ok() {
        return Err("The file is back where it was, with its marks.".into());
    }
    if d.db.marked(to).map_err(|e| e.to_string())? {
        return Err("That photo or video has marks of its own, so it isn't the missing one. Nothing was changed.".into());
    }
    // Its marks are elsewhere already: nothing is missing here.
    d.db.clear_missing(&[rel.to_string()]);
    Ok(())
}

/// Somebody pointed at the folder that `rel_dir` went to. What was found, and
/// what still isn't.
pub(crate) fn folder(app: &AppHandle, d: &Drive, rel_dir: &str, dest: &Path, dest_rel: &str) -> Result<(Vec<(String, String)>, Vec<String>), String> {
    let prefix = rel_dir.trim_end_matches('/');
    let gone = describe(&d.db, &d.db.missing_under(prefix));
    let (pairs, mut left) = in_folder(&gone, prefix, dest, dest_rel);
    let done = apply(Some(app), d, &pairs)?;
    let resolved: HashSet<&String> = done.iter().map(|p| &p.0).collect();
    let still: HashSet<String> = d.db.missing_under(prefix).into_iter().collect();
    left.extend(pairs.iter().map(|p| p.0.clone()).filter(|r| !resolved.contains(r) && still.contains(r)));
    crate::log::line(&format!("RELINK-FOLDER from={prefix} to={dest_rel} relinked={} unresolved={}", done.len(), left.len()));
    Ok((done, left))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gone(rel: &str, was: Option<Stamp>) -> Gone {
        Gone { rel: rel.into(), was, rejected: false }
    }
    fn on(files: &[(&str, i64, i64)]) -> Vec<(String, Stamp)> {
        files.iter().map(|f| (f.0.to_string(), (f.1, f.2))).collect()
    }
    fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn the_same_moment() {
        let t = 1_790_000_000;
        assert!(same_time(t, t) && same_time(t, t + 2) && same_time(t + 5 * 3600 + 1800, t), "another time zone");
        assert!(same_time(t, t + 3599) && !same_time(t, t + 1000) && !same_time(t, t + 40 * 3600));
        assert!(!same_file((t, 5), (t, 6)) && !same_file((0, 0), (0, 0)) && same_file((t, 5), (t + 1, 5)));
    }

    /// Deleted in Explorer, and another camera's IMG_0001 is the only one left.
    #[test]
    fn another_photo_of_that_name_is_not_it() {
        let g = [gone("Trip/IMG_0001.JPG", Some((100, 5_000)))];
        assert!(find(&g, &on(&[("Other/IMG_0001.JPG", 100, 5_001)])).is_empty(), "another size");
        assert!(find(&g, &on(&[("Other/IMG_0001.JPG", 7_000, 5_000)])).is_empty(), "another time");
        assert_eq!(find(&g, &on(&[("Other/img_0001.jpg", 100, 5_000)])), pairs(&[("Trip/IMG_0001.JPG", "Other/img_0001.jpg")]));
        // Nothing known about it: a name alone isn't enough.
        assert!(find(&[gone("Trip/IMG_0001.JPG", None)], &on(&[("Other/IMG_0001.JPG", 100, 5_000)])).is_empty());
    }

    /// Copied to two places: only the folder that has its neighbours as well.
    #[test]
    fn copies_need_their_neighbours() {
        let g: Vec<Gone> = (1..4).map(|i| gone(&format!("Trip/{i}.JPG"), Some((i, i)))).collect();
        let both = [("A/1.JPG", 1, 1), ("B/1.JPG", 1, 1)];
        assert!(find(&g[..1], &on(&both)).is_empty(), "either could be it");
        let mut disk = on(&both);
        disk.extend(on(&[("B/2.JPG", 2, 2), ("B/3.JPG", 3, 3)]));
        assert_eq!(find(&g, &disk), pairs(&[("Trip/1.JPG", "B/1.JPG"), ("Trip/2.JPG", "B/2.JPG"), ("Trip/3.JPG", "B/3.JPG")]));
        // Two whole copies: nobody can say, however the names are sorted.
        disk.extend(on(&[("A/2.JPG", 2, 2), ("A/3.JPG", 3, 3)]));
        assert!(find(&g, &disk).is_empty());
    }

    /// Nothing but names: the folder has to agree, and no reject on a guess.
    #[test]
    fn names_alone_need_the_folder_and_never_carry_a_reject() {
        let mut g: Vec<Gone> = (1..4).map(|i| gone(&format!("Trip/{i}.JPG"), None)).collect();
        g[2].rejected = true;
        let disk = on(&[("New/1.JPG", 9, 9), ("New/2.JPG", 9, 9), ("New/3.JPG", 9, 9)]);
        assert_eq!(find(&g, &disk), pairs(&[("Trip/1.JPG", "New/1.JPG"), ("Trip/2.JPG", "New/2.JPG")]));
        // Half of them isn't more than half.
        assert!(find(&g, &on(&[("New/1.JPG", 9, 9)])).is_empty());
        let four: Vec<Gone> = (1..5).map(|i| gone(&format!("Trip/{i}.JPG"), None)).collect();
        assert!(find(&four, &on(&[("New/1.JPG", 9, 9), ("New/2.JPG", 9, 9)])).is_empty());
    }

    #[test]
    fn one_file_isnt_two_missing_ones() {
        let g = [gone("A/1.JPG", Some((5, 5))), gone("B/1.JPG", Some((5, 5)))];
        assert!(find(&g, &on(&[("C/1.JPG", 5, 5)])).is_empty());
    }

    #[test]
    fn a_folder_somebody_pointed_at() {
        let d = std::env::temp_dir().join(format!("foxcull-relink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("New/sub")).unwrap();
        for f in ["New/1.JPG", "New/sub/2.JPG", "New/top.JPG"] {
            std::fs::write(d.join(f), b"12345").unwrap();
        }
        let (at, _) = file_stamp(&d.join("New/1.JPG"));
        let g = [
            gone("Old_1/1.JPG", Some((at, 5))),
            gone("Old_1/sub/2.JPG", None),
            // The same name further down: the file is taken already.
            gone("Old_1/deep/1.JPG", None),
            // Of another folder, whatever `_` may stand for elsewhere.
            gone("OldX1/top.JPG", None),
            gone("top.JPG", None),
        ];
        let (found, left) = in_folder(&g, "Old_1", &d.join("New"), "New");
        assert_eq!(found, pairs(&[("Old_1/1.JPG", "New/1.JPG"), ("Old_1/sub/2.JPG", "New/sub/2.JPG")]));
        assert_eq!(left, vec!["Old_1/deep/1.JPG".to_string()]);
        // From the top of the drive: what was right there, not everything.
        let (found, left) = in_folder(&g, "", &d.join("New"), "New");
        assert_eq!((found, left), (pairs(&[("top.JPG", "New/top.JPG")]), vec![]));
        // Another photo of that name: another size and another time.
        let (found, left) = in_folder(&[gone("Old_1/1.JPG", Some((77, 6)))], "Old_1", &d.join("New"), "New");
        assert_eq!((found.len(), left.len()), (0, 1));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The file came back since the list was made: it keeps its stars.
    #[test]
    fn only_what_is_gone_is_forgotten() {
        let d = std::env::temp_dir().join(format!("foxcull-forget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("back.jpg"), b"1").unwrap();
        let c = Catalog::open(&d.join("c.sqlite")).unwrap();
        let both = ["back.jpg".to_string(), "gone.jpg".to_string()];
        for r in &both {
            c.set_rating(r, 4).unwrap();
        }
        c.set_missing(&both).unwrap();
        assert!(forget_gone(&c, &d.join("no-drive"), &both).is_err());
        assert_eq!(c.tracked_rels().len(), 2, "without the drive nothing is forgotten");
        assert_eq!(forget_gone(&c, &d, &both).unwrap(), vec!["gone.jpg".to_string()]);
        assert_eq!(c.tracked_rels(), vec!["back.jpg".to_string()]);
        assert!(c.missing_under("").is_empty());
        drop(c);
        std::fs::remove_dir_all(&d).unwrap();
    }

    fn drive(tag: &str) -> (Drive, PathBuf) {
        let d = std::env::temp_dir().join(format!("foxcull-apply-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("New")).unwrap();
        let real = std::fs::canonicalize(&d).unwrap();
        (Drive::for_tests(Catalog::open(&d.join("catalog.sqlite")).unwrap(), &d, &real), d)
    }
    fn stars(d: &Drive, rel: &str) -> i64 {
        d.db.export_entries(&[rel.to_string()]).unwrap()[0].decision.as_ref().map_or(0, |x| x.0)
    }

    /// Renamed in Explorer and renamed back before the marks were moved: they
    /// used to be wiped, by a move of the file onto itself.
    #[test]
    fn renamed_and_renamed_back() {
        let (d, dir) = drive("back");
        std::fs::write(dir.join("New/a.jpg"), b"1").unwrap();
        d.db.set_rating("New/a.jpg", 5).unwrap();
        d.db.set_missing(&["New/a.jpg".into()]).unwrap();
        assert_eq!(apply(None, &d, &pairs(&[("New/a.jpg", "New/a.jpg")])).unwrap().len(), 1);
        assert_eq!((stars(&d, "New/a.jpg"), d.db.missing_under("").len()), (5, 0));
        d.db.move_media_entries(&pairs(&[("New/a.jpg", "New/a.jpg")])).unwrap();
        assert_eq!(stars(&d, "New/a.jpg"), 5);
        // Found under a new name, and renamed back in the meantime.
        std::fs::write(dir.join("New/b.jpg"), b"1").unwrap();
        assert!(apply(None, &d, &pairs(&[("New/a.jpg", "New/b.jpg")])).unwrap().is_empty());
        assert_eq!((stars(&d, "New/a.jpg"), stars(&d, "New/b.jpg")), (5, 0));
        drop(d);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Minutes went by since the search: what a move or a rating did meanwhile
    /// counts.
    #[test]
    fn what_happened_since_the_search_counts() {
        let (d, dir) = drive("since");
        for f in ["a.jpg", "b.jpg", "c.jpg"] {
            std::fs::write(dir.join("New").join(f), b"1").unwrap();
        }
        // Moved by FoxCull itself: its marks are there already.
        d.db.set_rating("New/a.jpg", 4).unwrap();
        // The other one was rated.
        d.db.set_rating("Old/b.jpg", 5).unwrap();
        d.db.set_rating("New/b.jpg", 1).unwrap();
        d.db.set_rating("Old/c.jpg", 3).unwrap();
        let done = apply(None, &d, &pairs(&[("Old/a.jpg", "New/a.jpg"), ("Old/b.jpg", "New/b.jpg"), ("Old/c.jpg", "New/c.jpg"), ("Old/d.jpg", "New/d.jpg")])).unwrap();
        assert_eq!(done, pairs(&[("Old/c.jpg", "New/c.jpg")]));
        assert_eq!((stars(&d, "New/a.jpg"), stars(&d, "New/b.jpg"), stars(&d, "Old/b.jpg"), stars(&d, "New/c.jpg")), (4, 1, 5, 3));
        drop(d);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
