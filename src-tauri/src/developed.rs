//! Which photos have been developed, for the places that make pictures of files.
//!
//! The catalog is where the settings live; this is a copy in memory, so that a
//! thumbnail of an untouched photo (nearly all of them) costs one look at a map
//! and never a query. It follows the open library: the catalog refills it when it
//! is opened, and after every change to its `develops` table.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use parking_lot::RwLock;

use crate::develop::Develop;

#[derive(Default)]
struct Known {
    root: Option<PathBuf>,
    by_rel: HashMap<String, Arc<Develop>>,
}
static KNOWN: LazyLock<RwLock<Known>> = LazyLock::new(Default::default);

/// The library's root folder: what the catalog's paths are relative to.
pub fn set_root(root: &Path) {
    KNOWN.write().root = Some(root.to_path_buf());
}

pub fn set_all(rows: HashMap<String, Arc<Develop>>) {
    KNOWN.write().by_rel = rows;
}

/// Settings that were just saved in the open library; `None` = taken away. Only
/// these: reading all of them again after every save took longer the more photos
/// had any.
pub fn changed(rows: Vec<(String, Option<Arc<Develop>>)>) {
    KNOWN.write().put(rows);
}

/// The same from a job that saves with a connection of its own. Its drive may not be
/// the open one any more, where the same path is another photo.
pub fn changed_on(root: &Path, rows: Vec<(String, Option<Arc<Develop>>)>) {
    let mut known = KNOWN.write();
    if known.root.as_deref() == Some(root) {
        known.put(rows);
    }
}

impl Known {
    fn put(&mut self, rows: Vec<(String, Option<Arc<Develop>>)>) {
        for (rel, d) in rows {
            match d.filter(|d| !d.is_neutral()) {
                Some(d) => self.by_rel.insert(rel, d),
                None => self.by_rel.remove(&rel),
            };
        }
    }
}

/// The settings of the photo at `path`, if it has any.
pub fn of(path: &Path) -> Option<Arc<Develop>> {
    let known = KNOWN.read();
    if known.by_rel.is_empty() {
        return None;
    }
    known.by_rel.get(&rel(known.root.as_deref()?, path)?).cloned()
}

fn rel(root: &Path, path: &Path) -> Option<String> {
    // Some callers pass Windows' long form (`\\?\E:\...`).
    let text = path.to_string_lossy();
    let path = Path::new(text.strip_prefix(r"\\?\").unwrap_or(&text));
    Some(path.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A save changes its own rows only, and a job never those of another drive.
    #[test]
    fn a_save_changes_its_own_rows() {
        let d = |exposure: f32| Some(Arc::new(Develop { exposure, ..Default::default() }));
        let mut k = Known { root: Some("E:".into()), by_rel: HashMap::new() };
        k.put(vec![("a".into(), d(1.0)), ("b".into(), d(2.0)), ("c".into(), d(0.0))]);
        k.put(vec![("a".into(), None), ("b".into(), d(3.0)), ("z".into(), None)]);
        assert_eq!(k.by_rel.len(), 1);
        assert_eq!(k.by_rel["b"].exposure, 3.0);
    }

    #[test]
    fn paths_find_their_settings_in_either_form() {
        let root = if cfg!(windows) { r"E:\" } else { "/" };
        let file = if cfg!(windows) { r"E:\Trip\a.NEF" } else { "/Trip/a.NEF" };
        assert_eq!(rel(Path::new(root), Path::new(file)).as_deref(), Some("Trip/a.NEF"));
        if cfg!(windows) {
            assert_eq!(rel(Path::new(root), Path::new(r"\\?\E:\Trip\a.NEF")).as_deref(), Some("Trip/a.NEF"));
        }
    }
}
