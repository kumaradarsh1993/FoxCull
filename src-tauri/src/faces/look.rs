//! One photo or one video in, the faces in it out.

use std::path::Path;

use image::RgbImage;

use super::assign::{self, Vector};
use super::engine::{self, Engine};
use super::geom::{self, Det};
use super::source::{self, Picture};
use super::store::NewFace;

/// Smaller than this in the photo itself (pixels), a face says nothing.
const MIN_SIDE: f32 = 18.0;
/// A crowd: the largest this many are kept.
const MAX_FACES: usize = 60;

struct Seen {
    det: Det,
    vector: Vec<f32>,
    quality: f32,
}

fn faces_in(e: &mut Engine, p: &Picture) -> Result<Vec<Seen>, String> {
    let (x, r, size) = &p.input;
    let mut dets = e.detect(x, *r, *size)?;
    if dets.is_empty() && *size != engine::DETECT {
        // A face filling the picture can be too large for the fine square.
        let (x, r) = p.input_within(engine::DETECT);
        dets = e.detect(&x, r, *size)?;
    }
    dets.sort_by(|a, b| b.side().total_cmp(&a.side()));
    dets.truncate(MAX_FACES);
    let mut crops: Vec<RgbImage> = Vec::new();
    let mut kept: Vec<(Det, f32)> = Vec::new();
    for d in dets {
        if let Some((crop, side)) = p.crop(&d).filter(|c| c.1 >= MIN_SIDE) {
            crops.push(crop);
            kept.push((d, side));
        }
    }
    let vectors = e.embed(&crops)?;
    Ok(kept
        .into_iter()
        .zip(crops)
        .zip(vectors)
        .map(|(((det, side), crop), (vector, norm))| Seen {
            quality: assign::quality(side, geom::sharpness(&crop), geom::turned(&det.k), norm),
            vector,
            det,
        })
        .collect())
}

fn part(d: &Det, p: &Picture) -> [f32; 4] {
    let (w, h) = (p.w as f32, p.h as f32);
    [d.b[0] / w, d.b[1] / h, d.w() / w, d.h() / h]
}

pub fn photo(e: &mut Engine, p: &Picture) -> Result<Vec<NewFace>, String> {
    Ok(faces_in(e, p)?
        .into_iter()
        .map(|s| NewFace {
            at: part(&s.det, p),
            score: s.det.score,
            quality: s.quality,
            t: None,
            keyed: false,
            spans: Vec::new(),
            vector: Vector::new(&s.vector),
        })
        .collect())
}

/// One person followed through a clip.
struct Track {
    sum: Vec<f32>,
    mean: Vector,
    /// The best three looks: (quality, vector).
    best: Vec<(f32, Vec<f32>)>,
    at: [f32; 4],
    score: f32,
    t: f64,
    seen: Vec<f64>,
}

/// Closeness that makes a face the same person as one a moment ago. Lower than
/// for a name: within one clip there are few people, in the same light.
const SAME_IN_CLIP: f32 = 0.42;
/// Out of sight for this long and back is a new stretch.
const GAP: f64 = 4.0;
/// Followed people kept per clip.
const MAX_TRACKS: usize = 40;

#[derive(Default)]
struct Tracks(Vec<Track>);

impl Tracks {
    fn add(&mut self, t: f64, faces: Vec<(Seen, [f32; 4])>) {
        // Closest pairs first; a track takes one face a frame.
        let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
        let packed: Vec<Vector> = faces.iter().map(|f| Vector::new(&f.0.vector)).collect();
        for (i, v) in packed.iter().enumerate() {
            for (j, tr) in self.0.iter().enumerate() {
                let s = v.close(&tr.mean);
                if s >= SAME_IN_CLIP {
                    pairs.push((s, i, j));
                }
            }
        }
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut of: Vec<Option<usize>> = vec![None; faces.len()];
        let mut taken = vec![false; self.0.len()];
        for (_, i, j) in pairs {
            if of[i].is_none() && !taken[j] {
                of[i] = Some(j);
                taken[j] = true;
            }
        }
        for ((s, at), j) in faces.into_iter().zip(of) {
            let weight = s.quality.max(0.05);
            match j {
                Some(j) => {
                    let tr = &mut self.0[j];
                    tr.sum.iter_mut().zip(&s.vector).for_each(|(a, b)| *a += b * weight);
                    tr.mean = Vector::new(&tr.sum);
                    tr.seen.push(t);
                    if tr.best.first().is_none_or(|b| s.quality > b.0) {
                        (tr.at, tr.score, tr.t) = (at, s.det.score, t);
                    }
                    tr.best.push((s.quality, s.vector));
                    tr.best.sort_by(|a, b| b.0.total_cmp(&a.0));
                    tr.best.truncate(3);
                }
                None => self.0.push(Track {
                    sum: s.vector.iter().map(|x| x * weight).collect(),
                    mean: Vector::new(&s.vector),
                    at,
                    score: s.det.score,
                    t,
                    seen: vec![t],
                    best: vec![(s.quality, s.vector)],
                }),
            }
        }
    }

    /// Nothing moved since the last look: whoever was there still is.
    fn still(&mut self, before: f64, t: f64) {
        for tr in &mut self.0 {
            if tr.seen.last() == Some(&before) {
                tr.seen.push(t);
            }
        }
    }

