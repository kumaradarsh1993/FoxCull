//! Who is who. Pure: numbers in, decisions out.
//!
//! Each named person has **teachers**: faces somebody already put a name to (the
//! owner, or Google Photos). A face is compared with a person in two ways and
//! the two are averaged: the mean of its five closest teachers, which copes with
//! a child of 2006 and the adult of 2025 having little in common, and the
//! person's average face, which a single wrong teacher can't sway.
//!
//! A name is only given when it is close enough AND clearly closer than the
//! next person: that second rule is what keeps brothers and sisters apart. In
//! one photo a name is given once. What is left is grouped by likeness.
//!
//! The thresholds were measured on a real family library; read
//! `docs/design/faces.md` before changing one. They belong to one recogniser.

use std::collections::{HashMap, HashSet};

/// Closeness needed for a name, and the lead over the next person.
pub const NAME_AT: f32 = 0.42;
pub const LEAD: f32 = 0.08;
/// From here on, worth asking about. Nothing below `NAME_AT` is ever named
/// without the owner: a missing name costs a click, a wrong one costs trust.
pub const ASK_AT: f32 = 0.28;
/// The same when Google Photos listed that name for this very file.
pub const LISTED_AT: f32 = 0.15;
/// Two unnamed faces are the same stranger from here on.
pub const GROUP_AT: f32 = 0.50;
/// So close to something marked "not a person" (a poster, a statue) that it is
/// that again.
pub const SAME_THING_AT: f32 = 0.70;
/// A face of poorer quality never teaches and never founds a group.
pub const TEACH_QUALITY: f32 = 0.35;
/// The same for a face the owner named: a "yes" to a smudge is true, but it would
/// draw other smudges to that name.
const TEACH_SAID: f32 = 0.2;
/// Teachers kept per person: beyond this, more of them stopped helping.
const MAX_TEACHERS: usize = 240;
const CLOSEST: usize = 5;

/// Scale to length 1.
pub fn unit(v: &mut [f32]) {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 1e-9 {
        v.iter_mut().for_each(|x| *x /= n);
    }
}

/// A face's numbers in 512 bytes instead of 2,048: 100,000 faces fit in 50 MB.
#[derive(Clone, Debug, PartialEq)]
pub struct Vector {
    q: Vec<i8>,
    /// 1 / length of `q`.
    inv: f32,
}

impl Vector {
    pub fn new(v: &[f32]) -> Vector {
        let top = v.iter().fold(1e-9f32, |m, x| m.max(x.abs()));
        Self::whole(v.iter().map(|x| (x / top * 127.0).round() as i8).collect())
    }
    fn whole(q: Vec<i8>) -> Vector {
        let n = q.iter().map(|x| *x as i32 * *x as i32).sum::<i32>() as f32;
        Vector { inv: if n > 0.0 { 1.0 / n.sqrt() } else { 0.0 }, q }
    }
    pub fn bytes(&self) -> Vec<u8> {
        self.q.iter().map(|x| *x as u8).collect()
    }
    pub fn read(b: &[u8]) -> Vector {
        Self::whole(b.iter().map(|x| *x as i8).collect())
    }
    /// Closeness: 1 the same, around 0 strangers.
    pub fn close(&self, o: &Vector) -> f32 {
        dot(&self.q, &o.q) as f32 * self.inv * o.inv
    }
    fn add_to(&self, sum: &mut Vec<f32>) {
        if sum.len() < self.q.len() {
            sum.resize(self.q.len(), 0.0);
        }
        for (s, x) in sum.iter_mut().zip(&self.q) {
            *s += *x as f32 * self.inv;
        }
    }
}

fn dot(a: &[i8], b: &[i8]) -> i32 {
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx2") {
        return unsafe { dot_avx2(a, b) };
    }
    dot_plain(a, b)
}

fn dot_plain(a: &[i8], b: &[i8]) -> i32 {
    a.iter().zip(b).map(|(a, b)| *a as i32 * *b as i32).sum()
}

