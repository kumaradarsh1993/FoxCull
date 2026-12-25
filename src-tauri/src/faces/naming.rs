//! Between the store and `assign`: load what is known, work out who is who,
//! write it down. Run for one file as soon as it was looked at, and for
//! everything whenever there is more to go on (new names, a correction).

use std::collections::{HashMap, HashSet};

use parking_lot::Mutex;
use rayon::prelude::*;

use super::assign::{self, Found, Gallery, Teacher, Unknown, Verdict};
use super::store::{self, Known, Store};

type Res<T> = Result<T, String>;
fn sql<T>(r: rusqlite::Result<T>) -> Res<T> {
    r.map_err(|e| format!("faces database: {e}"))
}

/// Everyone with a name, from what the owner and Google Photos said. The second
/// value: teachers left out because they looked like somebody else.
pub fn gallery(s: &Store) -> Res<(Gallery, usize)> {
    let (people, things) = sql(s.teachers())?;
    let t: Vec<Teacher> =
        people.into_iter().map(|(person, v, quality, sure)| Teacher { person, v, quality, sure }).collect();
    Ok(Gallery::build(&t, things))
}

fn overlap(a: &Known, b: &Known) -> bool {
    // A photo has no spans: everybody in it is there at once.
    if a.spans.is_empty() || b.spans.is_empty() {
        return true;
    }
    a.spans.iter().any(|x| b.spans.iter().any(|y| x.0 < y.1 && y.0 < x.1))
}

type Row = (i64, Option<i64>, i64, f32, Option<(i64, f32)>);

/// Name the faces of one file. Returns what to write, and leaves out nobody:
/// a face without a name comes back as `None`.
fn one_file(g: &Gallery, faces: &[Known], listed: &[i64], not: &HashMap<i64, Vec<i64>>) -> Vec<Row> {
    let at = |id: i64| g.people.iter().position(|p| p.id == id);
    let things: Vec<bool> = faces.iter().map(|f| f.how != store::SAID && g.is_a_thing(&f.vector)).collect();
    let unknown: Vec<Unknown> = faces
        .iter()
        .zip(&things)
        .map(|(f, thing)| {
            let said = f.how == store::SAID;
            Unknown {
                // Said to be somebody without teachers (or a poster): out of the way.
                scores: if said || *thing { Vec::new() } else { g.compare(&f.vector) },
                not: not.get(&f.id).map(|v| v.iter().filter_map(|p| at(*p)).collect()).unwrap_or_default(),
                is: if said { f.person.and_then(at) } else { None },
                quality: f.quality,
            }
        })
        .collect();
    let on_list: Vec<usize> = listed.iter().filter_map(|p| at(*p)).collect();
    let v = assign::settle(&unknown, &on_list, |a, b| overlap(&faces[a], &faces[b]));
    // One face, one name from Google Photos, and they don't go together: one of
    // the two is wrong, and only the owner knows which.
    let alone = match (faces, listed, &things[..]) {
        ([_], [p], [false]) => Some(*p),
        _ => None,
    };
    faces
        .iter()
        .zip(v)
        .filter(|(f, _)| f.how != store::SAID)
        .map(|(f, v)| match v {
            Verdict::Named(p, s) if alone.is_some_and(|l| l != g.people[p].id) => {
                (f.id, None, store::NONE, 0.0, Some((g.people[p].id, s)))
            }
            Verdict::Named(p, s) => (f.id, Some(g.people[p].id), store::MATCHED, s, None),
            Verdict::Ask(p, s) => (f.id, None, store::NONE, 0.0, Some((g.people[p].id, s))),
            Verdict::Nobody => {
                let ask = alone.filter(|p| !not.get(&f.id).is_some_and(|n| n.contains(p)));
                (f.id, None, store::NONE, 0.0, ask.map(|p| (p, 0.0)))
            }
        })
        .collect()
}

