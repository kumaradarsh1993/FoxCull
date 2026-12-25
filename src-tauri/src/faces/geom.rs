//! The arithmetic around the two networks: fitting a picture into the detector's
//! square, reading its answers, and turning each face upright into the 112 x 112
//! crop the recogniser was trained on. No I/O and no state, so all of it is
//! unit-tested.

use image::RgbImage;

/// One face, in pixels of the picture it was found in.
#[derive(Clone, Debug)]
pub struct Det {
    /// left, top, right, bottom
    pub b: [f32; 4],
    pub score: f32,
    /// left eye, right eye, nose, left mouth corner, right mouth corner
    pub k: [[f32; 2]; 5],
}

impl Det {
    pub fn w(&self) -> f32 {
        self.b[2] - self.b[0]
    }
    pub fn h(&self) -> f32 {
        self.b[3] - self.b[1]
    }
    pub fn side(&self) -> f32 {
        self.w().min(self.h())
    }
}

/// Where the five points sit in an upright 112 x 112 crop (ArcFace's template).
const TEMPLATE: [[f32; 2]; 5] =
    [[38.2946, 51.6963], [73.5318, 51.5014], [56.0252, 71.7366], [41.5493, 92.3655], [70.7299, 92.2041]];
pub const CROP: u32 = 112;

/// Shrink (or enlarge) to exactly `w` x `h`, averaging when shrinking.
pub fn resize(img: &RgbImage, w: u32, h: u32) -> RgbImage {
    use fast_image_resize as fr;
    let (w, h) = (w.max(1), h.max(1));
    if img.dimensions() == (w, h) {
        return img.clone();
    }
    let run = || -> Option<RgbImage> {
        let src = fr::images::ImageRef::new(img.width(), img.height(), img.as_raw(), fr::PixelType::U8x3).ok()?;
        let mut dst = fr::images::Image::new(w, h, fr::PixelType::U8x3);
        let how = fr::ResizeOptions::new().resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::Bilinear));
        fr::Resizer::new().resize(&src, &mut dst, &how).ok()?;
        RgbImage::from_raw(w, h, dst.into_vec())
    };
    run().unwrap_or_else(|| image::imageops::thumbnail(img, w, h))
}

/// The picture, no larger than `within`, in the top left of an `n` x `n` black
/// square, as the detector wants it (planar RGB, -1..1), and how much it was
/// scaled.
pub fn letterbox(img: &RgbImage, within: u32, n: u32) -> (Vec<f32>, f32) {
    let (w, h) = img.dimensions();
    let most = within.min(n) as f32;
    let r = (most / w as f32).min(most / h as f32);
    let (nw, nh) = (((w as f32 * r).round() as u32).clamp(1, n), ((h as f32 * r).round() as u32).clamp(1, n));
    let small = resize(img, nw, nh);
    let side = n as usize;
    let mut x = vec![-127.5 / 128.0; 3 * side * side];
    let (r_plane, rest) = x.split_at_mut(side * side);
    let (g_plane, b_plane) = rest.split_at_mut(side * side);
    for (y, row) in small.as_raw().chunks_exact(nw as usize * 3).enumerate() {
        let at = y * side;
        for (i, p) in row.chunks_exact(3).enumerate() {
            r_plane[at + i] = (p[0] as f32 - 127.5) / 128.0;
            g_plane[at + i] = (p[1] as f32 - 127.5) / 128.0;
            b_plane[at + i] = (p[2] as f32 - 127.5) / 128.0;
        }
    }
    (x, r)
}

/// SCRFD's three output levels (strides 8, 16, 32; two anchors a cell) as faces
/// in the original picture. `outs` is scores x3, boxes x3, points x3.
pub fn read_scrfd(outs: &[&[f32]], n: u32, r: f32, min_score: f32) -> Vec<Det> {
    let mut found = Vec::new();
    if outs.len() < 9 {
        return found;
    }
    for (level, stride) in [8u32, 16, 32].into_iter().enumerate() {
        let grid = (n / stride) as usize;
        let s = stride as f32;
        let (scores, boxes, points) = (outs[level], outs[level + 3], outs[level + 6]);
        for (i, &score) in scores.iter().enumerate() {
            if score < min_score || boxes.len() < i * 4 + 4 || points.len() < i * 10 + 10 {
                continue;
            }
            let cell = i / 2;
            let (cx, cy) = ((cell % grid) as f32 * s, (cell / grid) as f32 * s);
            let b = &boxes[i * 4..i * 4 + 4];
            let p = &points[i * 10..i * 10 + 10];
            found.push(Det {
                b: [(cx - b[0] * s) / r, (cy - b[1] * s) / r, (cx + b[2] * s) / r, (cy + b[3] * s) / r],
                score,
                k: std::array::from_fn(|j| [(cx + p[j * 2] * s) / r, (cy + p[j * 2 + 1] * s) / r]),
            });
        }
    }
    nms(found, 0.4)
}