/// The same, 16 at a time. Working out who is who is a few hundred million of
/// these.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn dot_avx2(a: &[i8], b: &[i8]) -> i32 {
    use std::arch::x86_64::*;
    let whole = a.len().min(b.len()) / 16 * 16;
    let mut sum = _mm256_setzero_si256();
    for i in (0..whole).step_by(16) {
        let x = _mm256_cvtepi8_epi16(_mm_loadu_si128(a.as_ptr().add(i) as *const __m128i));
        let y = _mm256_cvtepi8_epi16(_mm_loadu_si128(b.as_ptr().add(i) as *const __m128i));
        sum = _mm256_add_epi32(sum, _mm256_madd_epi16(x, y));
    }
    let mut eight = [0i32; 8];
    _mm256_storeu_si256(eight.as_mut_ptr() as *mut __m256i, sum);
    eight.iter().sum::<i32>() + dot_plain(&a[whole..], &b[whole..])
}

/// The average direction of some faces.
pub fn average<'a>(v: impl IntoIterator<Item = &'a Vector>) -> Vector {
    let mut sum = Vec::new();
    for x in v {
        x.add_to(&mut sum);
    }
    Vector::new(&sum)
}

pub struct Person {
    pub id: i64,
    teachers: Vec<Vector>,
    mean: Vector,
}

/// Everyone with a name, by what their teachers look like.
#[derive(Default)]
pub struct Gallery {
    pub people: Vec<Person>,
    /// Faces marked "not a person".
    pub things: Vec<Vector>,
}

/// One teacher: whose face, how good a picture, and whether the owner said so
/// (then it is never doubted).
pub struct Teacher {
    pub person: i64,
    pub v: Vector,
    pub quality: f32,
    pub sure: bool,
}

impl Gallery {
    /// Build from teachers, leaving out the ones that look more like somebody
    /// else. Google Photos names a photo, not a face, so the one face found in it
    /// may be a passer-by, and some of its names are simply wrong. Also returns
    /// how many were left out.
    pub fn build(teachers: &[Teacher], things: Vec<Vector>) -> (Gallery, usize) {
        let mut by: HashMap<i64, Vec<usize>> = HashMap::new();
        for (i, t) in teachers.iter().enumerate() {
            if t.quality >= if t.sure { TEACH_SAID } else { TEACH_QUALITY } {
                by.entry(t.person).or_default().push(i);
            }
        }
        let mut ids: Vec<i64> = by.keys().copied().collect();
        ids.sort_unstable();
        let kept = |id: &i64, out: &HashSet<usize>| -> Vec<usize> { by[id].iter().copied().filter(|i| !out.contains(i)).collect() };
        let mean = |list: &[usize]| average(list.iter().map(|i| &teachers[*i].v));
        let mut out: HashSet<usize> = HashSet::new();
        // Twice: the first averages still contain the wrong ones.
        for _ in 0..2 {
            let means: Vec<Vector> = ids
                .iter()
                .map(|id| {
                    let k = kept(id, &out);
                    mean(if k.is_empty() { &by[id] } else { &k })
                })
                .collect();
            out.clear();
            for (at, id) in ids.iter().enumerate() {
                // Two pictures can't outvote each other.
                if by[id].len() < 3 {
                    continue;
                }
                for &i in by[id].iter().filter(|i| !teachers[**i].sure) {
                    let v = &teachers[i].v;
                    let own = v.close(&means[at]);
                    let other = means.iter().enumerate().filter(|(m, _)| *m != at).map(|(_, m)| v.close(m)).fold(-1.0, f32::max);
                    if own < 0.2 || own < other {
                        out.insert(i);
                    }
                }
            }
        }
        let people = ids
            .iter()
            .filter_map(|id| {
                let mut k = kept(id, &out);
                if k.is_empty() {
                    return None;
                }
                let m = mean(&k);
                k.sort_by(|a, b| {
                    let (a, b) = (&teachers[*a], &teachers[*b]);
                    b.sure.cmp(&a.sure).then(b.quality.total_cmp(&a.quality))
                });
                Some(Person { id: *id, teachers: spread(&k, teachers), mean: m })
            })
            .collect();
        (Gallery { people, things }, out.len())
    }

    /// How close a face is to every person, in the order of `people`.
    pub fn compare(&self, v: &Vector) -> Vec<f32> {
        self.people
            .iter()
            .map(|p| {
                let mut top = [-1.0f32; CLOSEST];
                for t in &p.teachers {
                    let s = v.close(t);
                    if s > top[CLOSEST - 1] {
                        let at = top.iter().position(|x| s > *x).unwrap_or(CLOSEST - 1);
                        top[at..].rotate_right(1);
                        top[at] = s;
                    }
                }
                let n = p.teachers.len().clamp(1, CLOSEST);
                (top[..n].iter().sum::<f32>() / n as f32 + v.close(&p.mean)) / 2.0
            })
            .collect()
    }

