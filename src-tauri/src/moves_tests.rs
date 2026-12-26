//! What is left when the power goes out at each step of a move, and what the
//! next opening makes of it: of both drives, or of either one alone.

use super::*;

fn scratch(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("foxcull-moves-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("Trip")).unwrap();
    std::fs::create_dir_all(d.join("Picks")).unwrap();
    std::fs::create_dir_all(d.join("FoxCull Trash")).unwrap();
    d
}
fn open(d: &Path) -> Drive {
    Drive::for_tests(Catalog::open(&d.join("catalog.sqlite")).unwrap(), d, &std::fs::canonicalize(d).unwrap())
}
fn put(d: &Path, rel: &str, bytes: &str) {
    std::fs::write(d.join(rel), bytes).unwrap();
}
fn read(d: &Path, rel: &str) -> Option<String> {
    std::fs::read_to_string(d.join(rel)).ok()
}
fn marks(d: &Drive, rel: &str) -> MediaMeta {
    d.db.export_entries(&[rel.to_string()]).unwrap().remove(0)
}
fn stars(d: &Drive, rel: &str) -> i64 {
    marks(d, rel).decision.map_or(0, |x| x.0)
}
/// Stars, a tag, an event with this photo on its cover, and out of its stack.
fn mark(d: &Drive, rel: &str, n: i64) {
    let one = [rel.to_string()];
    d.db.set_rating(rel, n).unwrap();
    d.db.add_tag_many(&one, "lake").unwrap();
    let ev = d.db.create_event("Summer").unwrap();
    d.db.add_to_event(ev, &one).unwrap();
    d.db.set_event_cover(ev, Some(rel)).unwrap();
    d.db.set_apart(&one, true).unwrap();
}
/// All of `mark`, and at one place only.
fn whole(m: &MediaMeta) -> bool {
    m.tags == ["lake"] && m.events == ["Summer"] && m.covers == ["Summer"] && m.apart && m.decision.is_some()
}
fn item(d: &Drive, rel: &str, dir: &str) -> Item {
    Item { src: d.real.join(rel), key: rel.into(), dir: d.real.join(dir), dir_key: dir.into(), name: rel.rsplit('/').next().unwrap().into() }
}
fn to_trash(d: &Drive, rel: &str) -> Item {
    Item { dir: d.recycle.clone(), dir_key: String::new(), ..item(d, rel, "") }
}
/// A copy that is whole, waiting for its name.
fn loaded(from: &Drive, to: &Drive, rel: &str) -> Load {
    let ready = to.real.join("Picks").join(format!(".{}.part", rel.replace('/', "-")));
    std::fs::copy(from.real.join(rel), &ready).unwrap();
    let (at, _) = file_stamp(&from.real.join(rel));
    std::fs::File::options().write(true).open(&ready).unwrap().set_modified(std::time::UNIX_EPOCH + Duration::from_secs(at as u64)).unwrap();
    Load { src: from.real.join(rel), key: rel.into(), ready, dir: to.real.join("Picks"), dir_key: "Picks".into(), name: rel.rsplit('/').next().unwrap().into() }
}
fn dies_at<T>(step: &'static str, f: impl FnOnce() -> T) -> T {
    CRASH.with(|c| c.set(step));
    let out = f();
    CRASH.with(|c| c.set(""));
    out
}
fn nobody(_: &Open) -> Option<Drive> {
    None
}
fn idle(d: &Drive) -> bool {
    d.db.under_way().unwrap().is_empty()
}

#[test]
fn a_move_takes_everything_along() {
    let t = scratch("move");
    let d = open(&t);
    put(&t, "Trip/a.jpg", "a");
    put(&t, "Trip/b.jpg", "b");
    put(&t, "Picks/b.jpg", "other");
    mark(&d, "Trip/a.jpg", 5);
    d.db.set_rating("Picks/b.jpg", 1).unwrap();
    let out = rename_batch(&d, Kind::Move, false, &[item(&d, "Trip/a.jpg", "Picks"), item(&d, "Trip/b.jpg", "Picks"), item(&d, "Trip/gone.jpg", "Picks")], &place::rename_new).unwrap();
    let keys: Vec<Option<String>> = out.into_iter().map(|r| r.ok().map(|x| x.key)).collect();
    assert_eq!(keys, [Some("Picks/a.jpg".into()), Some("Picks/b (2).jpg".into()), None]);
    assert!(whole(&marks(&d, "Picks/a.jpg")) && marks(&d, "Trip/a.jpg") == MediaMeta::default());
    assert_eq!((read(&t, "Picks/b.jpg"), read(&t, "Picks/b (2).jpg"), stars(&d, "Picks/b.jpg"), stars(&d, "Picks/b (2).jpg")), (Some("other".into()), Some("b".into()), 1, 0));
    assert!(idle(&d));
}

/// The marks of a missing photo stay its own: a new file doesn't get its name.
#[test]
fn a_name_with_marks_on_it_is_taken() {
    let t = scratch("held");
    let d = open(&t);
    put(&t, "Trip/a.jpg", "new");
    d.db.set_rating("Picks/a.jpg", 5).unwrap(); // and no such file
    let out = rename_batch(&d, Kind::Move, false, &[item(&d, "Trip/a.jpg", "Picks")], &place::rename_new).unwrap();
    assert_eq!(out[0].as_ref().unwrap().key, "Picks/a (2).jpg");
    assert_eq!((stars(&d, "Picks/a.jpg"), stars(&d, "Picks/a (2).jpg")), (5, 0));
}

/// Somebody took the name between the look and the rename.
#[test]
fn a_name_that_was_taken_meanwhile() {
    let t = scratch("race");
    let d = open(&t);
    put(&t, "Trip/a.jpg", "mine");
    mark(&d, "Trip/a.jpg", 5);
    let quick = |from: &Path, to: &Path| {
        if to.ends_with("a.jpg") {
            std::fs::write(to, "theirs").unwrap();
        }
        place::rename_new(from, to)
    };
    let out = rename_batch(&d, Kind::Move, false, &[item(&d, "Trip/a.jpg", "Picks")], &quick).unwrap();
    assert_eq!(out[0].as_ref().unwrap().key, "Picks/a (2).jpg");
    assert_eq!((read(&t, "Picks/a.jpg"), read(&t, "Picks/a (2).jpg")), (Some("theirs".into()), Some("mine".into())));
    assert!(whole(&marks(&d, "Picks/a (2).jpg")) && idle(&d));
}

/// The same, and the catalog takes nothing any more just then: the file before it
/// has its new place already. "Nothing was moved" has to be true.
#[test]
fn a_taken_name_and_a_catalog_that_gives_up() {
    let t = scratch("both");
    let d = open(&t);
    for n in ["a", "b"] {
        put(&t, &format!("Trip/{n}.jpg"), n);
        d.db.set_rating(&format!("Trip/{n}.jpg"), 5).unwrap();
    }
    let quick = |from: &Path, to: &Path| {
        if to.ends_with("b.jpg") {
            std::fs::write(to, "theirs").unwrap();
            d.db.conn.lock().execute_batch("PRAGMA query_only = 1").unwrap();
        }
        place::rename_new(from, to)
    };
    assert!(rename_batch(&d, Kind::Move, false, &[item(&d, "Trip/a.jpg", "Picks"), item(&d, "Trip/b.jpg", "Picks")], &quick).is_err());
    d.db.conn.lock().execute_batch("PRAGMA query_only = 0").unwrap();
    assert_eq!((read(&t, "Trip/a.jpg").as_deref(), read(&t, "Trip/b.jpg").as_deref(), read(&t, "Picks/a.jpg")), (Some("a"), Some("b"), None));
    assert_eq!((stars(&d, "Trip/a.jpg"), stars(&d, "Trip/b.jpg")), (5, 5));
    finish(&d, &nobody);
    assert_eq!((idle(&d), read(&t, "Picks/b.jpg").as_deref()), (true, Some("theirs")));
}

/// The power goes out at each step, and the drive is opened again.
#[test]
fn a_move_on_one_drive_that_ended_half_way() {
    for step in ["written", "placed"] {
        let t = scratch(step);
        put(&t, "Trip/a.jpg", "a");
        {
            let d = open(&t);
            mark(&d, "Trip/a.jpg", 5);
            assert!(dies_at(step, || rename_batch(&d, Kind::Move, false, &[item(&d, "Trip/a.jpg", "Picks")], &place::rename_new)).is_err());
            assert!(!idle(&d));
        }
        let d = open(&t);
        let end = finish(&d, &nobody);
        let at = if step == "written" { "Trip/a.jpg" } else { "Picks/a.jpg" };
        assert_eq!(read(&t, at).as_deref(), Some("a"), "{step}");
        assert!(whole(&marks(&d, at)), "{step}");
        assert_eq!(d.db.tracked_rels(), [at], "{step}: at one place only");
        assert_eq!((end.done, end.twice.len(), idle(&d)), (usize::from(step == "placed"), 0, true), "{step}");
        assert_eq!(finish(&d, &nobody), Finished::default(), "a second time there is nothing left");
    }
}

#[test]
fn a_delete_that_ended_half_way() {
    for step in ["written", "placed"] {
        let t = scratch(step);
        put(&t, "Trip/a.jpg", "a");
        put(&t, "FoxCull Trash/a.jpg", "an earlier one");
        {
            let d = open(&t);
            mark(&d, "Trip/a.jpg", 5);
            assert!(dies_at(step, || rename_batch(&d, Kind::Trash, false, &[to_trash(&d, "Trip/a.jpg")], &place::rename_new)).is_err());
        }
        let d = open(&t);
        finish(&d, &nobody);
        assert!(idle(&d));
        if step == "written" {
            assert!(whole(&marks(&d, "Trip/a.jpg")) && d.db.list_trash().is_empty());
            continue;
        }
        let row = d.db.list_trash().remove(0);
        assert_eq!((row.stored.as_str(), row.orig.as_str(), row.name.as_str()), ("a (2).jpg", "Trip/a.jpg", "a.jpg"));
        assert_eq!((d.db.tracked_rels().len(), d.db.list_removed().len()), (0, 1));
        // And back, cut off as well.
        let back = Item { src: d.recycle.join("a (2).jpg"), key: "a (2).jpg".into(), dir: d.real.join("Trip"), dir_key: "Trip".into(), name: "a.jpg".into() };
        assert!(dies_at("placed", || rename_batch(&d, Kind::Back, true, &[back], &place::rename_new)).is_err());
        finish(&d, &nobody);
        assert!(whole(&marks(&d, "Trip/a.jpg")) && d.db.list_trash().is_empty() && d.db.list_removed().is_empty() && idle(&d));
        assert_eq!(read(&t, "Trip/a.jpg").as_deref(), Some("a"));
    }
}

/// Which files and marks there are after a crash at `step` and an opening of the
/// drives named in `opened` ("a" the one it left, "b" the one it went to).
fn across(step: &'static str, opened: &[&str]) -> (PathBuf, PathBuf) {
    let (a, b) = (scratch("left"), scratch("went"));
    put(&a, "Trip/a.jpg", "a");
    {
        let (d, t) = (open(&a), open(&b));
        mark(&d, "Trip/a.jpg", 5);
        let load = loaded(&d, &t, "Trip/a.jpg");
        assert!(dies_at(step, || carry_batch(&d, &There::Other(&t), false, &[load], &[])).is_err());
    }
    // What the half-written list does: part files go.
    for e in std::fs::read_dir(b.join("Picks")).unwrap().flatten() {
        if e.file_name().to_string_lossy().ends_with(".part") {
            std::fs::remove_file(e.path()).unwrap();
        }
    }
    for which in opened {
        let (this, other) = if *which == "a" { (&a, &b) } else { (&b, &a) };
        let alone = opened.len() == 1;
        let reach = |p: &Open| {
            assert_eq!(p.kind, Kind::Out);
            assert_eq!(p.other.as_deref(), Some(&*other.to_string_lossy()));
            (!alone).then(|| open(other))
        };
        finish(&open(this), &reach);
    }
    (a, b)
}

/// Whatever was reached, and whichever drive is opened: no mark is lost, none is
/// at two places without its file, and no file is gone.
#[test]
fn a_move_to_another_drive_that_ended_half_way() {
    // (step, is the original there, is the copy there with its name)
    for (step, left, went) in [("written", true, false), ("placed", true, true), ("marks", true, true), ("across", true, true), ("deleted", false, true)] {
        for opened in [&["a"][..], &["b"], &["a", "b"], &["b", "a"]] {
            let (a, b) = across(step, opened);
            let (d, t) = (open(&a), open(&b));
            let what = format!("{step}, then {opened:?}");
            assert_eq!((read(&a, "Trip/a.jpg").is_some(), read(&b, "Picks/a.jpg").is_some()), (left, went), "{what}: files");
            // The original keeps its marks as long as it is there.
            assert_eq!(whole(&marks(&d, "Trip/a.jpg")), left || opened == ["b"], "{what}: marks here");
            // The copy has them once its drive was opened, or had them already.
            let seen = opened.contains(&"b") || !["written", "placed"].contains(&step);
            if went && seen {
                assert!(whole(&marks(&t, "Picks/a.jpg")), "{what}: marks there");
            }
            if !went {
                assert_eq!(t.db.tracked_rels().len(), 0, "{what}: no marks without a file");
            }
            if opened.len() == 2 {
                assert!(idle(&d) && idle(&t), "{what}: nothing left to do");
            }
            if opened == ["a"] && step == "deleted" {
                assert!(!idle(&d), "{what}: it waits for the other drive");
                assert_eq!(finish(&d, &|_| Some(open(&b))).done, 1);
                assert!(idle(&d) && whole(&marks(&t, "Picks/a.jpg")));
            }
            drop((d, t));
            let _ = (std::fs::remove_dir_all(&a), std::fs::remove_dir_all(&b));
        }
    }
}

/// On the Mac the photo got other stars, and was moved on, before the drive it
/// came from was seen again. That is how it stays.
#[test]
fn what_was_done_on_the_other_drive_since_counts() {
    let (a, b) = across("deleted", &["b"]);
    let t = open(&b);
    t.db.set_rating("Picks/a.jpg", 2).unwrap();
    finish(&open(&a), &|_| Some(open(&b)));
    assert_eq!(stars(&t, "Picks/a.jpg"), 2);
    let (a, b) = across("deleted", &["b"]);
    let t = open(&b);
    rename_batch(&t, Kind::Move, false, &[item(&t, "Picks/a.jpg", "Trip")], &place::rename_new).unwrap();
    let d = open(&a);
    finish(&d, &|_| Some(open(&b)));
    assert_eq!((t.db.tracked_rels(), d.db.tracked_rels().len(), idle(&d)), (vec!["Trip/a.jpg".to_string()], 0, true));
}

/// The original was taken elsewhere in Explorer after the crash: its marks wait
/// for the check for missing files, and nothing at the new place is invented.
#[test]
fn a_pair_that_is_at_neither_place() {
    let (a, b) = across("written", &[]);
    std::fs::rename(a.join("Trip/a.jpg"), a.join("Picks/a.jpg")).unwrap();
    let d = open(&a);
    finish(&d, &nobody);
    assert!(whole(&marks(&d, "Trip/a.jpg")) && !idle(&d), "can't be told without the other drive");
    finish(&d, &|_| Some(open(&b)));
    assert!(whole(&marks(&d, "Trip/a.jpg")) && idle(&d));
    assert_eq!(open(&b).db.tracked_rels().len(), 0);
}

#[test]
fn to_another_drive_from_end_to_end() {
    for copy in [false, true] {
        let (a, b) = (scratch("whole-a"), scratch("whole-b"));
        put(&a, "Trip/a.jpg", "a");
        put(&a, "Trip/b.jpg", "b");
        put(&b, "Picks/b.jpg", "other");
        let (d, t) = (open(&a), open(&b));
        mark(&d, "Trip/a.jpg", 5);
        let loads = [loaded(&d, &t, "Trip/a.jpg"), loaded(&d, &t, "Trip/b.jpg")];
        let out = carry_batch(&d, &There::Other(&t), copy, &loads, &[]).unwrap();
        let keys: Vec<&str> = out.each.iter().map(|r| r.as_ref().unwrap().key.as_str()).collect();
        assert_eq!((keys, out.note), (vec!["Picks/a.jpg", "Picks/b (2).jpg"], None));
        assert!(whole(&marks(&t, "Picks/a.jpg")) && idle(&d) && idle(&t));
        assert_eq!((whole(&marks(&d, "Trip/a.jpg")), a.join("Trip/a.jpg").exists(), read(&b, "Picks/b.jpg").as_deref()), (copy, copy, Some("other")));
    }
}

/// The catalog on the other drive takes nothing (locked, full): files without
/// marks may go there, one with marks stays where it is.
#[test]
fn a_drive_that_takes_no_marks() {
    let (a, b) = (scratch("shut-a"), scratch("shut-b"));
    put(&a, "Trip/a.jpg", "a");
    put(&a, "Trip/b.jpg", "b");
    let (d, t) = (open(&a), open(&b));
    mark(&d, "Trip/a.jpg", 5);
    let loads = [loaded(&d, &t, "Trip/a.jpg"), loaded(&d, &t, "Trip/b.jpg")];
    let out = carry_batch(&d, &There::Shut("the catalog of drive E: can't be written to"), false, &loads, &[]).unwrap();
    assert!(out.each[0].as_ref().unwrap_err().to_string().contains("can't be written to"));
    assert!(out.each[1].is_ok());
    assert!(whole(&marks(&d, "Trip/a.jpg")) && a.join("Trip/a.jpg").exists() && !a.join("Trip/b.jpg").exists());
    assert!(idle(&d));
}

/// No room for a catalog to grow, at the worst moment: SQLite stops at the size
/// it has now.
fn full(db: &Catalog, on: bool) {
    let conn = db.conn.lock();
    let pages: i64 = conn.query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap();
    let _: i64 = conn.query_row(&format!("PRAGMA max_page_count = {}", if on { pages } else { 1_000_000_000 }), [], |r| r.get(0)).unwrap();
}

/// A full drive: nothing is moved, nothing is forgotten, and the reason is said.
#[test]
fn a_full_drive_undoes_the_batch() {
    let (a, b) = (scratch("full-a"), scratch("full-b"));
    let (d, t) = (open(&a), open(&b));
    // Marks too large for the pages there are.
    let tags: Vec<String> = (0..400).map(|i| format!("a rather long tag, number {i}")).collect();
    for n in ["a", "b"] {
        put(&a, &format!("Trip/{n}.jpg"), n);
        tags.iter().for_each(|tag| d.db.add_tag_many(&[format!("Trip/{n}.jpg")], tag).unwrap());
    }
    let before = marks(&d, "Trip/a.jpg");
    full(&t.db, true);
    let loads = [loaded(&d, &t, "Trip/a.jpg"), loaded(&d, &t, "Trip/b.jpg")];
    let why = carry_batch(&d, &There::Other(&t), false, &loads, &[]).unwrap_err();
    assert!(why.ends_with("is full"), "{why}");
    full(&t.db, false);
    assert!(read(&a, "Trip/a.jpg").is_some() && read(&a, "Trip/b.jpg").is_some() && read(&b, "Picks/a.jpg").is_none());
    assert_eq!((marks(&d, "Trip/a.jpg"), t.db.tracked_rels().len()), (before.clone(), 0));

    // The same into the Trash of the drive itself.
    full(&d.db, true);
    let why = rename_batch(&d, Kind::Trash, false, &[to_trash(&d, "Trip/a.jpg"), to_trash(&d, "Trip/b.jpg")], &place::rename_new).unwrap_err();
    full(&d.db, false);
    assert!(why.ends_with("is full"), "{why}");
    assert!(read(&a, "Trip/a.jpg").is_some() && std::fs::read_dir(&d.recycle).unwrap().next().is_none());
    assert_eq!((marks(&d, "Trip/a.jpg"), d.db.list_trash().len()), (before, 0));
    // With room again it works, and nothing from before is in the way.
    finish(&d, &nobody);
    assert!(rename_batch(&d, Kind::Trash, false, &[to_trash(&d, "Trip/a.jpg")], &place::rename_new).unwrap()[0].is_ok());
    assert!(idle(&d));
}

/// Deleting, restoring, moving and looking into the Trash, all at once.
#[test]
fn two_jobs_and_the_trash_at_once() {
    let t = scratch("busy");
    let names: Vec<String> = (0..60).map(|i| format!("{i:03}.jpg")).collect();
    let first = open(&t);
    for n in &names {
        put(&t, &format!("Trip/{n}"), n);
        first.db.set_rating(&format!("Trip/{n}"), 3).unwrap();
    }
    let (some, rest) = names.split_at(30);
    std::thread::scope(|s| {
        s.spawn(|| {
            let d = open(&t);
            for _ in 0..3 {
                let into: Vec<Item> = some.iter().map(|n| to_trash(&d, &format!("Trip/{n}"))).collect();
                into.chunks(TOGETHER).for_each(|c| rename_batch(&d, Kind::Trash, false, c, &place::rename_new).unwrap().into_iter().for_each(|r| drop(r.unwrap())));
                let back: Vec<Item> = some.iter().map(|n| Item { src: d.recycle.join(n), key: n.clone(), dir: d.real.join("Trip"), dir_key: "Trip".into(), name: n.clone() }).collect();
                back.chunks(TOGETHER).for_each(|c| rename_batch(&d, Kind::Back, false, c, &place::rename_new).unwrap().into_iter().for_each(|r| drop(r.unwrap())));
            }
        });
        s.spawn(|| {
            let d = open(&t);
            let items: Vec<Item> = rest.iter().map(|n| item(&d, &format!("Trip/{n}"), "Picks")).collect();
            items.chunks(TOGETHER).for_each(|c| rename_batch(&d, Kind::Move, false, c, &place::rename_new).unwrap().into_iter().for_each(|r| drop(r.unwrap())));
        });
        s.spawn(|| {
            let d = open(&t);
            for _ in 0..40 {
                for (row, _) in crate::trash_can::list(&d.db, &d.recycle) {
                    assert!(row.orig.starts_with("Trip/"), "taken in as if nobody knew where it was: {}", row.orig);
                }
            }
        });
    });
    for (n, at) in some.iter().map(|n| (n, "Trip")).chain(rest.iter().map(|n| (n, "Picks"))) {
        assert_eq!((read(&t, &format!("{at}/{n}")).as_deref(), stars(&first, &format!("{at}/{n}"))), (Some(n.as_str()), 3));
    }
    assert!(first.db.list_trash().is_empty() && idle(&first) && first.db.tracked_rels().len() == 60);
}

/// A catalog of an earlier version opens as it was, and that version finds
/// everything afterwards: no table of its own has changed.
#[test]
fn older_versions_get_along() {
    let t = scratch("older");
    let d = open(&t);
    d.db.set_rating("Trip/a.jpg", 4).unwrap();
    let shape = |c: &Catalog| -> Vec<String> {
        let conn = c.conn.lock();
        let mut st = conn.prepare("SELECT name || ': ' || sql FROM sqlite_master WHERE type = 'table' AND name NOT IN ('moving', 'about') ORDER BY name").unwrap();
        let rows = st.query_map([], |r| r.get(0)).unwrap();
        rows.map(|r| r.unwrap()).collect()
    };
    let was = shape(&d.db);
    d.db.conn.lock().execute_batch("DROP TABLE moving; DROP TABLE about;").unwrap(); // = made by nightly.37
    drop(d);
    let d = open(&t);
    assert_eq!((stars(&d, "Trip/a.jpg"), shape(&d.db)), (4, was));
    assert!(idle(&d));
}

/// Marks kept with a file in the Trash by a version without `apart` and covers.
#[test]
fn marks_written_by_an_older_version_are_read() {
    let m: MediaMeta = serde_json::from_str(r#"{"decision":[4,null,null],"tags":["lake"],"events":["Summer"]}"#).unwrap();
    assert_eq!((m.decision, m.apart, m.covers.len()), (Some((4, None, None)), false, 0));
}

/// A thumbnail of it is just being made: that's no reason to refuse. Somebody
/// who keeps it open is.
#[cfg(windows)]
#[test]
fn a_file_that_is_in_use_is_waited_for() {
    use std::os::windows::fs::OpenOptionsExt;
    let hold = |p: PathBuf| std::fs::File::options().read(true).share_mode(1).open(p).unwrap();
    let (a, b) = (scratch("use-a"), scratch("use-b"));
    let (d, t) = (open(&a), open(&b));
    for n in ["a", "b", "c"] {
        put(&a, &format!("Trip/{n}.jpg"), n);
        d.db.set_rating(&format!("Trip/{n}.jpg"), 5).unwrap();
    }
    std::thread::scope(|s| {
        let h = hold(a.join("Trip/a.jpg"));
        s.spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            drop(h);
        });
        assert!(rename_batch(&d, Kind::Move, false, &[item(&d, "Trip/a.jpg", "Picks")], &place::rename_new).unwrap()[0].is_ok());
    });
    // The original, after the copy.
    let load = loaded(&d, &t, "Trip/b.jpg");
    std::thread::scope(|s| {
        let h = hold(a.join("Trip/b.jpg"));
        s.spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            drop(h);
        });
        assert!(carry_batch(&d, &There::Other(&t), false, &[load], &[]).unwrap().each[0].is_ok());
    });
    assert_eq!((stars(&d, "Picks/a.jpg"), stars(&t, "Picks/b.jpg"), a.join("Trip/b.jpg").exists()), (5, 5, false));
    // Kept open: once for the batch, not once for every file, and nothing changes.
    let held = [hold(a.join("Trip/c.jpg")), hold(a.join("Picks/a.jpg"))];
    let started = Instant::now();
    let out = rename_batch(&d, Kind::Trash, false, &[to_trash(&d, "Trip/c.jpg"), to_trash(&d, "Picks/a.jpg")], &place::rename_new).unwrap();
    assert!(out.iter().all(|r| r.as_ref().is_err_and(place::in_use)));
    assert!(started.elapsed() < IN_USE * 2);
    drop(held);
    assert_eq!((stars(&d, "Trip/c.jpg"), stars(&d, "Picks/a.jpg"), d.db.list_trash().len(), idle(&d)), (5, 5, 0, true));
}