pub fn iou(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let w = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let h = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let i = w * h;
    let area = |v: &[f32; 4]| ((v[2] - v[0]) * (v[3] - v[1])).max(0.0);
    let u = area(a) + area(b) - i;
    if u > 0.0 {
        i / u
    } else {
        0.0
    }
}

/// Keep the surest of every pile of overlapping boxes.
pub fn nms(mut v: Vec<Det>, max_overlap: f32) -> Vec<Det> {
    v.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut keep: Vec<Det> = Vec::new();
    for d in v {
        if keep.iter().all(|k| iou(&k.b, &d.b) <= max_overlap) {
            keep.push(d);
        }
    }
    keep
}

/// The turn, scale and shift that lays the five points on the template with the
/// least error: `[a, b, tx, ty]` for x' = a*x - b*y + tx, y' = b*x + a*y + ty.
fn similarity(k: &[[f32; 2]; 5]) -> Option<[f32; 4]> {
    let mean = |v: &[[f32; 2]; 5], c: usize| v.iter().map(|p| p[c]).sum::<f32>() / 5.0;
    let (sx, sy, dx, dy) = (mean(k, 0), mean(k, 1), mean(&TEMPLATE, 0), mean(&TEMPLATE, 1));
    let (mut a, mut b, mut v) = (0.0, 0.0, 0.0);
    for (s, d) in k.iter().zip(&TEMPLATE) {
        let (x, y, u, w) = (s[0] - sx, s[1] - sy, d[0] - dx, d[1] - dy);
        a += x * u + y * w;
        b += x * w - y * u;
        v += x * x + y * y;
    }
    if v < 1e-3 {
        return None;
    }
    let (a, b) = (a / v, b / v);
    Some([a, b, dx - (a * sx - b * sy), dy - (b * sx + a * sy)])
}

/// The face upright in a 112 x 112 crop. A large face is halved until it is
/// near that size first, so its pixels are averaged and not picked out.
pub fn upright_crop(img: &RgbImage, k: &[[f32; 2]; 5]) -> Option<RgbImage> {
    let m = similarity(k)?;
    let scale = (m[0] * m[0] + m[1] * m[1]).sqrt();
    if !(1e-3..=50.0).contains(&scale) {
        return None;
    }
    if scale >= 0.5 {
        return Some(warp(img, &m));
    }
    // Only the part around the face, shrunk by the whole number that leaves it
    // no smaller than the crop needs.
    let reach = 120.0 / scale;
    let (cx, cy) = (k[2][0], k[2][1]);
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (x0, y0) = ((cx - reach).clamp(0.0, w - 1.0).floor(), (cy - reach).clamp(0.0, h - 1.0).floor());
    let (x1, y1) = ((cx + reach).clamp(x0 + 1.0, w).ceil(), (cy + reach).clamp(y0 + 1.0, h).ceil());
    let part = image::imageops::crop_imm(img, x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32).to_image();
    let by = (1.0 / scale).floor().max(1.0);
    let (pw, ph) = ((part.width() as f32 / by).round().max(1.0), (part.height() as f32 / by).round().max(1.0));
    let small = resize(&part, pw as u32, ph as u32);
    let (fx, fy) = (pw / part.width() as f32, ph / part.height() as f32);
    let k = k.map(|p| [(p[0] - x0) * fx, (p[1] - y0) * fy]);
    Some(warp(&small, &similarity(&k)?))
}

