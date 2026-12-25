//! From a RAW file's sensor data to a [`Picture`] the engine can develop.
//!
//! A RAW holds one brightness per pixel, each behind a red, green or blue
//! filter. Turning that into a picture takes four steps, all here:
//!
//! 1. **Levels and white balance** as the camera set them.
//! 2. **Demosaic**: the two missing colours of every pixel, guessed along the
//!    direction in which the picture changes least (Menon, Andriani and Calvagno,
//!    2007), with the two directions blended rather than switched between.
//! 3. **Highlights** where one colour hit its limit before the others are
//!    estimated from those others, so a bright sky is white and not pink.
//! 4. **Camera match**: the camera saved its own small JPEG inside the file. A
//!    colour matrix, one tone curve and a gentle correction are fitted so that our
//!    picture has that JPEG's colours. An untouched RAW therefore looks the way it
//!    did on the camera, with all of its detail and everything the JPEG had cut
//!    off in the highlights still there to bring back.
//!
//! Reading the sensor data itself is `rawler`'s work (the library behind dnglab).
//! What it can't read (Nikon's "high efficiency" files, some odd sensors) falls
//! back to the camera's JPEG, and [`Opened::note`] says so.

use std::path::Path;
use std::sync::Arc;

use rawler::imgop::xyz::Illuminant;
use rawler::rawimage::RawPhotometricInterpretation as Photometric;
use rawler::RawImageData;
use rayon::prelude::*;

use crate::color;
use crate::icc::Profile;
use crate::develop::{code, fit, light, Picture, Rendering, CORR, TOP};
use crate::media;

pub struct Opened {
    pub picture: Picture,
    /// Set when the picture is the camera's JPEG and not the sensor data: why.
    pub note: Option<String>,
    /// How far (CIEDE2000, mean) the untouched render is from the camera's own.
    pub match_error: Option<f32>,
    /// Where the time went.
    pub took: String,
}

/// How large a picture is wanted: its long side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Size {
    /// Every pixel.
    Full,
    /// This long, from every pixel if need be.
    Edge(usize),
    /// This long or as much as comes quickly: at most half a RAW's own width.
    Quick(usize),
}

impl Size {
    pub fn edge(self) -> Option<usize> {
        match self {
            Size::Full => None,
            Size::Edge(e) | Size::Quick(e) => Some(e),
        }
    }
}

/// Open a RAW.
/// `embedded` finds the camera's JPEG of at least so many pixels in the file's
/// bytes.
pub fn open(path: &Path, size: Size, embedded: impl Fn(&[u8], u32) -> Result<Vec<u8>, String> + Sync) -> Result<Opened, String> {
    let bytes = Arc::new(std::fs::read(path).map_err(|e| e.to_string())?);
    let turn = media::orientation(path);
    // The largest one, though only a quarter of its size is looked at: the smaller
    // ones some cameras add are cut a few pixels differently, and then every edge
    // in the photo argues with the fit.
    let camera = || embedded(&bytes, u32::MAX).ok().and_then(|b| decode_quarter(&b));
    match open_sensor(path, bytes.clone(), size, camera, turn) {
        Ok(o) => Ok(o),
        Err(why) => {
            let edge = size.edge();
            let want = edge.map_or(u32::MAX, |e| e as u32);
            let (w, h, rgb) = decode_jpeg(&embedded(&bytes, want)?)?;
            let (rgb, w, h) = if turn > 1 { upright(&rgb, w, h, 3, turn) } else { (rgb, w, h) };
            Ok(Opened { picture: from_rgb(rgb, w, h, edge, None), note: Some(why), match_error: None, took: String::new() })
        }
    }
}

fn decode_jpeg(b: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let im = image::load_from_memory_with_format(b, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?.into_rgb8();
    Ok((im.width() as usize, im.height() as usize, im.into_raw()))
}

/// A JPEG at a quarter of its size, which it can give without working out the
/// rest. (An eighth would be faster still, but the decoder rounds that down, and
/// the whole photo comes out half a step too green.)
fn decode_quarter(b: &[u8]) -> Option<Jpeg> {
    let mut d = jpeg_decoder::Decoder::new(std::io::Cursor::new(b));
    d.read_info().ok()?;
    let i = d.info()?;
    if i.width.max(i.height) >= 2400 {
        d.scale(i.width / 4, i.height / 4).ok()?;
    }
    let px = d.decode().ok()?;
    let i = d.info()?;
    (i.pixel_format == jpeg_decoder::PixelFormat::RGB24).then_some((i.width as usize, i.height as usize, px))
}

/// Shrink a picture of codes (or enlarge it, which nothing here asks for). They are
/// roots of light, so a fine bright line comes out a touch darker than it should;
/// at these sizes that can't be seen, and staying in the one form keeps this fast.
/// Each new pixel is the mean of what it covers, with a soft edge (a triangle one
/// pixel wide each way), worked out along rows and then columns on every core.
pub fn shrink_codes(px: Vec<u16>, w: usize, h: usize, nw: usize, nh: usize) -> Vec<u16> {
    if (w, h) == (nw, nh) {
        return px;
    }
    let across = weights(w, nw);
    let mut wide = vec![0.0f32; nw * h * 3];
    wide.par_chunks_mut(nw * 3).zip(px.par_chunks(w * 3)).for_each(|(o, i)| {
        for (o, (first, k)) in o.chunks_exact_mut(3).zip(&across) {
            let mut c = [0.0f32; 3];
            for (p, k) in i[first * 3..].chunks_exact(3).zip(k) {
                c[0] += p[0] as f32 * k;
                c[1] += p[1] as f32 * k;
                c[2] += p[2] as f32 * k;
            }
            o.copy_from_slice(&c);
        }
    });
    drop(px);
    let down = weights(h, nh);
    let mut out = vec![0u16; nw * nh * 3];
    out.par_chunks_mut(nw * 3).zip(&down).for_each_init(
        || vec![0.0f32; nw * 3],
        |sum, (o, (first, k))| {
            sum.fill(0.0);
            for (row, k) in wide[first * nw * 3..].chunks_exact(nw * 3).zip(k) {
                for (s, v) in sum.iter_mut().zip(row) {
                    *s += v * k;
                }
            }
            for (o, s) in o.iter_mut().zip(sum.iter()) {
                *o = (s + 0.5) as u16;
            }
        },
    );
    out
}

/// For each of `to` new positions: the first old one it covers and their shares.
fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let step = from as f32 / to as f32;
    // Slightly narrower than a full triangle: crisper, and still no stair steps.
    let reach = (step * 0.85).max(1.0);
    (0..to)
        .map(|i| {
            let mid = (i as f32 + 0.5) * step - 0.5;
            let first = (mid - reach).ceil().max(0.0) as usize;
            let last = ((mid + reach).floor() as usize).min(from - 1).max(first);
            let k: Vec<f32> = (first..=last).map(|x| (1.0 - (x as f32 - mid).abs() / reach).max(1e-4)).collect();
            let sum: f32 = k.iter().sum();
            (first, k.into_iter().map(|v| v / sum).collect())
        })
        .collect()
}

