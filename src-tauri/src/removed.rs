//! The list of deleted files, for removing the same photos from Google Photos
//! later. Google names a photo's bytes by their SHA-1 in base64, so that is what
//! is kept, with the name, the size and the capture time beside it.
//!
//! Deleting stays instant: a file is noted when it goes to the Trash, and its
//! bytes are read from there afterwards, by a job that takes up again where it
//! was stopped. Nothing leaves the Trash for good before it has been read. Files
//! that go to Windows' own Recycle Bin are read before they go.
//!
//! No network code here or anywhere near: the list is a file the owner saves.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use base64::Engine;
use sha1::{Digest, Sha1};

use crate::cameras::{self, Shot};
use crate::catalog::Catalog;
use crate::library_db::RemovedRow;
use crate::media::{self, Kind};

/// Standard base64 of the SHA-1 of a file's bytes, and how many there were.
/// `on_read` gets the number of bytes just read.
pub fn sha1_of(path: &Path, on_read: &mut dyn FnMut(u64)) -> std::io::Result<(String, i64)> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut size = 0i64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        size += n as i64;
        on_read(n as u64);
    }
    Ok((base64::engine::general_purpose::STANDARD.encode(h.finalize()), size))
}

/// Everything the list says about a file. `name` tells its type: in the Trash a
/// file may be stored under another one.
fn read(path: &Path, name: &str, on_read: &mut dyn FnMut(u64)) -> std::io::Result<RemovedRow> {
    let (sha1, size) = sha1_of(path, on_read)?;
    let kind = media::classify(Path::new(name));
    Ok(RemovedRow {
        name: name.to_string(),
        size,
        shot: cameras::shot_of(path, kind),
        shape: crate::shapes::shape_of(path, kind),
        sha1: Some(sha1),
        ..RemovedRow::default()
    })
}

/// Read a file that is about to be deleted for good.
pub fn note(path: &Path, rel: String, at: i64, on_read: &mut dyn FnMut(u64)) -> RemovedRow {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let known = read(path, &name, on_read).unwrap_or_else(|_| RemovedRow { sha1: Some(String::new()), ..RemovedRow::default() });
    RemovedRow { rel, name, removed_at: at, ..known }
}

/// Read every noted file whose bytes haven't been read, from the Trash. Files
/// that were in the Trash before this list existed are noted first. `tick` gets
/// (bytes done, bytes in all) and stops the job by returning true; what is left
/// is read next time. `only` limits it to these Trash names.
pub fn finish(db: &Catalog, recycle: &Path, only: Option<&HashSet<String>>, tick: &dyn Fn(u64, u64) -> bool) {
    // An unplugged drive is not an emptied Trash.
    if !recycle.is_dir() {
        return;
    }
    {
        // Not in the middle of a restore: its files would be noted as deleted.
        let _hold = crate::moves::files();
        let trash: Vec<_> = db.list_trash().into_iter().map(|t| (t.stored, t.orig, t.name, t.deleted_at)).collect();
        let _ = db.note_trashed(&trash);
    }
    let todo: Vec<(RemovedRow, u64)> = db
        .removed_pending()
        .into_iter()
        .filter(|r| only.is_none_or(|o| r.stored.as_ref().is_some_and(|s| o.contains(s))))
        .map(|r| {
            let size = r.stored.as_ref().and_then(|s| std::fs::metadata(recycle.join(s)).ok()).map_or(0, |m| m.len());
            (r, size)
        })
        .collect();
    let total: u64 = todo.iter().map(|t| t.1).sum();
    let done = std::cell::Cell::new(0u64);
    for (r, _) in todo {
        if tick(done.get(), total) {
            return;
        }
        let path = r.stored.as_ref().map(|s| recycle.join(s));
        let found = path.as_ref().and_then(|p| {
            read(p, &r.name, &mut |n| {
                done.set(done.get() + n);
                tick(done.get(), total);
            })
            .ok()
        });
        match found {
            Some(facts) => {
                let _ = db.set_removed_read(r.id, &facts);
            }
            // Emptied by hand in Explorer: no bytes to read any more. Locked or
            // unplugged: left for next time.
            None if recycle.is_dir() && path.is_none_or(|p| !p.exists()) => {
                let _ = db.set_removed_read(r.id, &RemovedRow { sha1: Some(String::new()), size: r.size, ..RemovedRow::default() });
            }
            None => {}
        }
    }
    tick(total, total);
}

