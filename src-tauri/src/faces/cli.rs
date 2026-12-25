//! The same run without a window, for a night over a whole drive that must not
//! be written to: the database goes wherever `--db` says.
//!
//! `cargo run --example faces_index -- --root P:\ --in "Photos" --db D:\x\faces.sqlite --models D:\x\models`

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use parking_lot::Mutex;

use super::engine::{Device, Engine, MODEL_ID};
use super::job::{self, End, Host, Progress};
use super::presence::{Beside, Watch, Why};
use super::store::Store;

const HELP: &str = "faces_index --root <drive> --db <file> --models <folder> [--in <folder>]... [--takeout <folder>]
  --fetch         download the networks into --models if they are not there
  --only <file>   a list of files (one path from the root a line) instead of whole folders
  --limit <n>     stop after about n files
  --readers <n>   threads reading photos (2)
  --cpu           don't use the graphics card
  --eager         don't stand aside for games or a laptop's battery
  --rethink       only work out again who is who, from what is known
Nothing is written to the drive. A file called <db>.stop ends the run cleanly.";

struct Console {
    watch: Mutex<Watch>,
    eager: bool,
    readers: usize,
    stop_file: PathBuf,
    limit: Option<i64>,
    done_before: i64,
    over: AtomicBool,
    /// When a line was last written, why it waited then, and files done by then.
    said: Mutex<(Instant, Option<Why>, i64)>,
}

impl Host for Console {
    fn stop(&self) -> bool {
        self.over.load(Ordering::Relaxed) || self.stop_file.exists()
    }
    fn hold(&self) -> Option<Why> {
        if self.eager {
            None
        } else {
            self.watch.lock().hold(false)
        }
    }
    fn first(&self) -> String {
        String::new()
    }
    fn readers(&self) -> usize {
        self.readers
    }
    fn gentle(&self) -> bool {
        !self.eager
    }
    fn report(&self, p: &Progress) {
        let c = &p.counts;
        if self.limit.is_some_and(|l| c.done + c.failed - self.done_before >= l) {
            self.over.store(true, Ordering::Relaxed);
        }
        let mut said = self.said.lock();
        if said.0.elapsed().as_secs() < 60 && said.1 == p.held {
            return;
        }
        let per_minute = (c.done + c.failed - said.2) as f64 / said.0.elapsed().as_secs_f64().max(1.0) * 60.0;
        *said = (Instant::now(), p.held, c.done + c.failed);
        let left = p.left_s.map_or("?".into(), |s| format!("{:.1} h", s / 3600.0));
        println!(
            "{} {} of {} files, {per_minute:.0} a minute, {} photos and {} videos to go, {} faces ({} named), {} failed, left {left}{}",
            clock(),
            c.done,
            c.files,
            c.photos_left,
            c.videos_left,
            c.faces,
            c.named,
            c.failed,
            p.held.map_or(String::new(), |w| format!(", waiting: {w:?} (other programs use {:.0}% of the card)", self.watch.lock().graphics_now()))
        );
    }
}