/// Turn a picture of `n` values per pixel the right way up (EXIF orientation).
pub fn upright<T: Copy + Default + Send + Sync>(px: &[T], w: usize, h: usize, n: usize, turn: u16) -> (Vec<T>, usize, usize) {
    if !(2..=8).contains(&turn) {
        return (px.to_vec(), w, h);
    }
    let (nw, nh) = if turn >= 5 { (h, w) } else { (w, h) };
    let mut out = vec![T::default(); px.len()];
    out.par_chunks_mut(nw * n).enumerate().for_each(|(y, row)| {
        for (x, o) in row.chunks_exact_mut(n).enumerate() {
            let (sx, sy) = match turn {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let i = (sy * w + sx) * n;
            o.copy_from_slice(&px[i..i + n]);
        }
    });
    (out, nw, nh)
}

// ────────────────────────────────── the sensor ──────────────────────────────

/// What a RAW file holds, ready to be worked on: `at` gives a value scaled so
/// that 1 is the limit of the least sensitive channel after white balance.
struct Sensor {
    data: RawImageData,
    /// Width of a row in samples.
    pitch: usize,
    /// 1 for a filter pattern, 3 for ready-made colours (phones' linear DNGs).
    cpp: usize,
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
    /// Colour (0, 1, 2) at (row & 1) * 2 + (col & 1), counted inside the crop.
    cfa: [usize; 4],
    black: [f32; 4],
    /// Per channel: from a sample above black to white-balanced light.
    gain: [f32; 3],
    /// Per channel: the light at which its pixels are full.
    full: [f32; 3],
    /// Camera colours to linear sRGB.
    matrix: [[f32; 3]; 3],
}

fn read_sensor(path: &Path, bytes: Arc<Vec<u8>>) -> Result<Sensor, String> {
    let source = rawler::rawsource::RawSource::new_from_shared_vec(bytes).with_path(path);
    // The library stops with a panic on some damaged files. One bad photo must
    // not take the app (or the rest of an export) with it.
    let decoded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rawler::decode(&source, &Default::default())));
    let raw = match decoded {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => return Err(plain_reason(&e.to_string())),
        Err(_) => return Err("the RAW data is damaged".into()),
    };
    drop(source);

    let (cpp, cfa) = match &raw.photometric {
        Photometric::Cfa(c) if (c.cfa.width, c.cfa.height) == (2, 2) => (1, Some(c.cfa.clone())),
        Photometric::LinearRaw if raw.cpp == 3 => (3, None),
        _ => return Err("this camera's sensor layout can't be read yet".into()),
    };
    let area = raw.crop_area.or(raw.active_area);
    let (mut x0, mut y0, mut w, mut h) = area.map_or((0, 0, raw.width, raw.height), |r| (r.p.x, r.p.y, r.d.w, r.d.h));
    if w < 64 || h < 64 || x0 + w > raw.width || y0 + h > raw.height {
        (x0, y0, w, h) = (0, 0, raw.width, raw.height);
    }
    let mut pattern = [1usize; 4];
    if let Some(c) = &cfa {
        for (i, p) in pattern.iter_mut().enumerate() {
            *p = c.color_at(y0 + i / 2, x0 + i % 2);
        }
        let mut sorted = pattern;
        sorted.sort();
        if sorted != [0, 1, 1, 2] || pattern[0] == pattern[1] {
            return Err("this camera's sensor layout can't be read yet".into());
        }
    }
    let levels = raw.blacklevel.shift(x0, y0).as_vec();
    let black = match (cpp, levels.len()) {
        (3, 3) => [levels[0], levels[1], levels[2], 0.0],
        (1, 4) => [levels[0], levels[1], levels[2], levels[3]],
        _ => [levels.first().copied().unwrap_or(0.0); 4],
    };
    let white = raw.whitelevel.as_vec();
    let white = |k: usize| white.get(k).or(white.first()).copied().unwrap_or(65535.0);
    let mean_black = if cpp == 3 { [black[0], black[1], black[2]] } else { [(black[0] + black[1] + black[2] + black[3]) / 4.0; 3] };

    let mut wb = [raw.wb_coeffs[0], raw.wb_coeffs[1], raw.wb_coeffs[2]];
    if wb.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        wb = [2.0, 1.0, 1.5];
    }
    // The least amplified channel at 1: whatever is full there is white, and the
    // others have some light to spare above it.
    let least = wb.iter().copied().fold(f32::MAX, f32::min);
    let wb = wb.map(|v| v / least);
    let gain = [0, 1, 2].map(|k| wb[k] / (white(k) - mean_black[k]).max(1.0));

    let xyz_to_cam = [Illuminant::D65, Illuminant::D55, Illuminant::Daylight, Illuminant::D50, Illuminant::Flash]
        .iter()
        .find_map(|i| raw.color_matrix.get(i))
        .or_else(|| raw.color_matrix.values().next())
        .filter(|m| m.len() >= 9)
        .map(|m| [[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]]);
    let matrix = xyz_to_cam.and_then(camera_to_srgb).unwrap_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);

    let data = raw.data;
    let have = match &data {
        RawImageData::Integer(v) => v.len(),
        RawImageData::Float(v) => v.len(),
    };
    if have < raw.width * raw.height * cpp {
        return Err("the RAW data is cut short".into());
    }
    Ok(Sensor { data, pitch: raw.width * cpp, cpp, x0, y0, w, h, cfa: pattern, black, gain, full: wb, matrix })
}

fn plain_reason(e: &str) -> String {
    if e.contains("HighEfficency") || e.contains("High") {
        "Nikon's high efficiency RAW can't be read yet".into()
    } else if e.contains("not supported") || e.contains("Unsupported") || e.contains("unsupported") {
        "this camera's RAW can't be read yet".into()
    } else {
        format!("the RAW data can't be read ({})", e.chars().take(120).collect::<String>())
    }
}

/// White-balanced camera colours to linear sRGB, with white kept white.
fn camera_to_srgb(xyz_to_cam: [[f32; 3]; 3]) -> Option<[[f32; 3]; 3]> {
    const SRGB_TO_XYZ: [[f32; 3]; 3] = [[0.412_456, 0.357_576, 0.180_437], [0.212_673, 0.715_152, 0.072_175], [0.019_334, 0.119_192, 0.950_304]];
    let mut m = color::mul3(&xyz_to_cam, &SRGB_TO_XYZ);
    for row in &mut m {
        let sum: f32 = row.iter().sum();
        if sum <= 0.0 {
            return None;
        }
        row.iter_mut().for_each(|v| *v /= sum);
    }
    color::invert(m)
}

impl Sensor {
    /// One row of the crop as roots of white-balanced light. For a filter pattern
    /// one value per pixel, for ready-made colours three.
    fn row(&self, y: usize, out: &mut [f32]) {
        let at = (self.y0 + y) * self.pitch + self.x0 * self.cpp;
        let r = (y & 1) * 2;
        let (g, b): ([f32; 3], [f32; 3]) = if self.cpp == 3 {
            (self.gain, [self.black[0], self.black[1], self.black[2]])
        } else {
            ([self.gain[self.cfa[r]], self.gain[self.cfa[r + 1]], 0.0], [self.black[r], self.black[r + 1], 0.0])
        };
        let n = if self.cpp == 3 { 3 } else { 2 };
        let one = |v: f32, k: usize| ((v - b[k]).max(0.0) * g[k]).sqrt();
        match &self.data {
            RawImageData::Integer(d) => {
                for (o, v) in out.chunks_mut(n).zip(d[at..at + self.w * self.cpp].chunks(n)) {
                    for (k, (o, v)) in o.iter_mut().zip(v).enumerate() {
                        *o = one(*v as f32, k);
                    }
                }
            }
            RawImageData::Float(d) => {
                for (o, v) in out.chunks_mut(n).zip(d[at..at + self.w * self.cpp].chunks(n)) {
                    for (k, (o, v)) in o.iter_mut().zip(v).enumerate() {
                        *o = one(*v, k);
                    }
                }
            }
        }
    }
}

/// Where a channel starts to count as full: a little below its limit, because the
/// last few steps before it are already bent.
const NEARLY: f32 = 0.97;

/// Full channels. What one would have read is worked out from the other two, plus
/// the usual difference between them around the bright spots of this photo (the
/// "opposed" method darktable uses). Works on roots of light, white balanced.
struct Highlights {
    full: [f32; 3],
    /// Usual difference of each channel to the other two where it is almost full.
    usual: [f32; 3],
}