/// The page saves on its own connection while a job moves files on another. One
/// waits for the other; "database is locked" is for a program that never lets go.
#[test]
fn the_page_saves_while_files_move() {
    let a = scratch("saves");
    let (d, page) = (open(&a), open(&a));
    for i in 0..10 {
        put(&a, &format!("Trip/{i}.jpg"), "x");
        d.db.set_rating(&format!("Trip/{i}.jpg"), 5).unwrap();
    }
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            for i in 0.. {
                page.db.set_rating_many(&[format!("Other/{}.jpg", i % 50)], i % 5).unwrap();
                if done.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
            }
        });
        let went: Vec<String> = (0..60)
            .flat_map(|_| {
                let there: Vec<Item> = (0..10).map(|i| to_trash(&d, &format!("Trip/{i}.jpg"))).collect();
                let gone = rename_batch(&d, Kind::Trash, false, &there, &place::rename_new);
                let back: Vec<Item> = (0..10).map(|i| Item { src: d.recycle.join(format!("{i}.jpg")), key: format!("{i}.jpg"), dir: d.real.join("Trip"), dir_key: "Trip".into(), name: format!("{i}.jpg") }).collect();
                [gone.err(), rename_batch(&d, Kind::Back, true, &back, &place::rename_new).err()]
            })
            .flatten()
            .collect();
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(went, Vec::<String>::new());
    });
    assert!((0..10).all(|i| stars(&d, &format!("Trip/{i}.jpg")) == 5));
}