fn warp(img: &RgbImage, m: &[f32; 4]) -> RgbImage {
    let [a, b, tx, ty] = *m;
    let det = a * a + b * b;
    let (w, h) = (img.width() as i32, img.height() as i32);
    let raw = img.as_raw();
    let mut out = RgbImage::new(CROP, CROP);
    for (x, y, px) in out.enumerate_pixels_mut() {
        let (u, v) = (x as f32 - tx, y as f32 - ty);
        let (sx, sy) = ((a * u + b * v) / det, (a * v - b * u) / det);
        let (fx, fy) = (sx.floor(), sy.floor());
        let (dx, dy) = (sx - fx, sy - fy);
        let (ix, iy) = (fx as i32, fy as i32);
        if ix < -1 || iy < -1 || ix >= w || iy >= h {
            continue;
        }
        let at = |x: i32, y: i32, c: usize| {
            if x < 0 || y < 0 || x >= w || y >= h {
                0.0
            } else {
                raw[(y as usize * w as usize + x as usize) * 3 + c] as f32
            }
        };
        for c in 0..3 {
            let top = at(ix, iy, c) * (1.0 - dx) + at(ix + 1, iy, c) * dx;
            let low = at(ix, iy + 1, c) * (1.0 - dx) + at(ix + 1, iy + 1, c) * dx;
            px.0[c] = (top * (1.0 - dy) + low * dy).round() as u8;
        }
    }
    out
}

/// The crop as the recogniser wants it (planar RGB, -1..1), and again mirrored:
/// the two answers averaged are steadier than either.
pub fn recogniser_input(crop: &RgbImage, mirrored: bool, into: &mut Vec<f32>) {
    let n = CROP as usize;
    let raw = crop.as_raw();
    for c in 0..3 {
        for y in 0..n {
            for x in 0..n {
                let x = if mirrored { n - 1 - x } else { x };
                into.push((raw[(y * n + x) * 3 + c] as f32 - 127.5) / 127.5);
            }
        }
    }
}

/// How sharp the crop is: the spread of its second derivative (green channel).
/// A 20 px face enlarged to 112 scores under 40; a sharp one several hundred.
pub fn sharpness(crop: &RgbImage) -> f32 {
    let n = CROP as usize;
    let raw = crop.as_raw();
    let g = |x: usize, y: usize| raw[(y * n + x) * 3 + 1] as f32;
    let (mut sum, mut sq, mut count) = (0.0f64, 0.0f64, 0.0f64);
    for y in 17..n - 17 {
        for x in 17..n - 17 {
            let v = (g(x - 1, y) + g(x + 1, y) + g(x, y - 1) + g(x, y + 1) - 4.0 * g(x, y)) as f64;
            sum += v;
            sq += v * v;
            count += 1.0;
        }
    }
    let mean = sum / count;
    (sq / count - mean * mean) as f32
}