impl Highlights {
    fn new(s: &Sensor, w: usize, h: usize, px: &[u16]) -> Self {
        let mut me = Self { full: s.full.map(f32::sqrt), usual: [0.0; 3] };
        // Blocks of 8x8 with a full channel in them or next to them.
        const B: usize = 8;
        let (bw, bh) = (w.div_ceil(B), h.div_ceil(B));
        let limit = me.full.map(|v| (v * NEARLY / TOP.sqrt() * 65535.0) as u16);
        let hit: Vec<[bool; 3]> = (0..bw * bh)
            .into_par_iter()
            .map(|i| {
                let (bx, by) = (i % bw * B, i / bw * B);
                let mut hit = [false; 3];
                for y in (by..(by + B).min(h)).step_by(2) {
                    for x in bx..(bx + B).min(w) {
                        let c = &px[(y * w + x) * 3..][..3];
                        for k in 0..3 {
                            hit[k] |= c[k] >= limit[k];
                        }
                    }
                }
                hit
            })
            .collect();
        let sums = (0..bw * bh)
            .into_par_iter()
            .map(|i| {
                let mut s = [[0.0f32; 2]; 3];
                let (bx, by) = (i % bw, i / bw);
                let mut close = [false; 3];
                for y in by.saturating_sub(1)..(by + 2).min(bh) {
                    for x in bx.saturating_sub(1)..(bx + 2).min(bw) {
                        for k in 0..3 {
                            close[k] |= hit[y * bw + x][k];
                        }
                    }
                }
                if close == [false; 3] {
                    return s;
                }
                for y in (by * B..(by * B + B).min(h)).step_by(2) {
                    for x in (bx * B..(bx * B + B).min(w)).step_by(2) {
                        let c = &px[(y * w + x) * 3..][..3];
                        let v = [0, 1, 2].map(|k| c[k] as f32 / 65535.0 * TOP.sqrt());
                        for k in 0..3 {
                            if close[k] && c[k] < limit[k] && v[k] > 0.45 * me.full[k] {
                                s[k][0] += v[k] - 0.5 * (v[(k + 1) % 3] + v[(k + 2) % 3]);
                                s[k][1] += 1.0;
                            }
                        }
                    }
                }
                s
            })
            .reduce(|| [[0.0; 2]; 3], |a, b| [0, 1, 2].map(|k| [a[k][0] + b[k][0], a[k][1] + b[k][1]]));
        me.usual = sums.map(|[s, n]| if n > 50.0 { s / n } else { 0.0 });
        me
    }

    #[inline(always)]
    fn fix(&self, c: [f32; 3]) -> [f32; 3] {
        let f = &self.full;
        if c[0] < f[0] * NEARLY && c[1] < f[1] * NEARLY && c[2] < f[2] * NEARLY {
            return c;
        }
        let near = [0, 1, 2].map(|k| color::smooth(NEARLY, 1.0, c[k] / f[k]));
        let mut out = c;
        for k in 0..3 {
            let guess = 0.5 * (c[(k + 1) % 3] + c[(k + 2) % 3]) + self.usual[k];
            out[k] = color::lerp(c[k], c[k].max(guess), near[k]);
        }
        // All three full: there is no colour left to know, so none is shown.
        let all = near[0].min(near[1]).min(near[2]);
        let top = out[0].max(out[1]).max(out[2]);
        out.map(|v| color::lerp(v, top, all))
    }
}

// ───────────────────────────────── half size ────────────────────────────────

/// Four sensor pixels (one red, two green, one blue) make one: no guessing, very
/// little noise, a quarter of the work. Enough for any picture up to half the
/// sensor's width, and what the camera match is fitted on. Codes, in the camera's
/// own colours.
fn half(s: &Sensor) -> (usize, usize, Vec<u16>) {
    let (w, h) = (s.w / 2, s.h / 2);
    let mut out = vec![0u16; w * h * 3];
    let to_code = 65535.0 / TOP.sqrt();
    out.par_chunks_mut(w * 3).enumerate().for_each_init(
        || (vec![0.0f32; s.w * s.cpp], vec![0.0f32; s.w * s.cpp]),
        |(a, b), (y, row)| {
            s.row(y * 2, a);
            s.row(y * 2 + 1, b);
            for (x, o) in row.chunks_exact_mut(3).enumerate() {
                let mut c = [0.0f32; 3];
                if s.cpp == 3 {
                    for (k, c) in c.iter_mut().enumerate() {
                        *c = 0.25 * (a[x * 6 + k] + a[x * 6 + 3 + k] + b[x * 6 + k] + b[x * 6 + 3 + k]);
                    }
                } else {
                    let v = [a[x * 2], a[x * 2 + 1], b[x * 2], b[x * 2 + 1]];
                    for (i, v) in v.iter().enumerate() {
                        c[s.cfa[i]] += if s.cfa[i] == 1 { 0.5 * v } else { *v };
                    }
                }
                for k in 0..3 {
                    o[k] = (c[k] * to_code + 0.5).min(65535.0) as u16;
                }
            }
        },
    );
    (w, h, out)
}

// ───────────────────────────────── full size ────────────────────────────────

/// Rows worked on at a time, and how far beyond them the filters look.
const BAND: usize = 64;
const REACH: usize = 12;

fn full(s: &Sensor, high: &Highlights, m: &[[f32; 3]; 3], noise: f32) -> Vec<u16> {
    let mut out = vec![0u16; s.w * s.h * 3];
    let done = |c: [f32; 3]| {
        let c = high.fix(c);
        color::mul(m, [c[0] * c[0], c[1] * c[1], c[2] * c[2]])
    };
    out.par_chunks_mut(s.w * 3 * BAND).enumerate().for_each_init(Band::default, |b, (n, rows)| {
        let y = n * BAND;
        if s.cpp == 3 {
            b.mosaic.resize(s.w * 3, 0.0);
            for (i, row) in rows.chunks_exact_mut(s.w * 3).enumerate() {
                s.row(y + i, &mut b.mosaic[..s.w * 3]);
                for (o, c) in row.chunks_exact_mut(3).zip(b.mosaic.chunks_exact(3)) {
                    let l = done([c[0], c[1], c[2]]);
                    for k in 0..3 {
                        o[k] = code(l[k]);
                    }
                }
            }
            return;
        }
        b.demosaic(s, y, rows.len() / (s.w * 3));
        b.quieten(noise);
        for (i, row) in rows.chunks_exact_mut(s.w * 3).enumerate() {
            let r = (i + REACH) * b.w + REACH;
            for (x, o) in row.chunks_exact_mut(3).enumerate() {
                let g = b.green[r + x];
                let l = done([(g + b.red[r + x]).max(0.0), g.max(0.0), (g + b.blue[r + x]).max(0.0)]);
                for k in 0..3 {
                    o[k] = code(l[k]);
                }
            }
        }
    });
    out
}

/// Working space for one band, kept between bands.
#[derive(Default)]
struct Band {
    w: usize,
    h: usize,
    mosaic: Vec<f32>,
    /// Green guessed along rows and along columns, then the difference to the
    /// colour actually measured there.
    along: Vec<f32>,
    down: Vec<f32>,
    /// How uneven those differences are nearby.
    rough_along: Vec<f32>,
    rough_down: Vec<f32>,
    green: Vec<f32>,
    /// Red and blue, less green.
    red: Vec<f32>,
    blue: Vec<f32>,
    spare: Vec<f32>,
    /// 0..1: how much the row direction is to be trusted.
    trust: Vec<f32>,
}