/// Closing asks for the lock twice. The second time used to wait for the first, in
/// vain and for 20 seconds.
#[test]
fn closing_waits_once() {
    static LOCK: Mutex<()> = Mutex::new(());
    static KEPT: Mutex<bool> = Mutex::new(false);
    let batch = LOCK.lock();
    assert!(!keep(&LOCK, &KEPT, Duration::from_millis(30)), "one is under way");
    drop(batch);
    let t = std::time::Instant::now();
    assert!(keep(&LOCK, &KEPT, Duration::from_secs(20)) && keep(&LOCK, &KEPT, Duration::from_secs(20)));
    assert!(t.elapsed() < Duration::from_secs(5));
    assert!(LOCK.try_lock().is_none(), "and no other batch begins");
}

/// Another card in the slot since the job began.
#[cfg(windows)]
#[test]
fn another_card_stops_the_job() {
    let t = scratch("card");
    put(&t, "Trip/a.jpg", "a");
    let mut d = open(&t);
    d.number = Some("00000001".into());
    if crate::drives::number(&d.root).is_none() {
        return; // this drive has no number: then nothing can be said
    }
    let why = rename_batch(&d, Kind::Move, false, &[item(&d, "Trip/a.jpg", "Picks")], &place::rename_new).unwrap_err();
    assert!(why.contains("another card"), "{why}");
    assert!(read(&t, "Trip/a.jpg").is_some());
    d.number = None;
    assert!(rename_batch(&d, Kind::Move, false, &[item(&d, "Trip/a.jpg", "Picks")], &place::rename_new).is_ok());
}