pub fn main() -> i32 {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    let mut a = args.into_iter();
    let (mut root, mut db, mut dir, mut takeout, mut only) = (None, None, None, None, None);
    let mut folders: Vec<PathBuf> = Vec::new();
    let (mut fetch, mut cpu, mut eager, mut rethink, mut limit, mut readers) = (false, false, false, false, None, 2);
    while let Some(k) = a.next() {
        let mut v = || a.next().ok_or(format!("{k} needs a value\n{HELP}"));
        match k.as_str() {
            "--root" => root = Some(PathBuf::from(v()?)),
            "--db" => db = Some(PathBuf::from(v()?)),
            "--models" => dir = Some(PathBuf::from(v()?)),
            "--in" => folders.push(PathBuf::from(v()?)),
            "--takeout" => takeout = Some(PathBuf::from(v()?)),
            "--only" => only = Some(PathBuf::from(v()?)),
            "--limit" => limit = Some(v()?.parse::<i64>().map_err(|e| e.to_string())?),
            "--readers" => readers = v()?.parse::<usize>().map_err(|e| e.to_string())?,
            "--fetch" => fetch = true,
            "--cpu" => cpu = true,
            "--eager" => eager = true,
            "--rethink" => rethink = true,
            _ => return Err(HELP.into()),
        }
    }
    let (Some(root), Some(db), Some(dir)) = (root, db, dir) else { return Err(HELP.into()) };
    if db.starts_with(&root) {
        return Err("--db is on the drive that is to be left alone".into());
    }
    if fetch && !super::models::all_present(&dir) {
        println!("downloading {} MB", super::models::missing_bytes(&dir) / 1_000_000);
        tauri::async_runtime::block_on(super::models::fetch(&dir, &|_| true))?;
    }
    let store = Store::open(&db).map_err(|e| format!("{}: {e}", db.display()))?;
    if rethink {
        let t = Instant::now();
        let r = super::naming::everything(&store)?;
        println!("{r:?} in {:.1} s", t.elapsed().as_secs_f32());
        return Ok(());
    }
    let t = Instant::now();
    let mut engine = Engine::open(&dir, if cpu { Device::Cpu } else { Device::Gpu }, 4)?;
    println!("networks open on the {} in {:.1} s {}", engine.device.as_str(), t.elapsed().as_secs_f32(), engine.fallback.clone().unwrap_or_default());
    let ffmpeg = crate::video::ffmpeg_path();
    if ffmpeg.is_none() {
        println!("no ffmpeg beside this program: videos and HEIC will fail");
    }
    let mut host = Console {
        watch: Mutex::new(Watch::new()),
        eager,
        readers,
        stop_file: db.with_extension("stop"),
        limit: None,
        done_before: 0,
        over: AtomicBool::new(false),
        said: Mutex::new((Instant::now(), None, 0)),
    };
    host.watch.lock().beside = Beside::Everything;

    if host.stop() {
        return Err(format!("{} is there: delete it to start", host.stop_file.display()));
    }
    let learned = store.meta("learned").is_some();
    if learned {
        println!("names were learned before: the Takeout is not read again");
    }
    if let Some(t) = takeout.as_ref().filter(|_| !learned) {
        let at = Instant::now();
        let mut last = Instant::now();
        let l = super::learn::takeout(&store, &mut engine, ffmpeg.as_deref(), t, &host, &mut |what, n, of| {
            if last.elapsed().as_secs() >= 15 {
                last = Instant::now();
                println!("{what}: {n} of {of}");
            }
        })?;
        println!("learned from the Takeout in {:.0} s: {l:?}", at.elapsed().as_secs_f32());
        if !l.stopped {
            store.set_meta("learned", &serde_json::to_string(&l).unwrap_or_default()).map_err(|e| e.to_string())?;
        }
    }

    let at = Instant::now();
    match &only {
        Some(list) => sync_list(&store, &root, list)?,
        None => {
            for f in &folders {
                let dir = root.join(f);
                let seen = super::scan(&root, &dir, &|| host.stop()).ok_or("the scan was stopped")?;
                let under = dir.strip_prefix(&root).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                let r = store.sync(under.trim_end_matches('/'), &seen, true, MODEL_ID).map_err(|e| e.to_string())?;
                println!("{}: {} files in {:.0} s, {r:?}", f.display(), seen.len(), at.elapsed().as_secs_f32());
            }
        }
    }
    let before = store.counts().map_err(|e| e.to_string())?;
    host.limit = limit;
    host.done_before = before.done + before.failed;
    let at = Instant::now();
    host.said.lock().2 = host.done_before;
    let here = |f: &PathBuf| root.join(f).is_dir();
    let end = loop {
        let r = job::run(&store, &mut engine, &root, ffmpeg.as_deref(), &host);
        let there = root.is_dir() && folders.iter().all(here);
        match r {
            Ok(End::DriveGone) => {}
            Ok(end) => break end,
            Err(_) if !there => {}
            Err(e) => return Err(e),
        }
        println!("{} the drive is not there: waiting for it", clock());
        while !(root.is_dir() && folders.iter().all(here)) {
            if host.stop() {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
        println!("{} the drive is back", clock());
    };
    let c = store.counts().map_err(|e| e.to_string())?;
    println!("{end:?} after {:.0} s: {} files, {c:?}", at.elapsed().as_secs_f32(), c.done - before.done);
    for (why, n, one) in store.failures().map_err(|e| e.to_string())? {
        println!("  failed {n} x {why} (such as {one})");
    }
    Ok(())
}

/// Time of day, in UTC: enough to see that it is alive.
fn clock() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("{:02}:{:02} UTC", s / 3600 % 24, s / 60 % 60)
}

fn sync_list(store: &Store, root: &Path, list: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(list).map_err(|e| format!("{}: {e}", list.display()))?;
    let mut seen = Vec::new();
    for rel in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let p = root.join(rel);
        let Ok(m) = std::fs::metadata(super::takeout::long_path(&p)) else {
            println!("not there: {rel}");
            continue;
        };
        let mtime = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
        let video = matches!(crate::media::classify(&p), crate::media::Kind::Video);
        seen.push(super::store::Seen { rel: rel.replace('\\', "/"), size: m.len() as i64, mtime, video });
    }
    let r = store.sync("", &seen, false, MODEL_ID).map_err(|e| e.to_string())?;
    println!("{} files listed, {r:?}", seen.len());
    Ok(())
}