impl Band {
    fn demosaic(&mut self, s: &Sensor, y0: usize, rows: usize) {
        let (w, h) = (s.w + 2 * REACH, rows + 2 * REACH);
        (self.w, self.h) = (w, h);
        let n = w * h;
        for v in [
            &mut self.mosaic, &mut self.along, &mut self.down, &mut self.rough_along, &mut self.rough_down, &mut self.green,
            &mut self.red, &mut self.blue, &mut self.spare, &mut self.trust,
        ] {
            v.resize(n, 0.0);
        }
        // The rows and a margin, mirrored at the picture's borders so that the
        // filter pattern carries on unbroken.
        let mirror = |v: isize, n: usize| {
            let last = n as isize - 1;
            let v = if v < 0 { -v } else { v };
            (if v > last { 2 * last - v } else { v }) as usize
        };
        for y in 0..h {
            let sy = mirror(y0 as isize + y as isize - REACH as isize, s.h);
            let row = &mut self.mosaic[y * w..(y + 1) * w];
            s.row(sy, &mut row[REACH..REACH + s.w]);
            for x in 0..REACH {
                row[x] = row[2 * REACH - x];
                row[REACH + s.w + x] = row[REACH + s.w - 2 - x];
            }
        }
        let colour = |y: usize, x: usize| s.cfa[((y0 + y + REACH) & 1) * 2 + ((x + REACH) & 1)];
        debug_assert!(REACH % 2 == 0);
        let m = &self.mosaic;

        // Green along each direction. Where green was measured, both agree; the
        // difference to what was measured is what should change slowly.
        for y in 2..h - 2 {
            let green_first = colour(y, 0) == 1;
            let r = y * w;
            for x in 2..w - 2 {
                let i = r + x;
                if (x & 1 == 0) == green_first {
                    // Colour of the row's other pixels, guessed here to compare.
                    let v = 0.5 * (m[i - 1] + m[i + 1]) + 0.25 * (2.0 * m[i] - m[i - 2] - m[i + 2]);
                    let u = 0.5 * (m[i - w] + m[i + w]) + 0.25 * (2.0 * m[i] - m[i - 2 * w] - m[i + 2 * w]);
                    self.along[i] = v - m[i];
                    self.down[i] = u - m[i];
                } else {
                    let v = 0.5 * (m[i - 1] + m[i + 1]) + 0.25 * (2.0 * m[i] - m[i - 2] - m[i + 2]);
                    let u = 0.5 * (m[i - w] + m[i + w]) + 0.25 * (2.0 * m[i] - m[i - 2 * w] - m[i + 2 * w]);
                    self.along[i] = m[i] - v;
                    self.down[i] = m[i] - u;
                }
            }
        }
        // How much each direction's differences jump about, over 5x5 pixels.
        for y in 2..h - 4 {
            let r = y * w;
            for x in 2..w - 4 {
                let i = r + x;
                self.rough_along[i] = (self.along[i] - self.along[i + 1]).abs() + (self.along[i] - self.along[i + 2]).abs();
                self.rough_down[i] = (self.down[i] - self.down[i + w]).abs() + (self.down[i] - self.down[i + 2 * w]).abs();
            }
        }
        blur5(&mut self.rough_along, &mut self.spare, w, h, -1, 0);
        blur5(&mut self.rough_down, &mut self.spare, w, h, 0, -1);
        for i in 0..n {
            let (a, d) = (self.rough_along[i], self.rough_down[i]);
            let (a, d) = (a * a, d * d);
            self.trust[i] = (d * d + 1e-9) / (a * a + d * d + 2e-9);
        }

        // Green: the better direction's guess, or some of each.
        for y in 2..h - 2 {
            let green_first = colour(y, 0) == 1;
            let r = y * w;
            for x in 2..w - 2 {
                let i = r + x;
                if (x & 1 == 0) == green_first {
                    self.green[i] = m[i];
                } else {
                    let t = self.trust[i];
                    // Differences smoothed along the direction chosen.
                    let a = 0.5 * self.along[i] + 0.25 * (self.along[i - 1] + self.along[i + 1]);
                    let d = 0.5 * self.down[i] + 0.25 * (self.down[i - w] + self.down[i + w]);
                    let diff = d + (a - d) * t;
                    // Never outside what the neighbours saw by more than a little.
                    let lo = m[i - 1].min(m[i + 1]).min(m[i - w]).min(m[i + w]);
                    let hi = m[i - 1].max(m[i + 1]).max(m[i - w]).max(m[i + w]);
                    let slack = 0.35 * (hi - lo) + 0.004;
                    self.green[i] = (m[i] - diff).clamp(lo - slack, hi + slack);
                }
            }
        }
        // Red and blue as differences to green, first where they were measured,
        // then diagonally, then for the green pixels.
        for y in 3..h - 3 {
            let r = y * w;
            for x in 3..w - 3 {
                let i = r + x;
                match colour(y, x) {
                    0 => self.red[i] = m[i] - self.green[i],
                    2 => self.blue[i] = m[i] - self.green[i],
                    _ => {}
                }
            }
        }
        for y in 4..h - 4 {
            let r = y * w;
            for x in 4..w - 4 {
                let i = r + x;
                let c = colour(y, x);
                if c == 1 {
                    continue;
                }
                let p = if c == 0 { &mut self.blue } else { &mut self.red };
                let g = &self.green;
                // The two diagonals, the calmer one counting for more.
                let (a, b) = (p[i - w - 1] + p[i + w + 1], p[i - w + 1] + p[i + w - 1]);
                let da = (p[i - w - 1] - p[i + w + 1]).abs() + (g[i] - g[i - w - 1]).abs() + (g[i] - g[i + w + 1]).abs() + 1e-3;
                let db = (p[i - w + 1] - p[i + w - 1]).abs() + (g[i] - g[i - w + 1]).abs() + (g[i] - g[i + w - 1]).abs() + 1e-3;
                p[i] = 0.5 * (a * db + b * da) / (da + db);
            }
        }
        for y in 5..h - 5 {
            let r = y * w;
            for x in 5..w - 5 {
                let i = r + x;
                if colour(y, x) == 1 {
                    let t = self.trust[i];
                    for p in [&mut self.red, &mut self.blue] {
                        let (a, d) = (0.5 * (p[i - 1] + p[i + 1]), 0.5 * (p[i - w] + p[i + w]));
                        p[i] = d + (a - d) * t;
                    }
                }
            }
        }
        // False colour in fine patterns: a lone odd difference gives way to the
        // middle one of its neighbours.
        median3(&mut self.red, &mut self.spare, w, h);
        median3(&mut self.blue, &mut self.spare, w, h);
    }
}

impl Band {
    /// Coloured specks out, and the finest of the brightness ones, both only as far
    /// as this photo's own noise goes: a clean photo loses nothing.
    fn quieten(&mut self, noise: f32) {
        if noise < 5e-4 {
            return;
        }
        let (w, h) = (self.w, self.h);
        for (step, t) in [(1usize, 3.2f32), (2, 1.8)] {
            for p in [&mut self.red, &mut self.blue] {
                calm(p, &mut self.spare, &mut self.trust, w, h, step, t * noise);
            }
        }
        calm(&mut self.green, &mut self.spare, &mut self.trust, w, h, 1, 0.9 * noise);
    }
}

/// Differences to the surroundings fainter than `t` go, stronger ones stay, with
/// no seam between.
fn calm(v: &mut [f32], a: &mut [f32], soft: &mut [f32], w: usize, h: usize, step: usize, t: f32) {
    let e = 2 * step;
    for (o, i) in a.chunks_exact_mut(w).zip(v.chunks_exact(w)) {
        for x in e..w - e {
            o[x] = 0.375 * i[x] + 0.25 * (i[x - step] + i[x + step]) + 0.0625 * (i[x - e] + i[x + e]);
        }
    }
    for y in e..h - e {
        let row = |y: usize| &a[y * w..(y + 1) * w];
        let (c, u, d, uu, dd) = (row(y), row(y - step), row(y + step), row(y - e), row(y + e));
        for (x, o) in soft[y * w..(y + 1) * w].iter_mut().enumerate() {
            *o = 0.375 * c[x] + 0.25 * (u[x] + d[x]) + 0.0625 * (uu[x] + dd[x]);
        }
    }
    let t2 = t * t;
    for y in e..h - e {
        for (v, s) in v[y * w + e..(y + 1) * w - e].iter_mut().zip(&soft[y * w + e..]) {
            let d = *v - s;
            *v = s + d * (d * d / (d * d + t2));
        }
    }
}