/// Name the faces of files just looked at. Strangers stay ungrouped until the
/// next `everything`.
pub fn files(s: &Store, g: &Gallery, ids: &[i64]) -> Res<()> {
    let faces = sql(s.faces(Some(ids)))?;
    if faces.is_empty() {
        return Ok(());
    }
    let listed = sql(s.listed(Some(ids)))?;
    let none = HashMap::new();
    let mut rows = Vec::new();
    for f in faces.chunk_by(|a, b| a.file == b.file) {
        rows.extend(one_file(g, f, listed.get(&f[0].file).map_or(&[][..], |v| v), &none));
    }
    sql(s.decide(&rows))
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Outcome {
    pub faces: usize,
    pub named: usize,
    pub grouped: usize,
    pub groups: usize,
    /// Teachers not used: they look like somebody else.
    pub doubted: usize,
}

/// [`everything`] as background work: two threads that give way to others.
pub fn beside(s: &Store) -> Res<Outcome> {
    match rayon::ThreadPoolBuilder::new().num_threads(2).start_handler(|_| super::presence::step_back()).build() {
        Ok(pool) => pool.install(|| everything(s)),
        Err(_) => everything(s),
    }
}

/// Work everything out again: names first, then groups of strangers. What the
/// owner said stays; groups keep their numbers, so the screen doesn't jump.
pub fn everything(s: &Store) -> Res<Outcome> {
    again(s, true)
}

/// Names and questions only, for right after an answer: groups stay as they are.
pub fn names(s: &Store) -> Res<Outcome> {
    again(s, false)
}

fn again(s: &Store, strangers: bool) -> Res<Outcome> {
    // One at a time: the last to finish must be the last to have read.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let (g, doubted) = gallery(s)?;
    let faces = sql(s.faces(None))?;
    let listed = sql(s.listed(None))?;
    let not = sql(s.not_this())?;
    let by_file: Vec<&[Known]> = faces.chunk_by(|a, b| a.file == b.file).collect();
    let mut rows: Vec<Row> = by_file
        .par_iter()
        .flat_map_iter(|f| one_file(&g, f, listed.get(&f[0].file).map_or(&[][..], |v| v), &not))
        .collect();
    let mut out = Outcome { faces: faces.len(), doubted, ..Default::default() };
    out.named = rows.iter().filter(|r| r.2 == store::MATCHED).count();

    let by_id: HashMap<i64, &Known> = faces.iter().map(|f| (f.id, f)).collect();
    if !strangers {
        rows.retain(|r| r.2 != store::NONE || by_id.get(&r.0).is_none_or(|f| f.how != store::GROUPED));
        sql(s.decide(&rows))?;
        return Ok(out);
    }

    // The rest, best pictures first.
    let mut left: Vec<(usize, &Known)> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.2 == store::NONE)
        .filter_map(|(i, r)| by_id.get(&r.0).map(|f| (i, *f)))
        .filter(|(_, f)| f.quality >= 0.2 && !g.is_a_thing(&f.vector))
        .collect();
    left.sort_by(|a, b| b.1.quality.total_cmp(&a.1.quality).then(a.1.id.cmp(&b.1.id)));
    let named: HashSet<i64> = g.people.iter().map(|p| p.id).collect();
    let mut before: HashMap<i64, Vec<&Known>> = HashMap::new();
    for (_, f) in &left {
        if let Some(p) = f.person.filter(|p| f.how == store::GROUPED && !named.contains(p)) {
            before.entry(p).or_default().push(f);
        }
    }
    let mut known: Vec<(i64, assign::Vector, usize)> = before
        .iter()
        .filter(|(_, v)| v.len() >= 2)
        .map(|(id, v)| (*id, assign::average(v.iter().map(|f| &f.vector)), 1))
        .collect();
    known.sort_by_key(|k| k.0);
    let found = assign::group(&left.iter().map(|(_, f)| (&f.vector, f.quality)).collect::<Vec<_>>(), &known);
    let mut groups: HashMap<Found, Vec<usize>> = HashMap::new();
    for (i, f) in found.iter().enumerate() {
        if let Some(f) = f {
            groups.entry(*f).or_default().push(i);
        }
    }
    let mut groups: Vec<(Found, Vec<usize>)> = groups.into_iter().collect();
    groups.sort_by_key(|(_, v)| v[0]);
    for (f, members) in groups {
        // Somebody seen in one file only is a passer-by, not a group.
        let in_files: HashSet<i64> = members.iter().map(|i| left[*i].1.file).collect();
        if in_files.len() < 2 {
            continue;
        }
        let id = match f {
            Found::Known(id) => id,
            Found::New(_) => sql(s.new_group())?,
        };
        // The group's average is steadier than any of its faces: ask by that.
        let mean = assign::average(members.iter().map(|i| &left[*i].1.vector));
        let who = [Unknown { scores: g.compare(&mean), quality: 1.0, ..Default::default() }];
        let ask = match assign::settle(&who, &[], |_, _| true)[0] {
            Verdict::Named(p, s) | Verdict::Ask(p, s) => Some((g.people[p].id, s)),
            Verdict::Nobody => None,
        };
        out.groups += 1;
        out.grouped += members.len();
        for i in members {
            let (row, f) = left[i];
            let denied = |p: i64| not.get(&f.id).is_some_and(|v| v.contains(&p));
            let ask = ask.filter(|a| !denied(a.0)).or(rows[row].4);
            rows[row] = (f.id, Some(id), store::GROUPED, mean.close(&f.vector), ask);
        }
    }
    sql(s.decide(&rows))?;
    sql(s.sweep_groups())?;
    sql(s.set_meta("rethink", "0"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::assign::Vector;
    use super::super::store::{NewFace, Seen};
    use super::*;

    /// Person `who`, picture `n`: 128 numbers of which one is theirs.
    fn v(who: usize, n: usize) -> Vector {
        let mut x: Vec<f32> = (0..128).map(|i| (((i * 7919 + n * 104_729 + who * 31) % 200) as f32 / 100.0 - 1.0) * 0.09).collect();
        x[who] += 1.0;
        Vector::new(&x)
    }
    fn add(s: &Store, rel: &str, faces: &[(usize, usize)]) -> i64 {
        let size = rel.bytes().map(|b| b as i64).sum::<i64>() * 1000 + rel.len() as i64;
        s.sync("", &[Seen { rel: rel.into(), size, mtime: 1, video: false }], false, "m").unwrap();
        let id = s.pending("", 9).unwrap()[0].id;
        let f: Vec<NewFace> = faces
            .iter()
            .map(|(w, n)| NewFace { at: [0.1; 4], score: 0.9, quality: 0.8, t: None, keyed: false, spans: vec![], vector: v(*w, *n) })
            .collect();
        s.save(id, "m", &f).unwrap();
        id
    }
    fn names(s: &Store, rel: &str) -> Vec<Option<String>> {
        let mut f = s.in_file(rel).unwrap();
        f.sort_by_key(|f| f.id);
        f.into_iter().map(|f| f.name).collect()
    }

    /// The whole life of a small library: names learned from Google, strangers
    /// grouped, a group named, a mistake corrected, and nothing undone after.
    #[test]
    fn from_strangers_to_names() {
        let dir = std::env::temp_dir().join(format!("foxcull-naming-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Store::open(&dir.join("faces.sqlite")).unwrap();
        let p1 = s.person_named("P1").unwrap();
        for n in 0..5 {
            let f = NewFace { at: [0.1; 4], score: 0.9, quality: 0.8, t: None, keyed: false, spans: vec![], vector: v(1, n) };
            s.add_teachers(&format!("t{n}"), "m", &[(p1, &f)]).unwrap();
        }
        let a = add(&s, "a.jpg", &[(1, 50), (2, 51)]);
        for (i, r) in ["b.jpg", "c.jpg", "d.jpg"].iter().enumerate() {
            add(&s, r, &[(2, 60 + i)]);
        }
        add(&s, "e.jpg", &[(3, 70)]);
        let (g, _) = gallery(&s).unwrap();
        files(&s, &g, &[a]).unwrap();
        assert_eq!(names(&s, "a.jpg"), [Some("P1".into()), None], "named as soon as it was looked at");

        let r = everything(&s).unwrap();
        assert_eq!((r.faces, r.named, r.grouped, r.groups), (6, 1, 4, 1), "one group; the passer-by is none");
        let group = s.people("", 2).unwrap()[1].clone();
        assert_eq!((group.name, group.count), (None, 4));
        everything(&s).unwrap();
        assert_eq!(s.people("", 2).unwrap()[1].id, group.id, "the group keeps its number");

        s.name(group.id, "P2").unwrap();
        add(&s, "f.jpg", &[(2, 80), (1, 81)]);
        everything(&s).unwrap();
        assert_eq!(names(&s, "f.jpg"), [Some("P2".into()), Some("P1".into())], "and the name is learned");

        // Google Photos says this is P1; the face says P2. Neither is written down
        // as a fact: it becomes a question.
        let odd = add(&s, "g.jpg", &[(2, 90)]);
        let size = "g.jpg".bytes().map(|b| b as i64).sum::<i64>() * 1000 + 5;
        s.set_listed(&[("g.jpg".into(), size, vec!["P1".into()])]).unwrap();
        everything(&s).unwrap();
        assert_eq!(names(&s, "g.jpg"), [None]);
        let odd = s.faces(Some(&[odd])).unwrap()[0].id;
        let q = s.questions(9).unwrap();
        assert!(q.iter().any(|q| q.name == "P2" && q.faces == [odd]), "{q:?}");

        // "Not P1" stays said, however often it is worked out again.
        let wrong = s.in_file("a.jpg").unwrap().iter().find(|f| f.name.as_deref() == Some("P1")).unwrap().id;
        s.deny(&[wrong], p1).unwrap();
        for _ in 0..2 {
            everything(&s).unwrap();
            assert_eq!(names(&s, "a.jpg"), [None, Some("P2".into())]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