/// A name without what copying and Google's editing add to it, and its type.
/// The same rules as `stemOf` in `google-copies.ts`.
fn stem_ext(name: &str) -> (String, String) {
    let l = name.to_lowercase();
    let (mut s, e) = l.rsplit_once('.').unwrap_or((&l, ""));
    if let Some((base, n)) = s.strip_suffix(')').and_then(|x| x.rsplit_once('(')) {
        if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
            s = base.trim_end();
        }
    }
    for tail in ["-edited", "_edited", "-effects"] {
        s = s.strip_suffix(tail).filter(|b| !b.is_empty()).unwrap_or(s);
    }
    (s.to_string(), if e == "jpeg" { "jpg".into() } else { e.to_string() })
}

fn from_google(rel: &str) -> bool {
    rel.split('/').any(|p| p.eq_ignore_ascii_case("takeout") || p.eq_ignore_ascii_case("google photos"))
}

/// A file that is on the drive now.
#[derive(Clone, Default)]
pub struct Here {
    pub path: PathBuf,
    pub rel: String,
    pub mtime: i64,
    pub size: i64,
    /// What it says of itself, when that has been read.
    pub shot: Option<Shot>,
    /// Read only for files as big as a deleted one.
    pub sha1: Option<String>,
}

impl Here {
    fn name(&self) -> &str {
        self.rel.rsplit('/').next().unwrap_or(&self.rel)
    }
}

/// Which files of the drive could be a deleted one's other copy, so must be
/// looked at before the list is made: (needs its camera and time, needs its
/// bytes read), by index.
pub fn to_check(rows: &[RemovedRow], here: &[Here]) -> (Vec<usize>, Vec<usize>) {
    let stems: HashSet<String> = rows.iter().map(|r| stem_ext(&r.name).0).collect();
    let sizes: HashSet<i64> = rows.iter().filter(|r| r.size > 0 && r.sha1.is_some()).map(|r| r.size).collect();
    let shots = (0..here.len()).filter(|&i| here[i].shot.is_none() && stems.contains(&stem_ext(here[i].name()).0)).collect();
    let bytes = (0..here.len()).filter(|&i| sizes.contains(&here[i].size)).collect();
    (shots, bytes)
}

/// The deleted files whose photo is still on the drive, by id. Deleting one of
/// two copies, or Google's copy of a photo he kept, says nothing against the
/// photo: listing it would take a kept photo out of Google Photos. When in doubt
/// a file is left out, because that mistake costs nothing.
pub fn kept(rows: &[RemovedRow], here: &[Here]) -> HashSet<i64> {
    let mut by_time: HashMap<i64, Vec<&Here>> = HashMap::new();
    let mut by_stem: HashMap<String, Vec<&Here>> = HashMap::new();
    let mut bytes: HashSet<&str> = HashSet::new();
    for h in here {
        if let Some(t) = h.shot.as_ref().and_then(|s| s.taken) {
            by_time.entry(t).or_default().push(h);
        }
        by_stem.entry(stem_ext(h.name()).0).or_default().push(h);
        bytes.extend(h.sha1.as_deref());
    }
    let no_shot = Shot::default();
    let same_shot = |r: &RemovedRow, h: &Here| -> bool {
        let ((a, ae), (b, be)) = (stem_ext(&r.name), stem_ext(h.name()));
        let (ka, kb) = (media::classify(Path::new(&r.name)), media::classify(Path::new(&h.rel)));
        let google = from_google(&r.rel);
        // A RAW kept without its JPEG, or the other way round, is the photo kept.
        let still = |k| matches!(k, Kind::Image | Kind::Raw);
        if ae != be && !(still(ka) && still(kb)) {
            return false;
        }
        let (s, t) = (&r.shot, h.shot.as_ref().unwrap_or(&no_shot));
        if !s.model.is_empty() && !t.model.is_empty() && !s.make.eq_ignore_ascii_case(&t.make) {
            return false;
        }
        let both_ms = s.taken_ms.is_some() && t.taken_ms.is_some();
        if both_ms && s.taken_ms != t.taken_ms {
            return false;
        }
        match (s.taken, t.taken) {
            (Some(x), Some(y)) => x == y && (a == b || (both_ms && !s.model.is_empty() && s.model == t.model)),
            // Google's copies lose their date now and then: the name decides.
            _ => google && a == b,
        }
    };
    rows.iter()
        .filter(|r| {
            r.sha1.as_deref().is_some_and(|s| bytes.contains(s))
                || r.shot.taken.and_then(|t| by_time.get(&t)).into_iter().flatten().any(|h| same_shot(r, h))
                || by_stem.get(&stem_ext(&r.name).0).into_iter().flatten().any(|h| same_shot(r, h))
        })
        .map(|r| r.id)
        .collect()
}