/// How noisy the green channel is, in roots of light, from the half-size picture:
/// the usual difference between a pixel and its two neighbours where nothing else
/// is going on. In roots, the noise of light itself is the same everywhere.
fn noise_of(w: usize, h: usize, px: &[u16]) -> f32 {
    let mut blocks: Vec<f32> = (0..(h / 32) * (w / 32))
        .into_par_iter()
        .filter_map(|i| {
            let (x0, y0) = (i % (w / 32) * 32 + 8, i / (w / 32) * 32 + 8);
            let (mut s, mut n) = (0.0f32, 0.0f32);
            for y in (y0..y0 + 16).step_by(2) {
                for x in x0..x0 + 16 {
                    let at = |x: usize| px[(y * w + x) * 3 + 1] as f32;
                    let v = at(x);
                    if !(2500.0..31000.0).contains(&v) {
                        return None;
                    }
                    let d = v - 0.5 * (at(x - 1) + at(x + 1));
                    s += d * d;
                    n += 1.0;
                }
            }
            Some((s / n).sqrt())
        })
        .collect();
    if blocks.len() < 40 {
        return 0.0;
    }
    // The calmest tenth of the photo has nothing in it but noise.
    let at = blocks.len() / 10;
    let calm = *blocks.select_nth_unstable_by(at, f32::total_cmp).1;
    // Two greens were averaged (x sqrt 2), and three samples compared (/ sqrt 1.5).
    calm * 1.155 / 65535.0 * TOP.sqrt()
}

/// A 5x5 mean with a gentle slope to its sides. `dx`, `dy` shift it so that it is
/// centred on differences taken towards the next pixels.
fn blur5(v: &mut [f32], t: &mut [f32], w: usize, h: usize, dx: isize, dy: isize) {
    for y in 0..h {
        let (i, o) = (&v[y * w..(y + 1) * w], &mut t[y * w..(y + 1) * w]);
        o.fill(0.0);
        for x in 3..w - 3 {
            let c = (x as isize + dx) as usize;
            o[x] = i[c] + 0.8 * (i[c - 1] + i[c + 1]) + 0.4 * (i[c - 2] + i[c + 2]);
        }
    }
    for y in 3..h - 3 {
        let c = (y as isize + dy) as usize;
        let row = |k: usize| &t[k * w..(k + 1) * w];
        let (a, b, m, d, e) = (row(c - 2), row(c - 1), row(c), row(c + 1), row(c + 2));
        for (x, o) in v[y * w..(y + 1) * w].iter_mut().enumerate() {
            *o = m[x] + 0.8 * (b[x] + d[x]) + 0.4 * (a[x] + e[x]);
        }
    }
}

/// Middle of the 3x3 neighbourhood, whole rows at a time so the processor does
/// several pixels at once.
fn median3(v: &mut [f32], t: &mut [f32], w: usize, h: usize) {
    t.copy_from_slice(v);
    let sort = |a: &mut f32, b: &mut f32| {
        let (x, y) = (a.min(*b), a.max(*b));
        (*a, *b) = (x, y);
    };
    for y in 1..h - 1 {
        let (a, b, c) = (&t[(y - 1) * w..y * w], &t[y * w..(y + 1) * w], &t[(y + 1) * w..(y + 2) * w]);
        let o = &mut v[y * w + 1..(y + 1) * w - 1];
        for (x, o) in o.iter_mut().enumerate() {
            let mut p = [a[x], a[x + 1], a[x + 2], b[x], b[x + 1], b[x + 2], c[x], c[x + 1], c[x + 2]];
            let mut s = |i: usize, j: usize| {
                let (mut x, mut y) = (p[i], p[j]);
                sort(&mut x, &mut y);
                (p[i], p[j]) = (x, y);
            };
            s(1, 2);
            s(4, 5);
            s(7, 8);
            s(0, 1);
            s(3, 4);
            s(6, 7);
            s(1, 2);
            s(4, 5);
            s(7, 8);
            s(0, 3);
            s(5, 8);
            s(4, 7);
            s(3, 6);
            s(1, 4);
            s(2, 5);
            s(4, 7);
            s(4, 2);
            s(6, 4);
            s(4, 2);
            *o = p[4];
        }
    }
}

// ──────────────────────────────── putting it together ───────────────────────

type Jpeg = (usize, usize, Vec<u8>);

/// Our picture may differ from the camera's by this much (ΔE2000, on average) and
/// no more. Files that are read right stay under 5; one read wrong, such as a kind
/// of DNG the library misunderstands, is far beyond. That one must never be shown,
/// let alone exported in place of the RAW: the camera's JPEG is used.
const STRANGE: f32 = 9.0;

fn open_sensor(path: &Path, bytes: Arc<Vec<u8>>, size: Size, camera: impl FnOnce() -> Option<Jpeg> + Send, turn: u16) -> Result<Opened, String> {
    let clock = Clock::new();
    let (s, camera) = rayon::join(|| read_sensor(path, bytes), camera);
    let s = s?;
    clock.tell("read");
    let (hw, hh, mut small) = half(&s);
    let high = Highlights::new(&s, hw, hh, &small);
    small.par_chunks_mut(3 * 4096).for_each(|c| {
        let k = TOP.sqrt() / 65535.0;
        for p in c.chunks_exact_mut(3) {
            let o = high.fix([p[0] as f32 * k, p[1] as f32 * k, p[2] as f32 * k]);
            for (p, o) in p.iter_mut().zip(o) {
                *p = (o / k + 0.5).min(65535.0) as u16;
            }
        }
    });
    let noise = noise_of(hw, hh, &small);
    clock.tell("half");
    let (matrix, mut rendering, error) = match camera.map(|j| match_camera(hw, hh, &small, &s.matrix, &j)) {
        Some(m) => (color::mul3(&m.matrix, &s.matrix), m.rendering, Some(m.error).filter(|e| e.is_finite())),
        None => (s.matrix, plain_rendering(), None),
    };
    if error.is_some_and(|e| e > STRANGE) {
        return Err("the RAW data doesn't match the camera's own picture".into());
    }
    // The curve is steepest in the shadows; in JPEG values the noise is about this.
    rendering.noise = noise * 0.9;
    clock.tell("match");
    let edge_full = s.w.max(s.h);
    let quick = match size {
        Size::Full => None,
        Size::Edge(e) => Some(e).filter(|e| *e <= hw.max(hh)),
        Size::Quick(e) => Some(e),
    };
    let (w, h, px) = match quick {
        Some(e) => {
            let (nw, nh) = fit(hw, hh, e);
            (nw, nh, through(shrink_codes(small, hw, hh, nw, nh), &matrix))
        }
        None => {
            drop(small);
            let px = full(&s, &high, &matrix, noise);
            let (w, h) = (s.w, s.h);
            drop(s);
            let (nw, nh) = size.edge().map_or((w, h), |e| fit(w, h, e));
            (nw, nh, shrink_codes(px, w, h, nw, nh))
        }
    };
    clock.tell("pixels");
    let (px, w, h) = if turn > 1 { upright(&px, w, h, 3, turn) } else { (px, w, h) };
    let picture = Picture::new(w, h, px, Some(Arc::new(rendering)), edge_full);
    clock.tell("picture");
    Ok(Opened { picture, note: None, match_error: error, took: clock.text.into_inner() })
}