    pub fn is_a_thing(&self, v: &Vector) -> bool {
        self.things.iter().any(|t| t.close(v) >= SAME_THING_AT)
    }
}

/// At most `MAX_TEACHERS`, as unlike each other as possible: hundreds of frames
/// of one afternoon teach no more than a few of them, and would crowd out 2009.
fn spread(kept: &[usize], all: &[Teacher]) -> Vec<Vector> {
    if kept.len() <= MAX_TEACHERS {
        return kept.iter().map(|i| all[*i].v.clone()).collect();
    }
    let mut chosen: Vec<usize> = vec![0];
    let mut nearest: Vec<f32> = kept.iter().map(|i| all[*i].v.close(&all[kept[0]].v)).collect();
    nearest[0] = f32::MAX;
    while chosen.len() < MAX_TEACHERS {
        let Some(next) = (0..kept.len()).min_by(|a, b| nearest[*a].total_cmp(&nearest[*b])) else { break };
        chosen.push(next);
        for (i, k) in kept.iter().enumerate() {
            nearest[i] = nearest[i].max(all[*k].v.close(&all[kept[next]].v));
        }
        nearest[next] = f32::MAX;
    }
    chosen.into_iter().map(|i| all[kept[i]].v.clone()).collect()
}

/// A face (or one person followed through a video) waiting for a name.
#[derive(Clone, Default)]
pub struct Unknown {
    /// Closeness to each person of the gallery.
    pub scores: Vec<f32>,
    /// People (positions in the gallery) the owner said this is not.
    pub not: Vec<usize>,
    /// Already decided by the owner.
    pub is: Option<usize>,
    pub quality: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Named(usize, f32),
    /// Not sure enough: worth asking.
    Ask(usize, f32),
    Nobody,
}

/// Name the faces of one photo or video together. `clash(a, b)` says two of them
/// can't be one person: always in a photo, and in a video when both are on
/// screen at the same moment. `listed`: people Google Photos named for this file.
pub fn settle(faces: &[Unknown], listed: &[usize], clash: impl Fn(usize, usize) -> bool) -> Vec<Verdict> {
    let mut is: Vec<Option<usize>> = faces.iter().map(|f| f.is).collect();
    let mut out: Vec<Verdict> = faces.iter().map(|f| f.is.map_or(Verdict::Nobody, |p| Verdict::Named(p, 1.0))).collect();
    let free = |i: usize, p: usize, is: &[Option<usize>]| {
        !faces[i].not.contains(&p) && !(0..faces.len()).any(|j| j != i && is[j] == Some(p) && clash(i, j))
    };
    // The surest first: whoever is named is no longer a rival for the others.
    loop {
        let mut best: Option<(usize, usize, f32, f32)> = None;
        for (i, f) in faces.iter().enumerate().filter(|(i, _)| is[*i].is_none()) {
            let (mut first, mut second) = ((usize::MAX, -1.0f32), 0.0f32);
            for (p, &s) in f.scores.iter().enumerate() {
                if !free(i, p, &is) {
                    continue;
                }
                if s > first.1 {
                    second = second.max(first.1);
                    first = (p, s);
                } else {
                    second = second.max(s);
                }
            }
            if first.0 == usize::MAX {
                continue;
            }
            let gap = first.1 - second;
            if first.1 >= needed(f.quality) && gap >= LEAD {
                // A name Google Photos listed for this file goes first.
                let sure = gap + if listed.contains(&first.0) { 0.2 } else { 0.0 };
                if best.is_none_or(|b| sure > b.3) {
                    best = Some((i, first.0, first.1, sure));
                }
            }
        }
        let Some((i, p, s, _)) = best else { break };
        is[i] = Some(p);
        out[i] = Verdict::Named(p, s);
    }
    for (i, f) in faces.iter().enumerate().filter(|(i, _)| is[*i].is_none()) {
        let near = |among: &dyn Fn(usize) -> bool, at: f32| {
            let of = f.scores.iter().enumerate().filter(|(p, s)| among(*p) && **s >= at && free(i, *p, &is));
            of.max_by(|a, b| a.1.total_cmp(b.1)).map(|(p, s)| Verdict::Ask(p, *s))
        };
        out[i] = near(&|_| true, ASK_AT).or(near(&|p| listed.contains(&p), LISTED_AT)).unwrap_or(Verdict::Nobody);
    }
    out
}

