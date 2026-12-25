//! Which part of a photo is kept, and how it is turned: quarter turns, a straighter
//! horizon and a crop. One place for the live picture, thumbnails, the second screen
//! and the export, so all of them show the same frame.
//!
//! The order is: quarter turns first; then the whole photo is rotated by `angle`
//! around its middle, inside a window as large as the photo was; then the crop box,
//! which lies straight in that window. A box that would show an empty corner is made
//! smaller around its own middle until it doesn't. `src/lib/frame.ts` does the same
//! sums for the box drawn on the photo.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::develop::Picture;
use crate::raw_decode::shrink_codes;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Frame {
    /// Quarter turns to the right, 0..3.
    #[serde(skip_serializing_if = "is_zero")]
    pub turn: i32,
    /// Degrees to the right, -45..45.
    #[serde(skip_serializing_if = "is_flat")]
    pub angle: f32,
    /// Left, top, width and height as fractions of the turned photo; `None` is as
    /// much as there is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop: Option<[f32; 4]>,
    /// The shape the box is held to while it is dragged ("4:5", "original"). The UI
    /// works with a preview's rounded sides; this is what makes a square a square.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ratio: Option<String>,
}
fn is_zero(v: &i32) -> bool {
    *v == 0
}
fn is_flat(v: &f32) -> bool {
    *v == 0.0
}

/// The smallest side a box can have.
const LEAST: f32 = 0.02;

/// The box in the turned photo, in pixels from its middle.
#[derive(Clone, Copy, Debug)]
struct Window {
    /// The turned photo.
    w: f64,
    h: f64,
    sin: f64,
    cos: f64,
    /// Middle of the box, and half its width and height.
    x: f64,
    y: f64,
    a: f64,
    b: f64,
}

impl Frame {
    pub fn clean(mut self) -> Self {
        self.turn = self.turn.rem_euclid(4);
        self.angle = if self.angle.is_finite() { self.angle.clamp(-45.0, 45.0) } else { 0.0 };
        self.crop = self.crop.filter(|c| c.iter().all(|v| v.is_finite())).map(|[x, y, w, h]| {
            let (w, h) = (w.clamp(LEAST, 1.0), h.clamp(LEAST, 1.0));
            [x.clamp(0.0, 1.0 - w), y.clamp(0.0, 1.0 - h), w, h]
        });
        if self.crop.is_some_and(|[_, _, w, h]| w > 0.9995 && h > 0.9995) {
            self.crop = None;
        }
        self.ratio = self.ratio.filter(|r| r.len() < 12 && !r.is_empty());
        self
    }

    /// The whole photo, the way up it came.
    pub fn is_whole(&self) -> bool {
        self.turn == 0 && self.angle == 0.0 && self.crop.is_none()
    }

    fn window(&self, w: usize, h: usize) -> Window {
        let (w, h) = if self.turn % 2 == 0 { (w as f64, h as f64) } else { (h as f64, w as f64) };
        let [x, y, cw, ch] = self.crop.unwrap_or([0.0, 0.0, 1.0, 1.0]).map(f64::from);
        let (sin, cos) = (self.angle as f64).to_radians().sin_cos();
        let (a, b) = (cw * w / 2.0, ch * h / 2.0);
        let (a, b) = match self.shape(w / h) {
            Some(r) if (a / b / r - 1.0).abs() < 0.01 => (a.min(b * r), b.min(a / r)),
            _ => (a, b),
        };
        // The middle, as a place on the photo; never off it.
        let (mx, my) = ((x + cw / 2.0 - 0.5) * w, (y + ch / 2.0 - 0.5) * h);
        let u = (mx * cos + my * sin).clamp(-0.49 * w, 0.49 * w);
        let v = (my * cos - mx * sin).clamp(-0.49 * h, 0.49 * h);
        // How far the box reaches from its middle along the photo's own sides.
        let (across, down) = (a * cos + b * sin.abs(), a * sin.abs() + b * cos);
        let s = ((w / 2.0 - u.abs()) / across).min((h / 2.0 - v.abs()) / down).min(1.0);
        Window { w, h, sin, cos, x: u * cos - v * sin, y: u * sin + v * cos, a: a * s, b: b * s }
    }

    /// Width over height the box should have, on a turned photo of shape `photo`.
    fn shape(&self, photo: f64) -> Option<f64> {
        let id = self.ratio.as_deref()?;
        if id == "original" {
            return Some(photo);
        }
        let (w, h) = id.split_once(':')?;
        let r = w.parse::<f64>().ok()? / h.parse::<f64>().ok()?;
        (r.is_finite() && r > 0.0).then_some(r)
    }

