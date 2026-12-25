//! Several folders open as one: which to walk, and the one catalog query that
//! covers them all.

use std::path::{Path, PathBuf};

fn key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_string();
    // Windows and macOS drives don't tell capitals apart; Linux ones do.
    if cfg!(target_os = "linux") { s } else { s.to_lowercase() }
}

/// The folders to walk: each once, and with subfolders included none that sits
/// inside another, so no file is met twice.
pub fn to_walk(dirs: &[PathBuf], recursive: bool) -> Vec<PathBuf> {
    let keys: Vec<String> = dirs.iter().map(|d| key(d)).collect();
    let mut out = Vec::new();
    for (i, d) in dirs.iter().enumerate() {
        let again = keys[..i].contains(&keys[i]);
        let inside = recursive && keys.iter().any(|k| keys[i].len() > k.len() && keys[i].starts_with(k.as_str()) && keys[i].as_bytes()[k.len()] == b'/');
        if !again && !inside {
            out.push(d.clone());
        }
    }
    out
}

/// The deepest folder that holds all of `rels` (catalog paths; "" = the drive).
pub fn common(rels: &[String]) -> String {
    let Some(first) = rels.first() else { return String::new() };
    let mut parts: Vec<&str> = first.split('/').filter(|p| !p.is_empty()).collect();
    for r in &rels[1..] {
        let other: Vec<&str> = r.split('/').filter(|p| !p.is_empty()).collect();
        let same = parts.iter().zip(&other).take_while(|(a, b)| a == b).count();
        parts.truncate(same);
    }
    parts.join("/")
}

/// Is the catalog path `rel` shown when these folders are open?
pub fn shows(rels: &[String], rel: &str, recursive: bool) -> bool {
    let parent = rel.rsplit_once('/').map_or("", |x| x.0);
    rels.iter().any(|d| {
        parent.eq_ignore_ascii_case(d)
            || (recursive && (d.is_empty() || (parent.len() > d.len() && parent.as_bytes()[d.len()] == b'/' && parent.is_char_boundary(d.len()) && parent[..d.len()].eq_ignore_ascii_case(d))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(dirs: &[&str], recursive: bool) -> Vec<String> {
        let d: Vec<PathBuf> = dirs.iter().map(PathBuf::from).collect();
        to_walk(&d, recursive).iter().map(|p| p.to_string_lossy().to_string()).collect()
    }
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn a_folder_and_its_parent_are_walked_once() {
        assert_eq!(walk(&["P/2023/a", "P/2023", "P/2024"], true), ["P/2023", "P/2024"]);
        // Without subfolders the parent doesn't show what's in the child.
        assert_eq!(walk(&["P/2023/a", "P/2023", "P/2023/"], false), ["P/2023/a", "P/2023"]);
        // A name that only starts the same is another folder.
        assert_eq!(walk(&["P/2023", "P/2023 trip"], true), ["P/2023", "P/2023 trip"]);
        assert_eq!(walk(&["W:\\", "W:\\Pics"], true), ["W:\\"]);
    }

    #[test]
    fn one_query_covers_them() {
        assert_eq!(common(&s(&["Pics/2023/S23", "Pics/2023/Takeout"])), "Pics/2023");
        assert_eq!(common(&s(&["Pics/2023", "Pics/2023 trip"])), "Pics");
        assert_eq!(common(&s(&["Pics/2023", "Other"])), "");
        assert_eq!(common(&s(&["Pics/2023"])), "Pics/2023");
        assert_eq!(common(&[]), "");
    }

    #[test]
    fn missing_files_show_in_their_folders_only() {
        let open = s(&["Pics/2023/S23", "Pics/2024"]);
        assert!(shows(&open, "Pics/2024/a.jpg", false));
        assert!(!shows(&open, "Pics/2024/x/a.jpg", false));
        assert!(shows(&open, "Pics/2024/x/a.jpg", true));
        assert!(!shows(&open, "Pics/2024 b/a.jpg", true));
        assert!(!shows(&open, "Pics/2023/Takeout/a.jpg", true));
        assert!(shows(&s(&[""]), "a/b.jpg", true));
        assert!(!shows(&s(&[""]), "a/b.jpg", false));
        assert!(shows(&s(&[""]), "b.jpg", false));
    }
}