    fn finish(self, every: f64, keys_only: bool) -> Vec<NewFace> {
        let mut out: Vec<NewFace> = self
            .0
            .into_iter()
            .filter(|t| t.best[0].0 >= 0.12)
            .map(|t| {
                let mut sum = vec![0.0f32; t.sum.len()];
                for (q, v) in &t.best {
                    sum.iter_mut().zip(v).for_each(|(a, b)| *a += b * q.max(0.05));
                }
                NewFace {
                    at: t.at,
                    score: t.score,
                    quality: t.best[0].0,
                    t: Some(t.t),
                    keyed: keys_only,
                    spans: spans(&t.seen, every),
                    vector: Vector::new(&sum),
                }
            })
            .collect();
        let long = |f: &NewFace| f.spans.iter().map(|s| s.1 - s.0).sum::<f64>();
        out.sort_by(|a, b| (long(b) * b.quality as f64).total_cmp(&(long(a) * a.quality as f64)));
        out.truncate(MAX_TRACKS);
        out
    }
}

/// Seconds somebody was seen at, as stretches. One look stands for the time
/// around it.
fn spans(seen: &[f64], every: f64) -> Vec<(f64, f64)> {
    let half = every / 2.0;
    let mut out: Vec<(f64, f64)> = Vec::new();
    for t in seen {
        let (a, b) = ((t - half).max(0.0), t + half);
        match out.last_mut() {
            Some(l) if a - l.1 <= GAP => l.1 = b,
            _ => out.push((a, b)),
        }
    }
    out
}

/// Everyone in a clip. `go_on` is asked before every frame; `None` back means it
/// said no and nothing should be written down.
pub fn video(
    e: &mut Engine,
    ffmpeg: &Path,
    path: &Path,
    duration: Option<f64>,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<Option<Vec<NewFace>>, String> {
    let every = source::spacing(duration.unwrap_or(60.0));
    // Some clips (screen recordings, messengers) store a whole frame only every
    // ten seconds. Too few different ones: decode all of it after all, if it is
    // short enough for that.
    let short = duration.is_some_and(|d| d < 5.0);
    let (faces, looks) = match watch(e, ffmpeg, path, every, !short, go_on)? {
        Some(r) => r,
        None => return Ok(None),
    };
    let want = duration.map_or(0.0, |d| d / every);
    if !short && duration.is_some_and(|d| d < 180.0) && (looks as f64) < want * 0.3 {
        return Ok(watch(e, ffmpeg, path, every, false, go_on)?.map(|r| r.0));
    }
    Ok(Some(faces))
}

fn watch(
    e: &mut Engine,
    ffmpeg: &Path,
    path: &Path,
    every: f64,
    keys_only: bool,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<Option<(Vec<NewFace>, usize)>, String> {
    let mut frames = source::Frames::open(ffmpeg, path, every, keys_only)?;
    let mut tracks = Tracks::default();
    let mut last: Option<(f64, Vec<u8>)> = None;
    let mut looks = 0;
    while let Some((t, img)) = frames.next() {
        if !go_on() {
            return Ok(None);
        }
        let p = source::frame(img);
        let g = source::glance(&p);
        if let Some((before, was)) = &last {
            if source::same_glance(was, &g) {
                tracks.still(*before, t);
                last = Some((t, g));
                continue;
            }
        }
        last = Some((t, g));
        looks += 1;
        let seen = faces_in(e, &p)?.into_iter().map(|s| (part(&s.det, &p), s)).map(|(at, s)| (s, at)).collect();
        tracks.add(t, seen);
    }
    if last.is_none() {
        return Err(frames.problem());
    }
    Ok(Some((tracks.finish(every, keys_only), looks)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(who: usize, quality: f32) -> (Seen, [f32; 4]) {
        let mut vector = vec![0.05; 32];
        vector[who] = 1.0;
        let det = Det { b: [0.0, 0.0, 9.0, 9.0], score: 0.9, k: [[0.0; 2]; 5] };
        (Seen { det, vector, quality }, [quality; 4])
    }

    #[test]
    fn two_people_in_a_clip_are_two_with_their_seconds() {
        let mut t = Tracks::default();
        t.add(0.0, vec![seen(1, 0.5), seen(2, 0.4)]);
        t.add(1.0, vec![seen(2, 0.9), seen(1, 0.3)]);
        t.still(1.0, 2.0);
        t.add(20.0, vec![seen(1, 0.6)]);
        t.add(21.0, vec![seen(3, 0.05)]);
        let f = t.finish(1.0, true);
        assert_eq!(f.len(), 2, "the blur at the end is nobody");
        let one = f.iter().find(|f| f.quality == 0.6).unwrap();
        assert_eq!(one.spans, [(0.0, 2.5), (19.5, 20.5)]);
        assert_eq!((one.t, one.at[0]), (Some(20.0), 0.6), "shown at the best moment");
        let two = f.iter().find(|f| f.quality == 0.9).unwrap();
        assert_eq!(two.spans, [(0.0, 2.5)]);
    }

    #[test]
    fn two_alike_faces_in_one_frame_are_not_one() {
        let mut t = Tracks::default();
        t.add(0.0, vec![seen(1, 0.5)]);
        t.add(1.0, vec![seen(1, 0.5), seen(1, 0.6)]);
        assert_eq!(t.finish(1.0, true).len(), 2);
    }
}