    /// Size of what is kept of a `w` x `h` photo.
    pub fn size(&self, w: usize, h: usize) -> (usize, usize) {
        if self.is_whole() {
            return (w, h);
        }
        let f = self.window(w, h);
        // A hair of tolerance, so that 1:1 comes out square.
        let side = |v: f64, max: f64| ((2.0 * v + 1e-3).round().clamp(1.0, max)) as usize;
        (side(f.a, f.w), side(f.b, f.h))
    }

    /// How much longer the photo is than what is kept of it: to end up with a
    /// picture of a certain size, one this many times as large is needed.
    pub fn zoom(&self, w: usize, h: usize) -> f64 {
        let (cw, ch) = self.size(w, h);
        w.max(h) as f64 / cw.max(ch) as f64
    }

    /// What is kept, pixel for pixel, or as much smaller as `edge` asks.
    pub fn of(&self, p: &Picture, edge: usize) -> Picture {
        let (w, h) = self.size(p.w, p.h);
        let px = self.pixels(p, w, h);
        let full = (p.full_edge as f64 * w.max(h) as f64 / p.w.max(p.h) as f64).round() as usize;
        let (nw, nh) = crate::develop::fit(w, h, edge);
        Picture::new(nw, nh, shrink_codes(px, w, h, nw, nh), p.rendering.clone(), full)
    }

    fn pixels(&self, p: &Picture, w: usize, h: usize) -> Vec<u16> {
        let f = self.window(p.w, p.h);
        let mut out = vec![0u16; w * h * 3];
        // A place in the turned photo, as a place in the photo as it is kept.
        let (pw, ph) = (p.w as f64, p.h as f64);
        let back = |x: f64, y: f64| match self.turn {
            0 => (x, y),
            1 => (y, ph - x),
            2 => (pw - x, ph - y),
            _ => (pw - y, x),
        };
        if self.angle == 0.0 {
            let x0 = (f.w / 2.0 + f.x - f.a).round().clamp(0.0, f.w - w as f64);
            let y0 = (f.h / 2.0 + f.y - f.b).round().clamp(0.0, f.h - h as f64);
            out.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
                let at = |x: usize| {
                    let (sx, sy) = back(x0 + x as f64 + 0.5, y0 + y as f64 + 0.5);
                    sy as isize * p.w as isize + sx as isize
                };
                let (first, step) = (at(0), if w > 1 { at(1) - at(0) } else { 0 });
                for (x, o) in row.chunks_exact_mut(3).enumerate() {
                    let i = (first + x as isize * step) as usize * 3;
                    o.copy_from_slice(&p.px[i..i + 3]);
                }
            });
            return out;
        }
        // Between pixels: a cubic curve through the four around, both ways
        // (Catmull-Rom), which keeps edges as crisp as they were.
        let (sx, sy) = (2.0 * f.a / w as f64, 2.0 * f.b / h as f64);
        out.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
            let qy = f.y - f.b + (y as f64 + 0.5) * sy;
            let place = |x: usize| {
                let qx = f.x - f.a + (x as f64 + 0.5) * sx;
                back(f.w / 2.0 + qx * f.cos + qy * f.sin, f.h / 2.0 + qy * f.cos - qx * f.sin)
            };
            let (first, second) = (place(0), place(1));
            let step = (second.0 - first.0, second.1 - first.1);
            for (x, o) in row.chunks_exact_mut(3).enumerate() {
                let (u, v) = (first.0 + step.0 * x as f64 - 0.5, first.1 + step.1 * x as f64 - 0.5);
                let (iu, iv) = (u.floor(), v.floor());
                let (ku, kv) = (cubic((u - iu) as f32), cubic((v - iv) as f32));
                let mut sum = [0.0f32; 3];
                for (j, kv) in kv.iter().enumerate() {
                    let r = (iv as isize + j as isize - 1).clamp(0, p.h as isize - 1) as usize * p.w;
                    let mut line = [0.0f32; 3];
                    for (i, ku) in ku.iter().enumerate() {
                        let c = (r + (iu as isize + i as isize - 1).clamp(0, p.w as isize - 1) as usize) * 3;
                        for (l, s) in line.iter_mut().zip(&p.px[c..c + 3]) {
                            *l += *s as f32 * ku;
                        }
                    }
                    for (s, l) in sum.iter_mut().zip(line) {
                        *s += l * kv;
                    }
                }
                for (o, s) in o.iter_mut().zip(sum) {
                    *o = (s + 0.5).clamp(0.0, 65535.0) as u16;
                }
            }
        });
        out
    }
}