/// Where the time went, for the log.
struct Clock {
    last: std::cell::Cell<std::time::Instant>,
    text: std::cell::RefCell<String>,
}
impl Clock {
    fn new() -> Self {
        Self { last: std::cell::Cell::new(std::time::Instant::now()), text: Default::default() }
    }
    fn tell(&self, what: &str) {
        let now = std::time::Instant::now();
        *self.text.borrow_mut() += &format!("{what}={}ms ", (now - self.last.replace(now)).as_millis());
    }
}

const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn through(mut px: Vec<u16>, m: &[[f32; 3]; 3]) -> Vec<u16> {
    px.par_chunks_mut(3 * 4096).for_each(|c| {
        for p in c.chunks_exact_mut(3) {
            let l = color::mul(m, [light(p[0]), light(p[1]), light(p[2])]);
            for k in 0..3 {
                p[k] = code(l[k]);
            }
        }
    });
    px
}

// ───────────────────────────────── camera match ─────────────────────────────

struct Matched {
    matrix: [[f32; 3]; 3],
    rendering: Rendering,
    error: f32,
}

/// A camera's usual curve: sensor light (1 = full) to a JPEG's value, before it
/// is fitted to a photo. The average of the curves fitted on test photos.
const USUAL: [(f32, f32); 10] = [
    (0.0, 0.0),
    (0.05, 0.035),
    (0.1, 0.12),
    (0.2, 0.33),
    (0.3, 0.52),
    (0.4, 0.675),
    (0.55, 0.82),
    (0.7, 0.91),
    (0.85, 0.965),
    (1.0, 1.0),
];

/// Steps of [`Rendering::tone`].
const TONE: usize = 1024;

fn usual_tone(stretch: f32) -> Vec<f32> {
    let c = color::Curve::new(&USUAL.map(|(x, y)| (x, y)));
    // Codes run to TOP times white.
    (0..=TONE).map(|i| c.at((i as f32 / TONE as f32 * TOP.sqrt() * stretch).min(1.0)).clamp(0.0, 1.0)).collect()
}

/// For a RAW without a picture of the camera's to go by.
fn plain_rendering() -> Rendering {
    Rendering { tone: usual_tone(1.0), corr: vec![[0.0; 3]; CORR * CORR * CORR], noise: 0.0 }
}

/// One patch of the photo, seen by the sensor and in the camera's JPEG.
#[derive(Clone, Copy)]
struct Patch {
    /// Linear sRGB from the sensor.
    raw: [f32; 3],
    /// The JPEG's values.
    jpg: [f32; 3],
    /// How far this patch is to be trusted: even ones more than busy ones.
    weight: f32,
}

fn patches(w: usize, h: usize, px: &[u16], to_srgb: &[[f32; 3]; 3], j: &Jpeg) -> Vec<Patch> {
    let (jw, jh, rgb) = j;
    // The same shape, or the camera cut its picture differently.
    let (a, b) = (w as f32 / h as f32, *jw as f32 / *jh as f32);
    if (a / b - 1.0).abs() > 0.02 {
        return Vec::new();
    }
    let (gw, gh) = fit(w, h, (jw.max(jh) / 2).min(300));
    let table: Vec<f32> = (0..256).map(|v| v as f32 / 255.0).collect();
    (0..gh)
        .into_par_iter()
        .flat_map_iter(|y| {
            let table = &table;
            (0..gw).filter_map(move |x| {
                let span = |i: usize, n: usize, g: usize| (i * n / g, ((i + 1) * n / g).max(i * n / g + 1));
                let ((x0, x1), (y0, y1)) = (span(x, *jw, gw), span(y, *jh, gh));
                let (mut m, mut v, mut n) = ([0.0f32; 3], 0.0f32, 0.0f32);
                for yy in y0..y1 {
                    for xx in x0..x1 {
                        let i = (yy * jw + xx) * 3;
                        for k in 0..3 {
                            let c = table[rgb[i + k] as usize];
                            m[k] += c;
                            v += c * c;
                        }
                        n += 1.0;
                    }
                }
                let m = m.map(|c| c / n);
                let var = v / n / 3.0 - (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]) / 3.0;
                // The spread within the patch, less the spread between its channels.
                let mean = (m[0] + m[1] + m[2]) / 3.0;
                let tint = m.iter().map(|c| (c - mean).powi(2)).sum::<f32>() / 3.0;
                let busy = (var - tint).abs().max(0.0) + 1e-5;
                let ((x0, x1), (y0, y1)) = (span(x, w, gw), span(y, h, gh));
                let (mut r, mut n) = ([0.0f32; 3], 0.0f32);
                for yy in y0..y1 {
                    for xx in x0..x1 {
                        let i = (yy * w + xx) * 3;
                        for k in 0..3 {
                            r[k] += px[i + k] as f32;
                        }
                        n += 1.0;
                    }
                }
                // Nothing at all was recorded here: the empty rim of a panorama.
                if r.iter().all(|c| *c == 0.0) {
                    return None;
                }
                // Mean of the roots, like the JPEG's mean of its values.
                let r = color::mul(to_srgb, r.map(|c| light((c / n) as u16)));
                let weight = 1.0 / (1.0 + busy / 0.000_6);
                Some(Patch { raw: r, jpg: m, weight })
            })
        })
        .collect()
}

fn match_camera(w: usize, h: usize, px: &[u16], to_srgb: &[[f32; 3]; 3], j: &Jpeg) -> Matched {
    let p = patches(w, h, px, to_srgb, j);
    let none = || Matched { matrix: IDENTITY, rendering: plain_rendering(), error: f32::NAN };
    if p.len() < 500 {
        return none();
    }
    let mut tone = fit_tone(&p, &IDENTITY);
    let mut m = IDENTITY;
    for _ in 0..3 {
        m = fit_matrix(&p, &tone, &m);
        tone = fit_tone(&p, &m);
    }
    let r = Rendering { tone, corr: vec![[0.0; 3]; CORR * CORR * CORR], noise: 0.0 };
    let corr = fit_corr(&p, &m, &r);
    let r = Rendering { corr, ..r };
    let some: Vec<&Patch> = p.iter().step_by(7).collect();
    let e: f32 = some.par_iter().map(|q| color::delta_e(color::decode3(rendered(&r, &m, q.raw)), color::decode3(q.jpg))).sum();
    Matched { matrix: m, rendering: r, error: e / some.len() as f32 }
}

fn toned(tone: &[f32], v: f32) -> f32 {
    let x = (v.max(0.0) / TOP).sqrt().min(1.0) * TONE as f32;
    let i = (x as usize).min(TONE - 1);
    color::lerp(tone[i], tone[i + 1], x - i as f32)
}

fn rendered(r: &Rendering, m: &[[f32; 3]; 3], raw: [f32; 3]) -> [f32; 3] {
    r.correct(color::mul(m, raw).map(|v| toned(&r.tone, v)))
}

