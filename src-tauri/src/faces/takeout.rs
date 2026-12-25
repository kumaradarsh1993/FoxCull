//! Names Google Photos already gave: a Google Takeout keeps them in a small JSON
//! beside each photo (`"people": [{"name": …}]`: names only, not which face).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub path: PathBuf,
    pub name: String,
    pub size: i64,
    pub people: Vec<String>,
    /// Seconds since 1970, 0 when unknown.
    pub taken: i64,
}

#[derive(Deserialize)]
struct Who {
    #[serde(default)]
    name: String,
}
#[derive(Deserialize)]
struct Taken {
    #[serde(default)]
    timestamp: String,
}
#[derive(Deserialize)]
struct Sidecar {
    #[serde(default)]
    people: Vec<Who>,
    #[serde(rename = "photoTakenTime")]
    taken: Option<Taken>,
}

/// The photo a sidecar belongs to. Takeout names it after the photo, adds
/// `.supplemental-metadata`, cuts the whole to 46 letters, and for the second
/// photo of a name moves the number: `IMG_1(2).jpg` has
/// `IMG_1.jpg.supplemental-metadata(2).json`.
pub fn photo_of<'a>(json: &str, files: &HashMap<String, &'a str>) -> Option<&'a str> {
    let stem = json.strip_suffix(".json").or_else(|| json.strip_suffix(".JSON"))?;
    let (stem, number) = match stem.strip_suffix(')').and_then(|s| s.rsplit_once('(')) {
        Some((s, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => (s, Some(n)),
        _ => (stem, None),
    };
    // Whatever is left of ".supplemental-metadata" at the end.
    let tail = ".supplemental-metadata";
    let mut names = vec![stem.to_string()];
    for n in (1..=tail.len()).rev() {
        if let Some(s) = stem.strip_suffix(&tail[..n]) {
            names.push(s.to_string());
            break;
        }
    }
    for name in names.iter().rev() {
        let full = match (number, name.rsplit_once('.')) {
            (Some(n), Some((a, ext))) => format!("{a}({n}).{ext}"),
            (Some(n), None) => format!("{name}({n})"),
            _ => name.clone(),
        };
        if let Some(f) = files.get(&full.to_lowercase()) {
            return Some(f);
        }
    }
    // A long name was cut before its ending: take it if only one file fits.
    if stem.chars().count() >= 40 && number.is_none() {
        let start = stem.to_lowercase();
        let mut fit = files.iter().filter(|(k, _)| k.starts_with(&start)).map(|(_, f)| *f);
        if let (Some(f), None) = (fit.next(), fit.next()) {
            return Some(f);
        }
    }
    None
}

/// Every photo and video under `dir` that has names. `tick` gets the number of
/// sidecars read so far and returns false to stop.
pub fn read(dir: &Path, tick: &mut dyn FnMut(usize) -> bool) -> Vec<Named> {
    let mut out = Vec::new();
    let mut count = 0usize;
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let (mut json, mut media): (Vec<String>, Vec<(String, u64)>) = Default::default();
        for e in rd.flatten() {
            let Ok(t) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().to_string();
            if t.is_dir() {
                todo.push(e.path());
            } else if name.to_lowercase().ends_with(".json") {
                json.push(name);
            } else {
                // The listing has the size already; asking the file would open it.
                media.push((name, e.metadata().map_or(0, |m| m.len())));
            }
        }
        let files: HashMap<String, &str> = media.iter().map(|(n, _)| (n.to_lowercase(), n.as_str())).collect();
        let sizes: HashMap<&str, u64> = media.iter().map(|(n, s)| (n.as_str(), *s)).collect();
        for j in json {
            count += 1;
            if count % 50 == 0 && !tick(count) {
                return out;
            }
            let Some(photo) = photo_of(&j, &files) else { continue };
            let Some(s) = std::fs::read(long_path(&d.join(&j))).ok().and_then(|b| serde_json::from_slice::<Sidecar>(&b).ok()) else {
                continue;
            };
            let mut people: Vec<String> = Vec::new();
            for w in s.people {
                let n = w.name.trim().to_string();
                if !n.is_empty() && !people.contains(&n) {
                    people.push(n);
                }
            }
            if people.is_empty() {
                continue;
            }
            out.push(Named {
                path: d.join(photo),
                name: photo.to_string(),
                size: sizes.get(photo).copied().unwrap_or(0) as i64,
                people,
                taken: s.taken.and_then(|t| t.timestamp.parse().ok()).unwrap_or(0),
            });
        }
    }
    out
}

/// Windows refuses paths over 260 characters unless they are written this way.
pub fn long_path(p: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = p.to_string_lossy();
        if s.len() >= 250 && !s.starts_with(r"\\") {
            return PathBuf::from(format!(r"\\?\{}", s.replace('/', "\\")));
        }
    }
    p.to_path_buf()
}