/// A poor picture has to be closer: small and blurred faces look alike.
fn needed(quality: f32) -> f32 {
    NAME_AT + (TEACH_QUALITY - quality).max(0.0) * 0.4
}

/// 0 (useless) to 1: size, sharpness, how far the head is turned, and what the
/// recogniser itself made of it.
pub fn quality(side_px: f32, sharp: f32, turned: f32, norm: f32) -> f32 {
    let ramp = |v: f32, lo: f32, hi: f32| ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    let size = ramp(side_px, 16.0, 90.0);
    let detail = ramp(sharp.max(1.0).ln(), 3.0, 6.0);
    let front = 1.0 - 0.6 * ramp(turned, 0.45, 1.3);
    let own = ramp(norm, NORM.0, NORM.1);
    (own * 0.55 + size * 0.25 + detail * 0.20) * front
}
/// The recogniser's vector lengths: of a face it can't read, and of a good one.
const NORM: (f32, f32) = (10.0, 22.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Found {
    Known(i64),
    /// A new group; the number only tells new groups apart.
    New(usize),
}

struct Group {
    old: Option<i64>,
    sum: Vec<f32>,
    mean: Vector,
    into: Option<usize>,
}

/// The start of every group's average side by side. Nearly all groups are nothing
/// like the face at hand, and a quarter of the numbers is enough to see that.
#[derive(Default)]
struct Glance {
    heads: Vec<i8>,
    inv: Vec<f32>,
}

const HEAD: usize = 128;
/// A quarter of the numbers is off by 0.09 as a rule; this is four times that.
const GLANCE_OFF: f32 = 0.36;

impl Glance {
    fn put(&mut self, at: usize, v: &Vector) {
        if v.q.len() < HEAD * 2 {
            return;
        }
        if at >= self.inv.len() {
            self.inv.resize(at + 1, 0.0);
            self.heads.resize((at + 1) * HEAD, 0);
        }
        self.inv[at] = v.inv;
        self.heads[at * HEAD..(at + 1) * HEAD].copy_from_slice(&v.q[..HEAD]);
    }
    /// The groups among the first `n` that may be `least` close to `v`.
    fn may(&self, n: usize, v: &Vector, least: f32) -> Vec<usize> {
        if self.inv.is_empty() {
            return (0..n).collect();
        }
        let least = (least - GLANCE_OFF) / (v.inv * (v.q.len() / HEAD) as f32).max(1e-12);
        let (heads, inv, v) = (&self.heads[..n * HEAD], &self.inv[..n], &v.q[..HEAD]);
        #[cfg(target_arch = "x86_64")]
        if std::is_x86_feature_detected!("avx2") {
            return unsafe { sift_avx2(heads, inv, v, least) };
        }
        sift(heads, inv, v, least)
    }
}

/// One loop over all of them, not a call for each: there are tens of thousands,
/// for every face.
#[inline(always)]
fn sift(heads: &[i8], inv: &[f32], v: &[i8], least: f32) -> Vec<usize> {
    let mut out = Vec::new();
    for (i, (h, inv)) in heads.chunks_exact(HEAD).zip(inv).enumerate() {
        let dot: i32 = h.iter().zip(v).map(|(a, b)| (*a as i16 * *b as i16) as i32).sum();
        if dot as f32 * inv >= least {
            out.push(i);
        }
    }
    out
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn sift_avx2(heads: &[i8], inv: &[f32], v: &[i8], least: f32) -> Vec<usize> {
    use std::arch::x86_64::*;
    let mut mine = [_mm256_setzero_si256(); HEAD / 16];
    for (i, m) in mine.iter_mut().enumerate() {
        *m = _mm256_cvtepi8_epi16(_mm_loadu_si128(v[i * 16..].as_ptr() as *const __m128i));
    }
    let mut out = Vec::new();
    for (i, (h, inv)) in heads.chunks_exact(HEAD).zip(inv).enumerate() {
        let mut sum = _mm256_setzero_si256();
        for (j, m) in mine.iter().enumerate() {
            let x = _mm256_cvtepi8_epi16(_mm_loadu_si128(h.as_ptr().add(j * 16) as *const __m128i));
            sum = _mm256_add_epi32(sum, _mm256_madd_epi16(x, *m));
        }
        let s = _mm_add_epi32(_mm256_castsi256_si128(sum), _mm256_extracti128_si256::<1>(sum));
        let s = _mm_add_epi32(s, _mm_shuffle_epi32::<0b01_00_11_10>(s));
        let s = _mm_add_epi32(s, _mm_shuffle_epi32::<0b10_11_00_01>(s));
        if _mm_cvtsi128_si32(s) as f32 * inv >= least {
            out.push(i);
        }
    }
    out
}

/// The closest of the first `n` groups that is at least `least` close.
fn nearest(groups: &[Group], glance: &Glance, n: usize, v: &Vector, least: f32) -> Option<(usize, f32)> {
    glance
        .may(n, v, least)
        .into_iter()
        .map(|i| (i, groups[i].mean.close(v)))
        .filter(|x| x.1 >= least)
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// Group strangers by likeness: each face joins the closest group or starts its
/// own, then groups whose averages are that close become one. `known` are groups
/// from earlier runs (number, average, size), which keep their number. The best
/// pictures should come first.
pub fn group(faces: &[(&Vector, f32)], known: &[(i64, Vector, usize)]) -> Vec<Option<Found>> {
    let mut groups: Vec<Group> = known
        .iter()
        .map(|(id, v, n)| {
            let mut sum = Vec::new();
            v.add_to(&mut sum);
            sum.iter_mut().for_each(|x| *x *= *n as f32);
            Group { old: Some(*id), sum, mean: v.clone(), into: None }
        })
        .collect();
    let mut glance = Glance::default();
    groups.iter().enumerate().for_each(|(i, g)| glance.put(i, &g.mean));
    let mut at: Vec<Option<usize>> = Vec::with_capacity(faces.len());
    for (v, q) in faces {
        match nearest(&groups, &glance, groups.len(), v, GROUP_AT) {
            Some((i, _)) => {
                let g = &mut groups[i];
                v.add_to(&mut g.sum);
                g.mean = Vector::new(&g.sum);
                glance.put(i, &g.mean);
                at.push(Some(i));
            }
            _ if *q >= TEACH_QUALITY => {
                let mut sum = Vec::new();
                v.add_to(&mut sum);
                glance.put(groups.len(), v);
                groups.push(Group { old: None, sum, mean: (*v).clone(), into: None });
                at.push(Some(groups.len() - 1));
            }
            _ => at.push(None),
        }
    }
    // Averages settle as groups grow, so two that started apart can turn out to
    // be one person. A new group joins an older one, never the other way.
    for b in (0..groups.len()).rev().filter(|b| *b >= known.len()) {
        let near = nearest(&groups, &glance, b, &groups[b].mean, GROUP_AT + 0.05);
        if let Some((a, _)) = near {
            let sum = std::mem::take(&mut groups[b].sum);
            groups[b].into = Some(a);
            groups[a].sum.iter_mut().zip(&sum).for_each(|(x, y)| *x += y);
            groups[a].mean = Vector::new(&groups[a].sum);
            glance.put(a, &groups[a].mean);
        }
    }
    at.into_iter()
        .map(|i| {
            let mut i = i?;
            while let Some(j) = groups[i].into {
                i = j;
            }
            Some(groups[i].old.map_or(Found::New(i), Found::Known))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A direction of its own per person, with a little of others mixed in.
    fn face(who: usize, noise: f32, seed: usize) -> Vector {
        let mut v = vec![0.0f32; 64];
        v[who] = 1.0;
        for (i, x) in v.iter_mut().enumerate().skip(32) {
            *x += noise * (((i * 7919 + seed * 104_729) % 200) as f32 / 100.0 - 1.0);
        }
        Vector::new(&v)
    }
    fn teach(person: i64, v: Vector) -> Teacher {
        Teacher { person, v, quality: 0.8, sure: false }
    }
    fn who(scores: &[f32]) -> Unknown {
        Unknown { scores: scores.to_vec(), quality: 0.8, ..Default::default() }
    }

    #[test]
    fn both_ways_of_multiplying_agree() {
        let n = |k: i32, i: i32| ((i * k * 7919 + k) % 255 - 127) as i8;
        for len in [0, 7, 16, 40, 512] {
            let (a, b): (Vec<i8>, Vec<i8>) = (0..len).map(|i| (n(3, i), n(11, i))).unzip();
            assert_eq!(dot(&a, &b), dot_plain(&a, &b), "{len}");
        }
        assert_eq!(dot(&[-128; 512], &[-128; 512]), 128 * 128 * 512, "no overflow");
    }

    #[test]
    fn a_glance_finds_what_a_full_look_finds() {
        // Two hundred directions, and faces a little off each of them.
        let mut x = 7u32;
        let mut r = || {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 8) as f32 / (1 << 24) as f32 - 0.5
        };
        let at: Vec<Vec<f32>> = (0..200).map(|_| (0..512).map(|_| r()).collect()).collect();
        let mut glance = Glance::default();
        at.iter().enumerate().for_each(|(i, v)| glance.put(i, &Vector::new(v)));
        for (i, a) in at.iter().enumerate() {
            let v = Vector::new(&a.iter().map(|x| x + 1.2 * r()).collect::<Vec<_>>());
            let found = glance.may(200, &v, GROUP_AT);
            assert!(v.close(&Vector::new(a)) > 0.5, "the test's own faces");
            assert!(found.contains(&i) && found.len() < 40, "{i}: {}", found.len());
            assert_eq!(found, sift(&glance.heads, &glance.inv, &v.q[..HEAD], (GROUP_AT - GLANCE_OFF) / (v.inv * 4.0)));
        }
    }

    #[test]
    fn a_yes_to_a_smudge_teaches_nothing() {
        let t = |quality| Teacher { person: 1, v: Vector::new(&[1.0, 0.0]), quality, sure: true };
        assert_eq!(Gallery::build(&[t(0.1)], vec![]).0.people.len(), 0);
        assert_eq!(Gallery::build(&[t(0.1), t(0.25)], vec![]).0.people.len(), 1);
    }

    #[test]
    fn packing_a_vector_keeps_what_matters() {
        let a: Vec<f32> = (0..512).map(|i| ((i * 37 % 101) as f32 - 50.0) / 50.0).collect();
        let b: Vec<f32> = (0..512).map(|i| ((i * 53 % 89) as f32 - 40.0) / 50.0).collect();
        let exact = {
            let l = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
            a.iter().zip(&b).map(|(x, y)| x * y).sum::<f32>() / l(&a) / l(&b)
        };
        let (p, q) = (Vector::new(&a), Vector::new(&b));
        assert!((p.close(&q) - exact).abs() < 0.004);
        assert!((p.close(&p) - 1.0).abs() < 1e-5);
        assert_eq!(Vector::read(&p.bytes()), p);
        assert_eq!(Vector::new(&[0.0; 8]).close(&Vector::new(&[1.0; 8])), 0.0);
    }

    #[test]
    fn a_wrong_teacher_is_left_out_unless_the_owner_said_so() {
        let mut t: Vec<Teacher> = (0..6).map(|i| teach(1, face(1, 0.1, i))).collect();
        t.extend((0..6).map(|i| teach(2, face(2, 0.1, i + 50))));
        t.push(teach(1, face(2, 0.1, 99)));
        t.push(Teacher { quality: 0.1, ..teach(1, face(3, 0.1, 5)) });
        let (g, out) = Gallery::build(&t, vec![]);
        assert_eq!(out, 1, "the poor one never got to teach");
        let s = g.compare(&face(2, 0.1, 7));
        assert!(s[1] > 0.8 && s[0] < 0.3, "{s:?}");
        t[12].sure = true;
        assert_eq!(Gallery::build(&t, vec![]).1, 0);
    }

    #[test]
    fn many_teachers_are_thinned_without_losing_the_rare_ones() {
        let mut t: Vec<Teacher> = (0..600).map(|i| teach(1, face(1, 0.02, i))).collect();
        t.extend((0..5).map(|i| Teacher { quality: 0.5, ..teach(1, face(4, 0.02, i)) }));
        t.iter_mut().for_each(|t| t.sure = true);
        let (g, _) = Gallery::build(&t, vec![]);
        assert_eq!(g.people[0].teachers.len(), MAX_TEACHERS);
        assert!(g.compare(&face(4, 0.02, 77))[0] > 0.45, "the five from long ago still count");
    }

    #[test]
    fn one_name_once_in_a_photo() {
        let f = [who(&[0.60, 0.1]), who(&[0.75, 0.1])];
        let v = settle(&f, &[], |_, _| true);
        assert_eq!(v, [Verdict::Nobody, Verdict::Named(0, 0.75)]);
        // In a video the same person may come and go.
        let v = settle(&f, &[], |_, _| false);
        assert_eq!(v, [Verdict::Named(0, 0.60), Verdict::Named(0, 0.75)]);
    }

    #[test]
    fn a_rival_who_is_already_in_the_photo_is_no_rival() {
        // Sisters: the second face is close to both, but one of them is taken.
        let f = [who(&[0.80, 0.2]), who(&[0.55, 0.50])];
        assert_eq!(settle(&f, &[], |_, _| true)[1], Verdict::Named(1, 0.50));
        assert_eq!(settle(&f[1..], &[], |_, _| true)[0], Verdict::Ask(0, 0.55), "alone it stays a question");
    }

    #[test]
    fn what_google_listed_is_asked_never_taken_for_granted() {
        let f = [who(&[LISTED_AT + 0.01, 0.1])];
        assert_eq!(settle(&f, &[], |_, _| true)[0], Verdict::Nobody);
        assert!(matches!(settle(&f, &[0], |_, _| true)[0], Verdict::Ask(0, _)));
        let f = [who(&[NAME_AT - 0.01, 0.1])];
        assert!(matches!(settle(&f, &[0], |_, _| true)[0], Verdict::Ask(0, _)));
        assert!(matches!(settle(&[who(&[NAME_AT + 0.2, NAME_AT + 0.15])], &[0], |_, _| true)[0], Verdict::Ask(0, _)), "no lead");
        let poor = [Unknown { quality: 0.05, ..who(&[NAME_AT + 0.02, 0.0]) }];
        assert!(matches!(settle(&poor, &[], |_, _| true)[0], Verdict::Ask(0, _)));
    }

    #[test]
    fn the_owners_word_stands() {
        let mut f = [who(&[0.9, 0.3]), who(&[0.9, 0.85])];
        f[0].is = Some(0);
        assert_eq!(settle(&f, &[], |_, _| true), [Verdict::Named(0, 1.0), Verdict::Named(1, 0.85)]);
        f[0].is = None;
        f[0].not = vec![0];
        assert_eq!(settle(&f[..1], &[], |_, _| true)[0], Verdict::Ask(1, 0.3));
        assert!(settle(&[], &[], |_, _| true).is_empty());
        assert_eq!(settle(&[who(&[])], &[], |_, _| true), [Verdict::Nobody]);
    }

    #[test]
    fn strangers_are_grouped_and_groups_keep_their_number() {
        let v: Vec<Vector> = (0..12).map(|i| face(i % 3, 0.15, i)).collect();
        let faces: Vec<(&Vector, f32)> = v.iter().map(|v| (v, 0.8)).collect();
        let g = group(&faces, &[]);
        for i in 0..12 {
            for j in 0..12 {
                assert_eq!(g[i] == g[j], i % 3 == j % 3);
            }
        }
        let known = [(77, face(1, 0.0, 0), 4)];
        let g = group(&faces, &known);
        assert_eq!(g[1], Some(Found::Known(77)));
        assert!(matches!(g[0], Some(Found::New(_))));
        // A blur doesn't found a group, but may join one.
        assert_eq!(group(&[(&v[0], 0.1)], &[]), [None]);
        assert_eq!(group(&[(&v[1], 0.1)], &known), [Some(Found::Known(77))]);
    }

    #[test]
    fn quality_runs_from_useless_to_good() {
        assert!(quality(14.0, 5.0, 0.2, 6.0) < 0.05);
        assert!(quality(200.0, 600.0, 0.1, 24.0) > 0.95);
        assert!(quality(200.0, 600.0, 1.4, 24.0) < 0.45, "a profile teaches little");
    }
}