fn cubic(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [-0.5 * t + t2 - 0.5 * t3, 1.0 - 2.5 * t2 + 1.5 * t3, 0.5 * t + 2.0 * t2 - 1.5 * t3, -0.5 * t2 + 0.5 * t3]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::develop::{code, light};

    /// Red grows to the right, green downwards.
    fn slope(w: usize, h: usize) -> Picture {
        let mut px = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                px.extend([code((x as f32 + 0.5) / w as f32), code((y as f32 + 0.5) / h as f32), code(0.25)]);
            }
        }
        Picture::new(w, h, px, None, 2 * w.max(h))
    }
    fn at(p: &Picture, x: usize, y: usize) -> [f32; 2] {
        let i = (y * p.w + x) * 3;
        [light(p.px[i]), light(p.px[i + 1])]
    }
    fn frame(turn: i32, angle: f32, crop: Option<[f32; 4]>) -> Frame {
        Frame { turn, angle, crop, ratio: None }.clean()
    }

    #[test]
    fn a_quarter_turn_moves_the_corners() {
        let p = slope(60, 40);
        // The top left corner goes to the top right when turned right.
        for (turn, size, x, y) in [(1, (40, 60), 39, 0), (2, (60, 40), 59, 39), (3, (40, 60), 0, 59)] {
            let f = frame(turn, 0.0, None).of(&p, usize::MAX);
            assert_eq!((f.w, f.h), size, "{turn}");
            assert_eq!(at(&f, x, y), at(&p, 0, 0), "{turn}");
        }
        let back = frame(3, 0.0, None).of(&frame(1, 0.0, None).of(&p, usize::MAX), usize::MAX);
        assert_eq!(back.px, p.px);
    }

    #[test]
    fn a_crop_is_the_very_same_pixels() {
        let p = slope(100, 80);
        let f = frame(0, 0.0, Some([0.25, 0.5, 0.5, 0.25])).of(&p, usize::MAX);
        assert_eq!((f.w, f.h, f.full_edge), (50, 20, 100));
        assert_eq!(at(&f, 0, 0), at(&p, 25, 40));
        assert_eq!(at(&f, 49, 19), at(&p, 74, 59));
    }

    #[test]
    fn a_straightened_photo_has_no_empty_corner_and_keeps_its_shape() {
        let (w, h) = (300usize, 200usize);
        for angle in [-45.0f32, -12.0, 0.4, 7.0, 45.0] {
            for crop in [None, Some([0.0, 0.0, 0.4, 0.9]), Some([0.55, 0.6, 0.45, 0.4])] {
                for turn in 0..4 {
                    let g = frame(turn, angle, crop);
                    let f = g.window(w, h);
                    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                        let (x, y) = (f.x + sx * f.a, f.y + sy * f.b);
                        let (u, v) = (x * f.cos + y * f.sin, y * f.cos - x * f.sin);
                        assert!(u.abs() <= f.w / 2.0 + 1e-6 && v.abs() <= f.h / 2.0 + 1e-6, "{angle} {crop:?} {turn}");
                    }
                    let want = crop.map_or(1.0, |c| c[2] as f64 / c[3] as f64) * f.w / f.h;
                    assert!((f.a / f.b / want - 1.0).abs() < 1e-4);
                }
            }
        }
    }

    #[test]
    fn turned_a_little_the_middle_stays_and_the_right_side_goes_down() {
        let p = slope(300, 200);
        let f = frame(0, 5.0, None).of(&p, usize::MAX);
        let [r, g] = at(&f, f.w / 2, f.h / 2);
        assert!((r - 0.5).abs() < 0.01 && (g - 0.5).abs() < 0.01, "{r} {g}");
        // Turned to the right, the right end of a level line sinks: at the same
        // height we now see what was higher up.
        let [_, left] = at(&f, 0, f.h / 2);
        let [_, right] = at(&f, f.w - 1, f.h / 2);
        let expect = f.w as f32 / 2.0 * 5f32.to_radians().sin() / 200.0;
        assert!((left - 0.5 - expect).abs() < 0.01 && (0.5 - right - expect).abs() < 0.01, "{left} {right} {expect}");
    }

    #[test]
    fn a_square_is_square_to_the_pixel() {
        // As it comes from a box drawn on a 1061 x 707 preview.
        let f = Frame { crop: Some([0.16690241, 0.0, 0.6661952, 1.0]), ratio: Some("1:1".into()), ..Frame::default() }.clean();
        assert_eq!(f.size(6000, 4000), (4000 - 3, 4000 - 3));
        let f = Frame { crop: Some([0.0, 0.0, 0.5, 0.5]), ratio: Some("original".into()), ..Frame::default() };
        assert_eq!(f.size(6000, 4000), (3000, 2000));
    }

    #[test]
    fn odd_values_are_put_right() {
        let f = Frame { turn: -1, angle: f32::NAN, crop: Some([0.9, -1.0, 0.5, 3.0]), ratio: None }.clean();
        assert_eq!((f.turn, f.angle, f.crop), (3, 0.0, Some([0.5, 0.0, 0.5, 1.0])));
        assert!(frame(4, 0.0, Some([0.0, 0.0, 1.0, 1.0])).is_whole());
        assert_eq!(serde_json::to_string(&Frame::default()).unwrap(), "{}");
    }
}