/// Which photos to learn from. A photo with a single name says whose face it is,
/// if there is one face in it. `each` a person is plenty, spread over the years
/// so that no year is crowded out. People with hardly any such photo also get
/// some of those with several names (`1`), where the others are recognised first.
pub fn choose(all: &[Named], each: usize) -> (Vec<Named>, Vec<Named>) {
    let mut seen = std::collections::HashSet::new();
    let photos: Vec<&Named> = all
        .iter()
        .filter(|n| matches!(crate::media::classify(&n.path), crate::media::Kind::Image | crate::media::Kind::Raw))
        .filter(|n| seen.insert((n.name.to_lowercase(), n.size)))
        .collect();
    let mut by: HashMap<&str, HashMap<i64, Vec<&Named>>> = HashMap::new();
    for n in photos.iter().filter(|n| n.people.len() == 1) {
        by.entry(&n.people[0]).or_default().entry(n.taken / 31_557_600).or_default().push(n);
    }
    let mut single = Vec::new();
    let mut have: HashMap<&str, usize> = HashMap::new();
    let mut who: Vec<_> = by.into_iter().collect();
    who.sort_by_key(|(p, _)| *p);
    for (p, years) in who {
        let mut years: Vec<Vec<&Named>> = years
            .into_values()
            .map(|mut v| {
                // Spread over the year too: a step through it, not its first days.
                v.sort_by(|a, b| (a.taken, &a.name).cmp(&(b.taken, &b.name)));
                let n = v.len();
                let step = (1..).find(|s| gcd(*s, n) == 1 && *s * 3 >= n).unwrap_or(1);
                (0..n).map(|i| v[i * step % n]).collect()
            })
            .collect();
        years.sort_by_key(|v| v[0].taken);
        let mut took = 0;
        for round in 0.. {
            let before = took;
            for y in &years {
                if took < each && round < y.len() {
                    single.push(y[round].clone());
                    took += 1;
                }
            }
            if took == before {
                break;
            }
        }
        have.insert(p, took);
    }
    let few = |p: &str| have.get(p).copied().unwrap_or(0) < 25;
    let mut some: HashMap<&str, usize> = HashMap::new();
    let mut several = Vec::new();
    for n in photos.iter().filter(|n| n.people.len() > 1 && n.people.len() <= 6) {
        if n.people.iter().any(|p| few(p) && *some.get(p.as_str()).unwrap_or(&0) < 40) {
            for p in &n.people {
                *some.entry(p).or_default() += 1;
            }
            several.push((*n).clone());
        }
    }
    (single, several)
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// Inside an unpacked Takeout's photos (`…/Takeout/Google Photos/…`; the second
/// folder's name depends on the language).
pub fn inside(rel: &str) -> bool {
    let mut parts = rel.split('/');
    parts.any(|p| p.eq_ignore_ascii_case("Takeout")) && parts.next().is_some_and(|p| p.to_lowercase().starts_with("google"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(json: &str, files: &[&str]) -> Option<String> {
        let m: HashMap<String, &str> = files.iter().map(|f| (f.to_lowercase(), *f)).collect();
        photo_of(json, &m).map(str::to_string)
    }

    #[test]
    fn a_sidecar_finds_its_photo() {
        let f = ["IMG_1.jpg", "IMG_1(2).jpg", "VID_2.mp4", "note"];
        assert_eq!(find("IMG_1.jpg.supplemental-metadata.json", &f).unwrap(), "IMG_1.jpg");
        assert_eq!(find("IMG_1.jpg.supplemental-metadata(2).json", &f).unwrap(), "IMG_1(2).jpg");
        assert_eq!(find("IMG_1.jpg.json", &f).unwrap(), "IMG_1.jpg");
        assert_eq!(find("IMG_1.jpg(2).json", &f).unwrap(), "IMG_1(2).jpg");
        assert_eq!(find("vid_2.MP4.suppl.json", &f).unwrap(), "VID_2.mp4");
        assert_eq!(find("metadata.json", &f), None);
        // The (2) belongs to the photo's own name here.
        assert_eq!(find("IMG_1(2).jpg.supplemental-metadata.json", &f).unwrap(), "IMG_1(2).jpg");
        let long = "Screenshot_20210305-101112_SomeVeryLongApplicationName.jpg";
        assert_eq!(find("Screenshot_20210305-101112_SomeVeryLongApplica.json", &[long]).unwrap(), long);
    }

    #[test]
    fn a_folder_is_read_with_its_names() {
        let d = std::env::temp_dir().join(format!("foxcull-takeout-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Photos from 2020")).unwrap();
        let p = d.join("Photos from 2020");
        std::fs::write(p.join("a.jpg"), b"12345").unwrap();
        std::fs::write(p.join("b.jpg"), b"1").unwrap();
        std::fs::write(p.join("a.jpg.supplemental-metadata.json"), br#"{"title":"a.jpg","photoTakenTime":{"timestamp":"1600000000"},"people":[{"name":"P1"},{"name":" P2 "},{"name":"P1"}]}"#).unwrap();
        std::fs::write(p.join("b.jpg.supplemental-metadata.json"), br#"{"title":"b.jpg"}"#).unwrap();
        std::fs::write(p.join("broken.json"), b"{").unwrap();
        let v = read(&d, &mut |_| true);
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].name.as_str(), v[0].size, v[0].taken), ("a.jpg", 5, 1_600_000_000));
        assert_eq!(v[0].people, ["P1", "P2"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn teachers_are_spread_over_the_years() {
        let year = 31_557_600;
        let n = |i: i64, y: i64, who: &[&str]| Named {
            path: format!("{y}/{i}.jpg").into(),
            name: format!("{i}.jpg"),
            size: y * 1000 + i,
            people: who.iter().map(|s| s.to_string()).collect(),
            taken: y * year + i * 1000,
        };
        let mut all: Vec<Named> = (0..500).map(|i| n(i, 50, &["P1"])).collect();
        all.extend((0..5).map(|i| n(i, 36, &["P1"])));
        all.extend((0..60).map(|i| n(i, 51, &["P1", "P2"])));
        all.push(Named { path: "x/v.mp4".into(), ..n(900, 50, &["P2"]) });
        all.push(all[0].clone());
        let (one, more) = choose(&all, 100);
        assert_eq!(one.len(), 100);
        assert_eq!(one.iter().filter(|n| n.taken < 40 * year).count(), 5, "the early ones are all there");
        assert_eq!(more.len(), 40, "P2 has no photo alone, so 40 with others");
    }
}
