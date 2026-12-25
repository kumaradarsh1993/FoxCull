//! The long run: every photo and clip of a drive, a few at a time, for as many
//! days as it takes. It can be stopped at any moment and goes on where it was,
//! because each file is written down as soon as it is done.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::assign::Gallery;
use super::engine::{Engine, MODEL_ID};
use super::presence::Why;
use super::source::{self, Picture};
use super::store::{Counts, Pending, Store};
use super::{look, naming};

/// What the run needs from outside: the app, or the command line.
pub trait Host: Sync {
    fn stop(&self) -> bool;
    /// A reason to wait right now.
    fn hold(&self) -> Option<Why>;
    /// The folder being looked at in FoxCull: it goes first.
    fn first(&self) -> String;
    fn report(&self, p: &Progress);
    /// Threads reading and decoding photos, and whether they step back for
    /// everything else on the computer.
    fn readers(&self) -> usize {
        2
    }
    fn gentle(&self) -> bool {
        true
    }
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub counts: Counts,
    pub held: Option<Why>,
    /// Seconds to go at the speed so far; `None` until there is one.
    pub left_s: Option<f64>,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum End {
    Done,
    Stopped,
    /// The drive was unplugged.
    DriveGone,
}

/// Seconds a photo takes, and a second's worth of video bytes: running averages,
/// for the time left.
struct Speed {
    photo: f64,
    video: f64,
    known: bool,
}

impl Speed {
    fn left(&self, c: &Counts) -> Option<f64> {
        self.known.then(|| c.photos_left as f64 * self.photo + c.video_bytes_left as f64 / self.video.max(1.0))
    }
}

/// How many files between two full rounds of "who is who", which also group the
/// strangers: more of them the more there are already, since a round takes
/// longer then. Each file is named by itself in between.
const ROUND: usize = 2000;

pub fn run(store: &Store, engine: &mut Engine, root: &Path, ffmpeg: Option<&Path>, host: &dyn Host) -> Result<End, String> {
    if host.gentle() {
        super::presence::step_back();
    }
    let mut speed = Speed { photo: 0.2, video: 60e6, known: false };
    let mut gallery = naming::gallery(store)?.0;
    let mut taught = store.meta("taught");
    let mut since_round = 0usize;
    let mut said = Instant::now();
    let mut counts = store.counts().map_err(|e| e.to_string())?;
    let end = loop {
        if host.stop() {
            break End::Stopped;
        }
        if !root.is_dir() {
            break End::DriveGone;
        }
        let batch = store.pending(&host.first(), 48).map_err(|e| e.to_string())?;
        if batch.is_empty() {
            break End::Done;
        }
        // New names or corrections since: compare with those from here on.
        let now_taught = store.meta("taught");
        if now_taught != taught {
            taught = now_taught;
            gallery = naming::gallery(store)?.0;
        }
        let photos: Vec<&Pending> = batch.iter().take_while(|p| !p.video).collect();
        let done = if photos.is_empty() {
            let v = &batch[0];
            let t = Instant::now();
            let ok = clip(store, engine, &gallery, root, ffmpeg, host, v, &mut |held| {
                host.report(&Progress { counts: counts.clone(), held, left_s: speed.left(&counts) })
            })?;
            if ok {
                let rate = v.size as f64 / t.elapsed().as_secs_f64().max(0.01);
                speed.video += (rate - speed.video) * 0.15;
            }
            1
        } else {
            let t = Instant::now();
            let mut waited = Duration::ZERO;
            let n = pictures(store, engine, &gallery, root, ffmpeg, host, &photos, &mut |held, w| {
                waited += w;
                if said.elapsed().as_millis() >= 700 || held.is_some() {
                    said = Instant::now();
                    host.report(&Progress { counts: counts.clone(), held, left_s: speed.left(&counts) });
                }
            })?;
            if n > 0 {
                let per = t.elapsed().saturating_sub(waited).as_secs_f64() / n as f64;
                speed.photo = if speed.known { speed.photo + (per - speed.photo) * 0.2 } else { per };
                speed.known = true;
            }
            n
        };
        since_round += done;
        counts = store.counts().map_err(|e| e.to_string())?;
        host.report(&Progress { counts: counts.clone(), held: None, left_s: speed.left(&counts) });
        if since_round >= ROUND.max(counts.done as usize / 5) {
            since_round = 0;
            naming::beside(store)?;
        }
    };
    // Stopped means now: the owner wants the computer, or to quit. Whoever starts
    // the next run groups the strangers.
    if end == End::Done {
        naming::beside(store)?;
    } else if since_round > 0 {
        let _ = store.set_meta("rethink", "1");
    }
    store.checkpoint();
    Ok(end)
}

/// Wait while somebody else wants the computer. False: stop.
fn wait(host: &dyn Host, mut tell: impl FnMut(Why)) -> bool {
    loop {
        if host.stop() {
            return false;
        }
        match host.hold() {
            None => return true,
            Some(w) => {
                tell(w);
                std::thread::sleep(Duration::from_millis(400));
            }
        }
    }
}

/// Photos are read and unpacked by a few threads and looked at by this one: the
/// graphics card takes one picture at a time and is much the faster of the two.
#[allow(clippy::too_many_arguments)]
fn pictures(
    store: &Store,
    engine: &mut Engine,
    gallery: &Gallery,
    root: &Path,
    ffmpeg: Option<&Path>,
    host: &dyn Host,
    batch: &[&Pending],
    tell: &mut dyn FnMut(Option<Why>, Duration),
) -> Result<usize, String> {
    let size = engine.photo_size();
    let next = AtomicUsize::new(0);
    let quit = AtomicBool::new(false);
    let mut done = 0;
    std::thread::scope(|s| -> Result<(), String> {
        let (tx, rx) = mpsc::sync_channel::<(&Pending, Result<Picture, String>)>(2);
        for _ in 0..host.readers().max(1) {
            let tx = tx.clone();
            let (next, quit) = (&next, &quit);
            s.spawn(move || {
                if host.gentle() {
                    super::presence::step_back();
                }
                while !quit.load(Ordering::Relaxed) {
                    let Some(p) = batch.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                    if tx.send((p, source::photo(ffmpeg, &root.join(&p.rel), size))).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        let mut work = || -> Result<(), String> {
            for (p, pic) in rx.iter() {
                let t = Instant::now();
                if !wait(host, |w| tell(Some(w), Duration::ZERO)) {
                    return Ok(());
                }
                tell(None, t.elapsed());
                match pic {
                    Ok(pic) => {
                        let faces = look::photo(engine, &pic)?;
                        store.save(p.id, MODEL_ID, &faces).map_err(|e| e.to_string())?;
                        naming::files(store, gallery, &[p.id])?;
                    }
                    // An unplugged drive makes every file fail: not their fault.
                    Err(_) if !root.is_dir() => return Ok(()),
                    Err(_) if gone(root, p) => store.forgotten(&[p.rel.clone()]).map_err(|e| e.to_string())?,
                    Err(e) => store.failed(p.id, &e).map_err(|e| e.to_string())?,
                }
                done += 1;
            }
            Ok(())
        };
        let r = work();
        quit.store(true, Ordering::Relaxed);
        // Readers may be waiting to hand over: take what they have.
        while rx.recv().is_ok() {}
        r
    })?;
    Ok(done)
}

/// Moved or deleted since it was listed. It comes back when it is seen again.
fn gone(root: &Path, p: &Pending) -> bool {
    matches!(std::fs::symlink_metadata(super::takeout::long_path(&root.join(&p.rel))), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// One clip. False: not finished (stopped, held for long, or it failed).
#[allow(clippy::too_many_arguments)]
fn clip(
    store: &Store,
    engine: &mut Engine,
    gallery: &Gallery,
    root: &Path,
    ffmpeg: Option<&Path>,
    host: &dyn Host,
    v: &Pending,
    tell: &mut dyn FnMut(Option<Why>),
) -> Result<bool, String> {
    let fail = |e: &str| store.failed(v.id, e).map_err(|e| e.to_string()).map(|_| false);
    let Some(ff) = ffmpeg else { return fail("videos need the bundled ffmpeg") };
    if !wait(host, |w| tell(Some(w))) {
        return Ok(false);
    }
    tell(None);
    let path: PathBuf = root.join(&v.rel);
    let duration = crate::video::mp4_duration(&path);
    // Held for a while in the middle of a clip: let go of the file, so that the
    // drive can be taken away, and start this clip again later.
    let mut go_on = || {
        let t = Instant::now();
        wait_at_most(host, Duration::from_secs(20), |w| tell(Some(w))) && t.elapsed() < Duration::from_secs(20)
    };
    match look::video(engine, ff, &path, duration, &mut go_on) {
        Ok(Some(faces)) => {
            store.save(v.id, MODEL_ID, &faces).map_err(|e| e.to_string())?;
            naming::files(store, gallery, &[v.id])?;
            Ok(true)
        }
        Ok(None) => Ok(false),
        Err(_) if !root.is_dir() => Ok(false),
        Err(_) if gone(root, v) => store.forgotten(&[v.rel.clone()]).map_err(|e| e.to_string()).map(|_| false),
        Err(e) => fail(&e),
    }
}

fn wait_at_most(host: &dyn Host, most: Duration, mut tell: impl FnMut(Why)) -> bool {
    let t = Instant::now();
    loop {
        if host.stop() {
            return false;
        }
        match host.hold() {
            None => return true,
            Some(w) => {
                tell(w);
                if t.elapsed() >= most {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(400));
            }
        }
    }
}