#[derive(Debug, PartialEq, Default)]
pub struct Made {
    pub json: String,
    pub items: usize,
    /// Left out: the shot is still on the drive.
    pub kept: usize,
    /// Left out: gone before their bytes were read.
    pub unread: usize,
}

/// `{version, made, drive, items: [{name, path, sha1, sha1_hex, size, taken,
/// taken_ms, width, height, camera}]}`. `sha1` is base64, the way Google writes
/// it. `taken` is the clock on the wall where it was taken and `taken_ms` the same
/// clock in milliseconds, as if it were UTC. A photo carries that clock itself; a
/// clip carries UTC, which `local` (seconds to add at that moment) turns into this
/// computer's time. What a file doesn't say is null.
pub fn list(rows: &[RemovedRow], kept: &HashSet<i64>, drive: &str, made: i64, local: &dyn Fn(i64) -> i64) -> Made {
    let mut out = Made::default();
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for r in rows {
        let Some(sha1) = r.sha1.as_deref().filter(|s| !s.is_empty()) else {
            out.unread += 1;
            continue;
        };
        if kept.contains(&r.id) {
            out.kept += 1;
            continue;
        }
        if !seen.insert(sha1) {
            continue;
        }
        let video = media::classify(Path::new(&r.name)) == Kind::Video;
        let clock = r.shot.taken.map(|t| (if video { t + local(t) } else { t }, r.shot.taken_ms.unwrap_or(0)));
        let hex = base64::engine::general_purpose::STANDARD.decode(sha1).unwrap_or_default().iter().map(|b| format!("{b:02x}")).collect::<String>();
        let maker = &r.shot.make;
        let camera = match (maker.as_str(), r.shot.model.as_str()) {
            ("", "") => None,
            (a, "") => Some(a.to_string()),
            ("", b) => Some(b.to_string()),
            // "NIKON CORPORATION" + "NIKON D5200"
            (a, b) if a.split(' ').next().unwrap_or(a).eq_ignore_ascii_case(b.split(' ').next().unwrap_or(b)) => Some(b.to_string()),
            (a, b) => Some(format!("{a} {b}")),
        };
        items.push(serde_json::json!({
            "name": r.name,
            "path": r.rel,
            "sha1": sha1,
            "sha1_hex": hex,
            "size": r.size,
            "taken": clock.map(|(t, ms)| format!("{}.{ms:03}", iso(t))),
            "taken_ms": clock.map(|(t, ms)| t * 1000 + ms),
            "width": r.shape.map(|s| s.0),
            "height": r.shape.map(|s| s.1),
            "camera": camera,
        }));
    }
    out.items = items.len();
    let doc = serde_json::json!({ "version": 1, "made": iso(made) + "Z", "drive": drive, "items": items });
    out.json = serde_json::to_string_pretty(&doc).unwrap_or_default();
    out
}

