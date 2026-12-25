//! Faces: who is in each photo and video, worked out on this computer only.
//! Design, numbers and rules: `docs/design/faces.md`.
//!
//! `models` fetches the networks, `engine` runs them, `source` reads pictures,
//! `look` finds the faces in one of them, `assign` decides who they are, `store`
//! keeps it all in `_FoxCull/faces.sqlite`, `job` goes through a whole drive and
//! `presence` tells it when to stand aside. `learn` takes over the names Google
//! Photos gave.

mod assign;
pub mod cli;
pub mod cmds;
mod engine;
mod geom;
mod job;
mod learn;
mod look;
mod models;
mod naming;
mod presence;
mod source;
mod store;
mod takeout;

use std::path::{Path, PathBuf};

/// Every photo and video under `dir`, as the store wants them (paths from
/// `root`). `None` when it was stopped or the drive went away half-way.
fn scan(root: &Path, dir: &Path, stop: &dyn Fn() -> bool) -> Option<Vec<store::Seen>> {
    let mut found: Vec<(PathBuf, i64, u64)> = Vec::new();
    crate::commands::collect_cancellable(dir, true, &mut found, &|_| stop());
    if stop() || !root.is_dir() {
        return None;
    }
    Some(
        found
            .into_iter()
            .filter_map(|(p, mtime, size)| {
                let rel = p.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
                let video = matches!(crate::media::classify(&p), crate::media::Kind::Video);
                Some(store::Seen { rel, size: size as i64, mtime, video })
            })
            .collect(),
    )
}
