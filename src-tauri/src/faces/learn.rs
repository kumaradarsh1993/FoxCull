//! Learning from a Google Takeout: whose face is whose, from photos Google
//! Photos already named.
//!
//! Those photos are only read. What stays is a few hundred numbers per face, and
//! a list "this file has these people in it", which later makes the same names
//! easier to give to the same files anywhere on the drive.

use std::collections::HashMap;
use std::path::Path;

use super::assign::{self, Unknown, Verdict};
use super::engine::{Engine, MODEL_ID};
use super::job::Host;
use super::store::{NewFace, Store};
use super::takeout::{self, Named};
use super::{look, naming, source};

/// Photos looked at per person: more changed nothing in the tests.
const EACH: usize = 160;

#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Learned {
    /// Files with names in the Takeout.
    pub named_files: usize,
    pub people: usize,
    /// Faces learned from.
    pub teachers: usize,
    pub stopped: bool,
}

/// `tell` gets (what is going on, done, of how many).
pub fn takeout(
    store: &Store,
    engine: &mut Engine,
    ffmpeg: Option<&Path>,
    dir: &Path,
    host: &dyn Host,
    tell: &mut dyn FnMut(&str, u64, u64),
) -> Result<Learned, String> {
    let sql = |e: rusqlite::Error| format!("faces database: {e}");
    let all = takeout::read(dir, &mut |n| {
        tell("Reading names", n as u64, 0);
        !host.stop()
    });
    let mut out = Learned { named_files: all.len(), ..Default::default() };
    if host.stop() {
        out.stopped = true;
        return Ok(out);
    }
    store
        .set_listed(&all.iter().map(|n| (n.name.clone(), n.size, n.people.clone())).collect::<Vec<_>>())
        .map_err(sql)?;
    let mut id: HashMap<&str, i64> = HashMap::new();
    for n in &all {
        for p in &n.people {
            if !id.contains_key(p.as_str()) {
                id.insert(p, store.person_named(p).map_err(sql)?);
            }
        }
    }
    out.people = id.len();

    let (single, several) = takeout::choose(&all, EACH);
    let total = (single.len() + several.len()) as u64;
    let src = |n: &Named| format!("{}|{}", n.name.to_lowercase(), n.size);
    let todo = |list: Vec<Named>| -> Result<Vec<Named>, String> {
        let mut left = Vec::new();
        for n in list {
            if !store.looked_for_teacher(&src(&n), MODEL_ID).map_err(sql)? {
                left.push(n);
            }
        }
        Ok(left)
    };
    let mut done = 0;
    // One name, one face: that is whose it is.
    let single = todo(single)?;
    done += total - single.len() as u64 - several.len() as u64;
    each_photo(engine, ffmpeg, &single, host, &mut |n, faces| {
        done += 1;
        tell("Learning faces", done, total);
        let teacher = match &faces[..] {
            [f] => Some((id[n.people[0].as_str()], f)),
            _ => None,
        };
        store.add_teachers(&src(n), MODEL_ID, teacher.as_slice()).map_err(sql)
    })?;
    // Several names: find the ones known by now, and what is left over is known too.
    let several = todo(several)?;
    if !several.is_empty() && !host.stop() {
        let g = naming::gallery(store)?.0;
        each_photo(engine, ffmpeg, &several, host, &mut |n, faces| {
            done += 1;
            tell("Learning faces", done, total);
            let names: Vec<i64> = n.people.iter().map(|p| id[p.as_str()]).collect();
            let listed: Vec<usize> = (0..g.people.len()).filter(|p| names.contains(&g.people[*p].id)).collect();
            let unknown: Vec<Unknown> = faces
                .iter()
                .map(|f| Unknown { scores: g.compare(&f.vector), quality: f.quality, ..Default::default() })
                .collect();
            let mut found: Vec<(i64, &NewFace)> = Vec::new();
            let mut open: Vec<&NewFace> = Vec::new();
            for (f, v) in faces.iter().zip(assign::settle(&unknown, &listed, |_, _| true)) {
                match v {
                    Verdict::Named(p, _) if listed.contains(&p) => found.push((g.people[p].id, f)),
                    Verdict::Named(..) => {}
                    _ => open.push(f),
                }
            }
            let missing: Vec<i64> = names.iter().copied().filter(|p| !found.iter().any(|f| f.0 == *p)).collect();
            if let ([p], [f]) = (&missing[..], &open[..]) {
                found.push((*p, f));
            }
            store.add_teachers(&src(n), MODEL_ID, &found).map_err(sql)
        })?;
    }
    out.stopped = host.stop();
    out.teachers = store.counts().map_err(sql)?.teachers as usize;
    store.taught_something().map_err(sql)?;
    naming::everything(store)?;
    Ok(out)
}

/// Read and look at each photo, two being read while one is looked at.
fn each_photo(
    engine: &mut Engine,
    ffmpeg: Option<&Path>,
    list: &[Named],
    host: &dyn Host,
    each: &mut dyn FnMut(&Named, Vec<NewFace>) -> Result<(), String>,
) -> Result<(), String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let size = engine.photo_size();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        let (tx, rx) = std::sync::mpsc::sync_channel(2);
        for _ in 0..host.readers().max(1) {
            let (tx, next) = (tx.clone(), &next);
            s.spawn(move || {
                if host.gentle() {
                    super::presence::step_back();
                }
                while let Some(n) = list.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if host.stop() || tx.send((n, source::photo(ffmpeg, &n.path, size))).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        let mut run = || {
            for (n, pic) in rx.iter() {
                while host.hold().is_some() && !host.stop() {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
                if host.stop() {
                    break;
                }
                // A photo that can't be read teaches nothing, that's all.
                let faces = match pic {
                    Ok(p) => look::photo(engine, &p)?,
                    Err(_) => Vec::new(),
                };
                each(n, faces)?;
            }
            Ok(())
        };
        let r = run();
        next.store(usize::MAX / 2, Ordering::Relaxed);
        while rx.recv().is_ok() {}
        r
    })
}