/// The curve that takes the sensor's light to the JPEG's values, channel by
/// channel, from every patch. The usual curve is stretched to the exposure, then
/// bent to what is measured; where the photo has no such brightness the usual
/// curve's shape is what remains.
fn fit_tone(p: &[Patch], m: &[[f32; 3]; 3]) -> Vec<f32> {
    let pairs: Vec<(f32, f32, f32)> = p
        .iter()
        .flat_map(|q| {
            let r = color::mul(m, q.raw);
            let mean = (q.jpg[0] + q.jpg[1] + q.jpg[2]) / 3.0;
            let tint = q.jpg.iter().map(|c| (c - mean).abs()).fold(0.0, f32::max);
            // Greys say most about a curve; strong colours are the matrix's business.
            let w = q.weight / (1.0 + (tint / 0.10).powi(2));
            [0, 1, 2].map(|k| ((r[k].max(0.0) / TOP).sqrt(), q.jpg[k], w))
        })
        .collect();
    // Best stretch of the usual curve.
    let best = (0..60)
        .into_par_iter()
        .map(|i| {
            let s = 0.45 * 1.035f32.powi(i);
            let t = usual_tone(s);
            let miss = |(x, y, w): &(f32, f32, f32)| if *y < 0.97 { w * (look(&t, *x) - y).abs().min(0.15) } else { 0.0 };
            (pairs.iter().step_by(13).map(miss).sum::<f32>(), s)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(1.0, |b| b.1);
    let usual = usual_tone(best);
    // What is left over, by brightness.
    const BINS: usize = 128;
    let mut sum = [0.0f64; BINS];
    let mut weight = [0.0f64; BINS];
    let mut full = [0.0f64; BINS];
    let mut all = [0.0f64; BINS];
    let top = TOP.sqrt();
    for (x, y, w) in &pairs {
        // Bins over the roots up to 1.25 x white.
        let b = ((x * top / 1.25) * BINS as f32) as usize;
        if b >= BINS {
            continue;
        }
        all[b] += *w as f64;
        if *y >= 0.985 {
            full[b] += *w as f64;
            continue;
        }
        let d = (y - look(&usual, *x)).clamp(-0.25, 0.25);
        sum[b] += (d * w) as f64;
        weight[b] += *w as f64;
    }
    // Brightness at which the JPEG was already white.
    let white = (0..BINS).find(|b| all[*b] > 3.0 && full[*b] / all[*b] > 0.7 && (*b..BINS).all(|c| all[c] < 3.0 || full[c] / all[c] > 0.5));
    let total: f64 = weight.iter().sum();
    let smooth = |x: f32| {
        let (mut s, mut w) = (0.0f64, 0.0f64);
        for b in 0..BINS {
            let d = (b as f32 + 0.5 - x) / 2.2;
            if d.abs() < 4.0 {
                let k = (-0.5 * d * d).exp() as f64;
                s += k * sum[b];
                w += k * weight[b];
            }
        }
        (s / (w + total * 2e-5 + 1e-9)) as f32
    };
    let mut tone: Vec<f32> = (0..=TONE)
        .map(|i| {
            let x = i as f32 / TONE as f32;
            let b = x * top / 1.25 * BINS as f32;
            usual[i] + smooth(b.min(BINS as f32 - 0.5))
        })
        .collect();
    if let Some(b) = white {
        // Reach white there, coming in from a little before.
        let at = (b as f32 + 0.5) / BINS as f32 * 1.25 / top * TONE as f32;
        let from = at * 0.86;
        let y0 = tone[(from as usize).min(TONE)];
        for (i, t) in tone.iter_mut().enumerate() {
            let x = (i as f32 - from) / (at - from);
            if x > 0.0 {
                let x = x.min(1.0);
                *t = t.max(color::lerp(y0, 1.0, x * (2.0 - x)));
            }
        }
    }
    // It has to rise all the way.
    tone[0] = 0.0;
    let mut last = 0.0;
    for t in &mut tone {
        *t = t.clamp(last, 1.0);
        last = *t;
    }
    tone
}

fn look(t: &[f32], x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0) * TONE as f32;
    let i = (x as usize).min(TONE - 1);
    color::lerp(t[i], t[i + 1], x - i as f32)
}

/// The colour matrix that brings the sensor's colours closest to the JPEG's, with
/// the tone curve taken back out of the JPEG first.
fn fit_matrix(p: &[Patch], tone: &[f32], now: &[[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let back = |y: f32| {
        let i = tone.partition_point(|t| *t < y).clamp(1, TONE);
        let (a, b) = (tone[i - 1], tone[i]);
        let x = (i - 1) as f32 + if b > a { (y - a) / (b - a) } else { 0.0 };
        let r = x / TONE as f32;
        r * r * TOP
    };
    // Weighted least squares for each output row, held near what it was.
    let mut ata = [[0.0f64; 3]; 3];
    let mut atb = [[0.0f64; 3]; 3];
    let mut total = 0.0f64;
    for q in p {
        if q.jpg.iter().any(|v| !(0.02..0.97).contains(v)) {
            continue;
        }
        let want = q.jpg.map(back);
        let y = color::luma(want) + 0.02;
        let got = color::mul(now, q.raw);
        let miss = (0..3).map(|k| (got[k] - want[k]).abs()).fold(0.0, f32::max) / y;
        // Patches that don't fit at all (a moving leaf, a lit edge) count less.
        let w = (q.weight / (y * y) / (1.0 + (miss / 0.25).powi(2))) as f64;
        for a in 0..3 {
            for b in 0..3 {
                ata[a][b] += w * (q.raw[a] * q.raw[b]) as f64;
                atb[a][b] += w * (want[a] * q.raw[b]) as f64;
            }
        }
        total += w * (y * y) as f64;
    }
    if total <= 0.0 {
        return *now;
    }
    let hold = total * 0.004;
    for a in 0..3 {
        ata[a][a] += hold;
        for b in 0..3 {
            atb[a][b] += hold * (a == b) as u8 as f64;
        }
    }
    let Some(inv) = color::invert(ata.map(|r| r.map(|v| (v / total) as f32))) else { return *now };
    let atb = atb.map(|r| r.map(|v| (v / total) as f32));
    let mut m = [[0.0f32; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            m[r][c] = (0..3).map(|k| atb[r][k] * inv[k][c]).sum();
        }
    }
    // Something is wrong with the pair if this is far from doing nothing.
    let sane = (0..3).all(|r| (0..3).all(|c| if r == c { (0.5..2.0).contains(&m[r][c]) } else { m[r][c].abs() < 0.7 }));
    if sane {
        m
    } else {
        *now
    }
}

/// What is still different, as an offset for each region of colour: smooth, and
/// nothing where the photo has no such colour.
fn fit_corr(p: &[Patch], m: &[[f32; 3]; 3], r: &Rendering) -> Vec<[f32; 3]> {
    const FINE: usize = 33;
    let n = CORR * CORR * CORR;
    let mut corr = vec![[0.0f32; 3]; n];
    let plain: Vec<[f32; 3]> = p.par_iter().map(|q| color::mul(m, q.raw).map(|v| toned(&r.tone, v))).collect();
    for width in [0.26f32, 0.13, 0.08] {
        // Gather the patches on a fine grid first: 50,000 become a few hundred.
        let mut cells = vec![([0.0f32; 3], [0.0f32; 3], 0.0f32); FINE * FINE * FINE];
        let now = Rendering { tone: Vec::new(), corr: corr.clone(), noise: 0.0 };
        for (q, c) in p.iter().zip(&plain) {
            if q.jpg.iter().all(|v| *v > 0.985) {
                continue;
            }
            let have = now.correct(*c);
            let d = [0, 1, 2].map(|k| (q.jpg[k] - have[k]).clamp(-0.2, 0.2));
            let i = c.map(|v| (v * (FINE - 1) as f32 + 0.5) as usize);
            let cell = &mut cells[i[0] + FINE * (i[1] + FINE * i[2])];
            for k in 0..3 {
                cell.0[k] += q.weight * c[k];
                cell.1[k] += q.weight * d[k];
            }
            cell.2 += q.weight;
        }
        let cells: Vec<_> = cells
            .into_iter()
            .filter(|c| c.2 > 0.0)
            // A big plain area must not outvote everything else.
            .map(|(c, d, w)| (c.map(|v| v / w), d.map(|v| v / w), w.min(200.0).sqrt()))
            .collect();
        let step: Vec<[f32; 3]> = (0..n)
            .into_par_iter()
            .map(|i| {
                let at = [i % CORR, i / CORR % CORR, i / (CORR * CORR)].map(|v| v as f32 / (CORR - 1) as f32);
                let (mut s, mut w) = ([0.0f32; 3], 1.5f32);
                for (c, d, cw) in &cells {
                    let dist = (0..3).map(|k| (c[k] - at[k]).powi(2)).sum::<f32>() / (width * width);
                    if dist < 9.0 {
                        let k = cw * (-0.5 * dist).exp();
                        for a in 0..3 {
                            s[a] += k * d[a];
                        }
                        w += k;
                    }
                }
                s.map(|v| v / w)
            })
            .collect();
        for (c, s) in corr.iter_mut().zip(step) {
            for k in 0..3 {
                c[k] += s[k];
            }
        }
    }
    // Pure white and black stay exactly that.
    corr[0] = [0.0; 3];
    corr[n - 1] = [0.0; 3];
    corr
}

/// The same for a photo that is not a RAW: every pixel, or shrunk to `edge`.
/// `rgb` is 8 bits a channel and already upright; `profile` says what colours
/// they are when they aren't sRGB.
pub fn from_rgb(rgb: Vec<u8>, w: usize, h: usize, edge: Option<usize>, profile: Option<&Profile>) -> Picture {
    let (nw, nh) = edge.map_or((w, h), |e| fit(w, h, e));
    if let Some(p) = profile {
        let mut px = vec![0u16; rgb.len()];
        px.par_chunks_mut(3 * 4096).zip(rgb.par_chunks(3 * 4096)).for_each(|(o, i)| {
            for (o, i) in o.chunks_exact_mut(3).zip(i.chunks_exact(3)) {
                let l = color::mul(&p.to_srgb, [0, 1, 2].map(|k| p.curve[k][i[k] as usize]));
                for k in 0..3 {
                    o[k] = code(l[k].min(1.0));
                }
            }
        });
        return Picture::new(nw, nh, shrink_codes(px, w, h, nw, nh), None, w.max(h));
    }
    if (nw, nh) == (w, h) {
        return Picture::from_srgb(w, h, &rgb, w.max(h));
    }
    // Shrunk as 16-bit codes, so a smooth sky gains steps instead of losing them.
    let table: Vec<u16> = (0..256).map(|v| code(color::decode(v as f32 / 255.0))).collect();
    let px: Vec<u16> = rgb.par_iter().with_min_len(1 << 16).map(|v| table[*v as usize]).collect();
    drop(rgb);
    Picture::new(nw, nh, shrink_codes(px, w, h, nw, nh), None, w.max(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sensor filled from a picture, so the answer is known.
    fn sensor(w: usize, h: usize, cfa: [usize; 4], f: impl Fn(usize, usize) -> [f32; 3]) -> Sensor {
        let mut d = vec![0u16; w * h];
        for y in 0..h {
            for x in 0..w {
                d[y * w + x] = (f(x, y)[cfa[(y & 1) * 2 + (x & 1)]].clamp(0.0, 1.0) * 16000.0 + 0.5) as u16;
            }
        }
        Sensor {
            data: RawImageData::Integer(d),
            pitch: w,
            cpp: 1,
            x0: 0,
            y0: 0,
            w,
            h,
            cfa,
            black: [0.0; 4],
            gain: [1.0 / 16000.0; 3],
            full: [1.0; 3],
            matrix: IDENTITY,
        }
    }

    fn whole(s: &Sensor) -> Vec<u16> {
        let (w, h, small) = half(s);
        full(s, &Highlights::new(s, w, h, &small), &IDENTITY, 0.0)
    }

    fn worst(s: &Sensor, px: &[u16], f: impl Fn(usize, usize) -> [f32; 3]) -> f32 {
        let mut e = 0.0f32;
        for y in 6..s.h - 6 {
            for x in 6..s.w - 6 {
                let want = f(x, y);
                for k in 0..3 {
                    let got = light(px[(y * s.w + x) * 3 + k]);
                    e = e.max((got.sqrt() - want[k].sqrt()).abs());
                }
            }
        }
        e
    }

    #[test]
    fn plain_colours_and_slopes_come_back_exactly() {
        for cfa in [[0, 1, 1, 2], [2, 1, 1, 0], [1, 0, 2, 1], [1, 2, 0, 1]] {
            let flat = |_: usize, _: usize| [0.3, 0.5, 0.1];
            let s = sensor(90, 150, cfa, flat);
            assert!(worst(&s, &whole(&s), flat) < 2e-3, "{cfa:?}");
            let slope = |x: usize, y: usize| [0.2 + x as f32 * 0.004, 0.3 + y as f32 * 0.003, 0.25];
            let s = sensor(90, 150, cfa, slope);
            let e = worst(&s, &whole(&s), slope);
            assert!(e < 8e-3, "{cfa:?} {e}");
        }
    }

    /// Fine grey stripes are where bad demosaicing turns into coloured mazes.
    #[test]
    fn stripes_stay_grey() {
        for (dx, dy) in [(1.0f32, 0.0f32), (0.0, 1.0), (0.7, 0.7)] {
            let f = move |x: usize, y: usize| [0.35 + 0.2 * ((x as f32 * dx + y as f32 * dy) * 1.7).sin(); 3];
            let s = sensor(128, 128, [0, 1, 1, 2], f);
            let px = whole(&s);
            let mut tint = 0.0f64;
            for c in px.chunks_exact(3) {
                let r = c.iter().max().unwrap() - c.iter().min().unwrap();
                tint += r as f64 / 65535.0;
            }
            let mean = tint / (128.0 * 128.0);
            assert!(mean < 0.012, "stripes {dx},{dy}: {mean}");
        }
    }

    #[test]
    fn full_highlights_are_white() {
        let mut s = sensor(64, 64, [0, 1, 1, 2], |_, _| [1.0, 1.0, 1.0]);
        // Red and blue amplified, as in daylight: untreated this is pink.
        s.gain = [2.0 / 16000.0, 1.0 / 16000.0, 1.5 / 16000.0];
        s.full = [2.0, 1.0, 1.5];
        let px = whole(&s);
        let c = &px[(32 * 64 + 32) * 3..][..3];
        assert!(c.iter().max().unwrap() - c.iter().min().unwrap() < 400, "{c:?}");
    }

    #[test]
    fn turning_matches_exif() {
        // 3 wide, 2 high: 0 1 2 / 3 4 5
        let px = [0u8, 1, 2, 3, 4, 5];
        assert_eq!(upright(&px, 3, 2, 1, 1).0, px);
        assert_eq!(upright(&px, 3, 2, 1, 3).0, [5, 4, 3, 2, 1, 0]);
        assert_eq!(upright(&px, 3, 2, 1, 6), (vec![3, 0, 4, 1, 5, 2], 2, 3));
        assert_eq!(upright(&px, 3, 2, 1, 8), (vec![2, 5, 1, 4, 0, 3], 2, 3));
        assert_eq!(upright(&px, 3, 2, 1, 2).0, [2, 1, 0, 5, 4, 3]);
    }

    /// A made-up camera: a curve and a little cross-talk. The fit has to find it.
    #[test]
    fn the_camera_match_finds_the_camera() {
        let (w, h) = (300, 200);
        let mut px = Vec::with_capacity(w * h * 3);
        let mut jpg = Vec::with_capacity(w * h * 3);
        let curve = |v: f32| color::encode((v * 1.3).min(1.0)).powf(1.15);
        for y in 0..h {
            for x in 0..w {
                let l = (x as f32 / w as f32).powi(2) * 0.9 + 0.002;
                let t = y as f32 / h as f32 * 6.0;
                let c = [l * (1.0 + 0.25 * t.sin()), l, l * (1.0 + 0.25 * t.cos())];
                px.extend(c.map(code));
                let s = [1.12 * c[0] - 0.12 * c[1], 1.08 * c[1] - 0.08 * c[2], 1.1 * c[2] - 0.1 * c[1]];
                jpg.extend(s.map(|v| (curve(v.max(0.0)) * 255.0 + 0.5) as u8));
            }
        }
        let m = match_camera(w, h, &px, &IDENTITY, &(w, h, jpg));
        assert!(m.error < 1.2, "{}", m.error);
        assert!(m.rendering.tone.windows(2).all(|t| t[0] <= t[1]));
    }
}