/// 1699531654 → "2023-11-09T12:07:34".
pub fn iso(unix: i64) -> String {
    let (days, secs) = (unix.div_euclid(86_400), unix.rem_euclid(86_400));
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("foxcull-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Trash")).unwrap();
        d
    }
    fn trash(c: &Catalog, names: &[&str]) {
        let rows: Vec<_> = names.iter().map(|n| (n.to_string(), format!("Pics/{n}"), n.to_string(), 5)).collect();
        c.add_trash_many(&rows).unwrap();
    }

    #[test]
    fn hashes_the_way_google_writes_them() {
        let d = dir("sha");
        std::fs::write(d.join("a"), b"abc").unwrap();
        // SHA-1("abc") = a9993e36 4706816a ba3e2571 7850c26c 9cd0d89d
        assert_eq!(sha1_of(&d.join("a"), &mut |_| {}).unwrap(), ("qZk+NkcGgWq6PiVxeFDCbJzQ2J0=".into(), 3));
        assert!(sha1_of(&d.join("nope"), &mut |_| {}).is_err());
        let r = note(&d.join("a"), "Pics/a".into(), 7, &mut |_| {});
        assert_eq!((r.sha1.as_deref(), r.size, r.name.as_str(), r.stored), (Some("qZk+NkcGgWq6PiVxeFDCbJzQ2J0="), 3, "a", None));
    }

    #[test]
    fn a_stopped_job_takes_up_where_it_was() {
        let d = dir("finish");
        let bin = d.join("Trash");
        let c = Catalog::open(&d.join("c.sqlite")).unwrap();
        for n in ["a.jpg", "b.jpg", "c.jpg"] {
            std::fs::write(bin.join(n), n).unwrap();
        }
        trash(&c, &["a.jpg", "b.jpg", "c.jpg", "gone.jpg"]);
        // Stopped after the first file.
        finish(&c, &bin, None, &|done, _| done > 0);
        assert_eq!(c.removed_pending().len(), 3);
        // Only what is about to be emptied.
        finish(&c, &bin, Some(&HashSet::from(["c.jpg".to_string()])), &|_, _| false);
        assert_eq!(c.removed_pending().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["b.jpg", "gone.jpg"]);
        // The drive is out: nothing is given up.
        finish(&c, &d.join("unplugged"), None, &|_, _| false);
        assert_eq!(c.removed_pending().len(), 2);
        finish(&c, &bin, None, &|_, _| false);
        assert!(c.removed_pending().is_empty());
        let l = list(&c.list_removed(), &HashSet::new(), "W:/", 0, &|_| 0);
        assert_eq!((l.items, l.kept, l.unread), (3, 0, 1));
    }

    fn row(id: i64, rel: &str, size: i64, taken: Option<i64>, ms: Option<i64>) -> RemovedRow {
        RemovedRow {
            id,
            rel: rel.into(),
            name: rel.rsplit('/').next().unwrap().into(),
            size,
            sha1: Some(format!("h{id}")),
            shot: Shot { make: "samsung".into(), model: "S23".into(), taken, taken_ms: ms },
            ..RemovedRow::default()
        }
    }

    #[test]
    fn a_photo_still_here_is_not_listed() {
        let here: Vec<Here> = [
            ("P/S23/20231109_120734.heic", 900, Some(50), Some(7), ""),
            ("P/S23/DSC_1.nef", 5000, Some(60), None, ""),
            ("P/S23/burst_2.jpg", 800, Some(70), Some(200), ""),
            ("P/copy/WA0001.jpg", 333, None, None, "h9"),
        ]
        .into_iter()
        .map(|(rel, size, taken, taken_ms, sha1)| Here {
            rel: rel.into(),
            size,
            shot: Some(Shot { make: "samsung".into(), model: "S23".into(), taken, taken_ms }),
            sha1: Some(sha1.to_string()).filter(|s| !s.is_empty()),
            ..Here::default()
        })
        .collect();
        let check = |r: RemovedRow| !kept(&[r], &here).is_empty();
        // Google's copy of a photo he kept, whatever type or name Google made.
        assert!(check(row(1, "P/Takeout/20231109_120734.jpg", 100, Some(50), Some(7))));
        assert!(check(row(1, "P/Takeout/20231109_120734-edited(1).jpg", 100, Some(50), None)));
        assert!(check(row(1, "P/Takeout/20231109_120734.jpg", 100, None, None)));
        assert!(!check(row(1, "P/Takeout/20231109_120734.jpg", 100, Some(51), None)), "another time is another photo");
        // One of two copies, also under another name.
        assert!(check(row(1, "P/x/20231109_120734.heic", 900, Some(50), Some(7))));
        assert!(check(row(1, "P/x/renamed.heic", 900, Some(50), Some(7))));
        assert!(check(row(9, "P/x/anything.jpg", 333, None, None)), "the same bytes");
        // The JPEG beside a RAW he kept: the photo is still there. A clip isn't.
        assert!(check(row(1, "P/S23/DSC_1.jpg", 100, Some(60), None)));
        assert!(check(row(1, "P/Takeout/DSC_1.jpg", 100, Some(60), None)));
        assert!(!check(row(1, "P/S23/DSC_1.mp4", 100, Some(60), None)));
        // Another shot of the burst.
        assert!(!check(row(1, "P/S23/burst_1.jpg", 800, Some(70), Some(100))));
        // Its own name and no time: too little to say, outside Google's copies.
        assert!(!check(row(1, "P/x/WA0001.jpg", 334, None, None)));
        assert!(check(row(1, "P/Takeout/WA0001.jpg", 334, None, None)));
        // Same name and second from another camera.
        let mut other = row(1, "P/x/20231109_120734.heic", 100, Some(50), None);
        other.shot.make = "Apple".into();
        assert!(!check(other));
    }

    #[test]
    fn only_likely_files_are_looked_at() {
        let h = |rel: &str, size: i64, shot: Option<Shot>| Here { rel: rel.into(), size, shot, ..Here::default() };
        let here = [h("P/a.jpg", 1, None), h("P/b.jpg", 2, None), h("P/c.jpg", 3, None), h("P/a.heic", 4, Some(Shot::default()))];
        let rows = [row(1, "P/Takeout/A-edited.jpg", 3, None, None)];
        assert_eq!(to_check(&rows, &here), (vec![0], vec![2]));
        assert_eq!(stem_ext("IMG_1 (2).JPEG"), ("img_1".into(), "jpg".into()));
        assert_eq!(stem_ext("-edited.jpg").0, "-edited");
        assert_eq!(stem_ext("Trip (Goa).jpg").0, "trip (goa)");
    }

    #[test]
    fn the_file_it_writes() {
        let abc = "qZk+NkcGgWq6PiVxeFDCbJzQ2J0=";
        let mut photo = row(1, "P/a.jpg", 10, Some(1_699_531_654), Some(45));
        photo.sha1 = Some(abc.into());
        photo.shape = Some((4000, 3000));
        let mut again = row(2, "P/copy.jpg", 10, Some(1_699_531_654), Some(45));
        again.sha1 = Some(abc.into());
        let mut bare = row(5, "P/n.jpg", 9, None, None);
        bare.shot = Shot::default();
        let mut nikon = row(6, "P/m.jpg", 9, None, None);
        nikon.shot = Shot { make: "NIKON CORPORATION".into(), model: "NIKON D5200".into(), ..Shot::default() };
        let rows = [photo, again, row(3, "P/v2.mp4", 20, Some(0), None), row(4, "P/kept.jpg", 9, None, None), bare, nikon];
        let india = |_: i64| 19_800;
        let l = list(&rows, &HashSet::from([4]), "P:/", 1_766_620_800, &india);
        assert_eq!((l.items, l.kept, l.unread), (4, 1, 0));
        let v: serde_json::Value = serde_json::from_str(&l.json).unwrap();
        assert_eq!((&v["version"], &v["made"], &v["drive"]), (&1.into(), &"2025-12-25T00:00:00Z".into(), &"P:/".into()));
        assert_eq!(
            v["items"][0],
            serde_json::json!({
                "name": "a.jpg", "path": "P/a.jpg", "sha1": abc, "sha1_hex": "a9993e364706816aba3e25717850c26c9cd0d89d", "size": 10,
                "taken": "2023-11-09T12:07:34.045", "taken_ms": 1_699_531_654_045i64, "width": 4000, "height": 3000, "camera": "samsung S23",
            })
        );
        // A clip's UTC, shown on the clock here.
        assert_eq!((&v["items"][1]["taken"], &v["items"][1]["taken_ms"]), (&"1970-01-01T05:30:00.000".into(), &19_800_000.into()));
        assert_eq!(v["items"][3]["camera"], "NIKON D5200");
        let n = &v["items"][2];
        assert!(["taken", "taken_ms", "width", "height", "camera"].iter().all(|k| n[k].is_null()));
        assert_eq!(iso(951_782_400), "2000-02-29T00:00:00");
    }
}