/// How far the head is turned, 0 (facing the camera) to 1 and more (profile):
/// where the nose sits between the eyes, or between the mouth corners.
pub fn turned(k: &[[f32; 2]; 5]) -> f32 {
    let along = |a: [f32; 2], b: [f32; 2], p: [f32; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).max(1e-3);
        ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len
    };
    let eyes = along(k[0], k[1], k[2]);
    let mouth = along(k[3], k[4], k[2]);
    ((eyes - 0.5).abs() * 2.0).max((mouth - 0.5).abs() * 2.0 * 0.8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn det(b: [f32; 4], score: f32) -> Det {
        Det { b, score, k: [[0.0; 2]; 5] }
    }

    #[test]
    fn overlapping_boxes_become_one() {
        let v = nms(
            vec![det([0.0, 0.0, 10.0, 10.0], 0.6), det([1.0, 1.0, 11.0, 11.0], 0.9), det([40.0, 0.0, 50.0, 10.0], 0.7)],
            0.4,
        );
        assert_eq!(v.iter().map(|d| d.score).collect::<Vec<_>>(), [0.9, 0.7]);
        assert_eq!(iou(&[0.0, 0.0, 2.0, 2.0], &[1.0, 0.0, 3.0, 2.0]), 2.0 / 6.0);
        assert_eq!(iou(&[0.0; 4], &[0.0; 4]), 0.0);
    }

    #[test]
    fn detector_answers_land_in_picture_pixels() {
        // One face at stride 8, cell (3, 2), second anchor; the picture was halved.
        let n = 64u32;
        let cells = |s: u32| ((n / s) * (n / s) * 2) as usize;
        let mut out: Vec<Vec<f32>> =
            [1usize, 4, 10].iter().flat_map(|per| [8, 16, 32].map(|s| vec![0.0; cells(s) * per])).collect();
        let i = (2 * 8 + 3) * 2 + 1;
        out[0][i] = 0.8;
        out[3][i * 4..i * 4 + 4].copy_from_slice(&[1.0, 1.0, 2.0, 2.0]);
        out[6][i * 10] = 0.5;
        let refs: Vec<&[f32]> = out.iter().map(|v| v.as_slice()).collect();
        let v = read_scrfd(&refs, n, 0.5, 0.5);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].b, [32.0, 16.0, 80.0, 64.0]);
        assert_eq!(v[0].k[0], [56.0, 32.0]);
        assert_eq!(v[0].k[1], [48.0, 32.0]);
        assert!(read_scrfd(&refs, n, 0.5, 0.9).is_empty());
    }

    #[test]
    fn letterbox_keeps_the_shape_and_pads_black() {
        let img = RgbImage::from_pixel(200, 100, image::Rgb([255, 0, 0]));
        let (x, r) = letterbox(&img, 100, 100);
        assert_eq!((x.len(), r), (30_000, 0.5));
        assert!((x[0] - 127.5 / 128.0).abs() < 1e-4, "red, top left");
        assert!((x[10_000] + 127.5 / 128.0).abs() < 1e-4, "no green");
        assert!((x[60 * 100] + 127.5 / 128.0).abs() < 1e-4, "below the picture");
    }

    /// A turned and enlarged template comes back upright with the points where
    /// the recogniser expects them, whatever the size of the face.
    #[test]
    fn crops_come_out_upright() {
        for size in [0.7f32, 3.0, 9.0] {
            let turn = 0.5f32;
            let (c, s) = (turn.cos() * size, turn.sin() * size);
            let put = |p: [f32; 2]| [c * p[0] - s * p[1] + 80.0 * size, s * p[0] + c * p[1] + 40.0 * size];
            let k = TEMPLATE.map(put);
            let side = (260.0 * size) as u32;
            // Paint a dot at the left eye only.
            let img = RgbImage::from_fn(side, side, |x, y| {
                let d = (x as f32 - k[0][0]).hypot(y as f32 - k[0][1]);
                image::Rgb(if d < 5.0 * size { [250; 3] } else { [10; 3] })
            });
            let crop = upright_crop(&img, &k).unwrap();
            let at = |p: [f32; 2]| crop.get_pixel(p[0].round() as u32, p[1].round() as u32).0[0];
            assert!(at(TEMPLATE[0]) > 200, "eye in place at size {size}: {}", at(TEMPLATE[0]));
            assert!(at(TEMPLATE[1]) < 40, "and nothing at the other eye");
        }
        assert!(upright_crop(&RgbImage::new(10, 10), &[[1.0; 2]; 5]).is_none(), "points on top of each other");
    }

    #[test]
    fn a_turned_head_and_a_blurred_one_are_noticed() {
        assert!(turned(&TEMPLATE) < 0.1);
        let mut side = TEMPLATE;
        side[2][0] = side[0][0];
        assert!(turned(&side) > 0.9);
        let sharp = RgbImage::from_fn(CROP, CROP, |x, y| image::Rgb([if (x / 4 + y / 4) % 2 == 0 { 30 } else { 220 }; 3]));
        let soft = resize(&resize(&sharp, 14, 14), CROP, CROP);
        assert!(sharpness(&sharp) > sharpness(&soft) * 5.0);
    }

    #[test]
    fn mirrored_input_is_the_same_crop_turned_over() {
        let crop = RgbImage::from_fn(CROP, CROP, |x, _| image::Rgb([x as u8, 0, 0]));
        let (mut a, mut b) = (Vec::new(), Vec::new());
        recogniser_input(&crop, false, &mut a);
        recogniser_input(&crop, true, &mut b);
        assert_eq!(a.len(), 3 * 112 * 112);
        assert_eq!(a[0], b[111]);
        assert_eq!(a[111], b[0]);
    }
}
