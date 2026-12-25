//! The photo engine: a picture and a set of sliders in, finished pixels out.
//!
//! Nothing here knows about files, Tauri or the catalog. `docs/design/develop.md`
//! explains the why; the shape is:
//!
//! 1. **Local light** ([`Local`]): highlights, shadows, clarity and dehaze need to
//!    know what is around a pixel. That is worked out once per picture on a small
//!    grid with an edge-keeping (guided) filter and then followed by every pixel,
//!    so a face against the sky gets no halo. It ends in one gain per pixel.
//! 2. **One curve per channel**: exposure and white balance, in linear light, with
//!    a shoulder that rolls highlights off instead of cutting them.
//! 3. **One 33x33x33 table** for everything else that depends only on the colour:
//!    contrast, whites, blacks, saturation, vibrance and the look.
//! 4. **Finish**: sharpening, grain and dithering down to 8 bits.
//!
//! Every radius is a fraction of the picture, never a number of pixels, so a
//! 1600 px preview and the 6000 px export show the same thing.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::color::{self, Curve};
use crate::frame::Frame;
use crate::looks::{self, Look};

/// Every setting of one photo. All zero (and no look) means "as it came".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Develop {
    /// Version of the engine these numbers were made for.
    pub v: u32,
    /// A look's id from [`looks::LOOKS`], or none.
    pub look: Option<String>,
    /// How much of the look, 0..1.
    pub amount: f32,
    /// Stops of light, -5..5.
    pub exposure: f32,
    // From here on -100..100.
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    pub temp: f32,
    pub tint: f32,
    pub vibrance: f32,
    pub saturation: f32,
    pub clarity: f32,
    pub dehaze: f32,
    pub vignette: f32,
    // From here on 0..100.
    pub sharpen: f32,
    pub noise: f32,
    pub grain: f32,
    /// Auto chose the light and colour, and nobody has moved them since. Only for
    /// saying so on screen: it changes nothing about the picture.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
    /// Turned, straightened and cropped. The engine itself never looks at it: the
    /// picture it gets has been through [`Frame::of`] already.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
}

pub const VERSION: u32 = 1;

impl Default for Develop {
    fn default() -> Self {
        Self {
            v: VERSION,
            look: None,
            amount: 1.0,
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            temp: 0.0,
            tint: 0.0,
            vibrance: 0.0,
            saturation: 0.0,
            clarity: 0.0,
            dehaze: 0.0,
            vignette: 0.0,
            sharpen: 0.0,
            noise: 0.0,
            grain: 0.0,
            auto: false,
            frame: None,
        }
    }
}

impl Develop {
    /// Values outside their range, or not numbers at all, brought back in.
    pub fn clean(mut self) -> Self {
        let fix = |v: &mut f32, lo: f32, hi: f32, or: f32| *v = if v.is_finite() { v.clamp(lo, hi) } else { or };
        self.v = VERSION;
        fix(&mut self.amount, 0.0, 1.0, 1.0);
        fix(&mut self.exposure, -5.0, 5.0, 0.0);
        for v in [
            &mut self.contrast, &mut self.highlights, &mut self.shadows, &mut self.whites, &mut self.blacks, &mut self.temp,
            &mut self.tint, &mut self.vibrance, &mut self.saturation, &mut self.clarity, &mut self.dehaze, &mut self.vignette,
        ] {
            fix(v, -100.0, 100.0, 0.0);
        }
        for v in [&mut self.sharpen, &mut self.noise, &mut self.grain] {
            fix(v, 0.0, 100.0, 0.0);
        }
        if self.look.as_deref().is_some_and(|l| looks::find(l).is_none()) {
            self.look = None;
        }
        if self.look.is_none() {
            self.amount = 1.0;
        }
        self.frame = self.frame.map(Frame::clean).filter(|f| !f.is_whole());
        self
    }

    fn active_look(&self) -> Option<&'static Look> {
        self.look.as_deref().filter(|_| self.amount > 0.0).and_then(looks::find)
    }

    /// The frame, if there is anything to cut or turn.
    pub fn frame(&self) -> Option<&Frame> {
        self.frame.as_ref().filter(|f| !f.is_whole())
    }

    /// Nothing to do: the photo is shown and exported exactly as it is.
    pub fn is_neutral(&self) -> bool {
        self.frame().is_none() && self.is_plain()
    }

    /// Light, colour and detail are as they came; only the frame may differ.
    fn is_plain(&self) -> bool {
        self.active_look().is_none()
            && [
                self.exposure, self.contrast, self.highlights, self.shadows, self.whites, self.blacks, self.temp, self.tint,
                self.vibrance, self.saturation, self.clarity, self.dehaze, self.vignette, self.sharpen, self.noise, self.grain,
            ]
            .iter()
            .all(|v| *v == 0.0)
    }

    /// Changes whenever the picture would. Part of the thumbnail cache's key, so
    /// it must not depend on the platform or the compiler (FNV-1a over the
    /// settings as text).
    pub fn key(&self) -> u64 {
        let frame = self.frame().map(|f| Frame { ratio: None, ..f.clone() });
        let text = serde_json::to_string(&Self { auto: false, frame, ..self.clone() }).unwrap_or_default();
        text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3))
    }
}

// ───────────────────────────────── the picture ──────────────────────────────

/// Pixels are kept as the square root of light, in 16 bits, up to [`TOP`] times
/// white. The root spreads the steps about evenly over what the eye sees, and a
/// change of exposure stays a plain multiplication.
pub const TOP: f32 = 4.0;
const FULL: f32 = 65535.0;

pub fn code(light: f32) -> u16 {
    ((light.max(0.0) / TOP).sqrt() * FULL + 0.5).min(FULL) as u16
}
pub fn light(code: u16) -> f32 {
    let r = code as f32 / FULL;
    r * r * TOP
}

/// How a camera turned its sensor's light into the picture it saved: what makes
/// an untouched RAW look like the camera's own JPEG. Fitted by `raw_decode.rs`.
#[derive(Clone, Debug)]
pub struct Rendering {
    /// Display value (0..1, as in a JPEG) for evenly spaced codes; rises throughout.
    pub tone: Vec<f32>,
    /// What to add to the toned colour, on a grid of `CORR`³, red fastest.
    pub corr: Vec<[f32; 3]>,
    /// How noisy the photo is, in JPEG values: sharpening leaves that much alone.
    pub noise: f32,
}
pub const CORR: usize = 9;

impl Rendering {
    fn tone_at(&self, r: f32) -> f32 {
        let n = self.tone.len() - 1;
        let x = r.clamp(0.0, 1.0) * n as f32;
        let i = (x as usize).min(n - 1);
        color::lerp(self.tone[i], self.tone[i + 1], x - i as f32)
    }
    pub fn correct(&self, c: [f32; 3]) -> [f32; 3] {
        let d = trilinear(&self.corr, CORR, c);
        [0, 1, 2].map(|k| (c[k] + d[k]).clamp(0.0, 1.0))
    }
}

fn trilinear(grid: &[[f32; 3]], n: usize, c: [f32; 3]) -> [f32; 3] {
    let p = c.map(|v| v.clamp(0.0, 1.0) * (n - 1) as f32);
    let i = p.map(|v| (v as usize).min(n - 2));
    let f = [p[0] - i[0] as f32, p[1] - i[1] as f32, p[2] - i[2] as f32];
    let mut out = [0.0; 3];
    for k in 0..8 {
        let o = [k & 1, k >> 1 & 1, k >> 2];
        let w: f32 = (0..3).map(|a| if o[a] == 1 { f[a] } else { 1.0 - f[a] }).product();
        let g = grid[(i[0] + o[0]) + n * ((i[1] + o[1]) + n * (i[2] + o[2]))];
        for a in 0..3 {
            out[a] += w * g[a];
        }
    }
    out
}

/// A photo ready to be developed, at any size.
pub struct Picture {
    pub w: usize,
    pub h: usize,
    /// Three codes per pixel (see [`code`]).
    pub px: Vec<u16>,
    /// `Some` for a RAW, whose pixels are the light on the sensor.
    pub rendering: Option<Arc<Rendering>>,
    /// The long edge of the photo this was made from, for sizes that are about
    /// its real detail (noise).
    pub full_edge: usize,
    local: Local,
}

impl Picture {
    pub fn new(w: usize, h: usize, px: Vec<u16>, rendering: Option<Arc<Rendering>>, full_edge: usize) -> Self {
        assert_eq!(px.len(), w * h * 3);
        assert!(w > 0 && h > 0);
        let local = Local::of(w, h, &px, rendering.as_deref());
        Self { w, h, px, rendering, full_edge: full_edge.max(w.max(h)), local }
    }

    /// From ordinary 8-bit sRGB pixels.
    pub fn from_srgb(w: usize, h: usize, rgb: &[u8], full_edge: usize) -> Self {
        let table: Vec<u16> = (0..256).map(|v| code(color::decode(v as f32 / 255.0))).collect();
        let px = rgb.par_iter().with_min_len(1 << 16).map(|v| table[*v as usize]).collect();
        Self::new(w, h, px, None, full_edge)
    }

    /// The same picture with other pixels (after noise reduction).
    fn with_pixels(&self, px: Vec<u16>) -> Self {
        Self { px, w: self.w, h: self.h, rendering: self.rendering.clone(), full_edge: self.full_edge, local: self.local.clone() }
    }

    /// A smaller copy, for looking at the photo as a whole.
    pub fn shrunk(&self, edge: usize) -> Self {
        let (w, h) = fit(self.w, self.h, edge);
        let mut px = vec![0u16; w * h * 3];
        px.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
            for (x, o) in row.chunks_exact_mut(3).enumerate() {
                let c = block_mean(&self.px, self.w, self.h, x, y, w, h);
                for k in 0..3 {
                    o[k] = (c[k] * FULL + 0.5) as u16;
                }
            }
        });
        Self::new(w, h, px, self.rendering.clone(), self.full_edge)
    }
}

/// `w` x `h` brought down to `edge` on the long side; never enlarged.
pub fn fit(w: usize, h: usize, edge: usize) -> (usize, usize) {
    let long = w.max(h);
    if long <= edge {
        return (w, h);
    }
    let s = |v: usize| ((v as f64 * edge as f64 / long as f64).round() as usize).max(1);
    (s(w), s(h))
}

/// Mean light of the block of pixels under cell (x, y) of a `w` x `h` grid, as
/// roots (0..1 of the 16-bit range).
fn block_mean(px: &[u16], pw: usize, ph: usize, x: usize, y: usize, w: usize, h: usize) -> [f32; 3] {
    let (x0, x1) = (x * pw / w, ((x + 1) * pw / w).max(x * pw / w + 1));
    let (y0, y1) = (y * ph / h, ((y + 1) * ph / h).max(y * ph / h + 1));
    // At most 6 x 6 samples: a cell of a 24 MP photo is 12 pixels wide.
    let (sx, sy) = (((x1 - x0) / 6).max(1), ((y1 - y0) / 6).max(1));
    let mut sum = [0.0f32; 3];
    let mut n = 0.0;
    for yy in (y0..y1).step_by(sy) {
        for xx in (x0..x1).step_by(sx) {
            let i = (yy * pw + xx) * 3;
            for k in 0..3 {
                let v = px[i + k] as f32;
                sum[k] += v * v;
            }
            n += 1.0;
        }
    }
    sum.map(|s| (s / n).sqrt() / FULL)
}

// ───────────────────────────────── local light ──────────────────────────────

/// Long side of the grid the surroundings are worked out on.
const GRID: usize = 512;

/// What is around each pixel, as straight lines to be put through the pixel's own
/// brightness (`a * brightness + b`): the output of a guided filter (He, Sun and
/// Tang, 2010) worked out small and followed at full size. Because the pixel's
/// own brightness goes in, an edge in the photo stays an edge in the result.
#[derive(Clone)]
struct Local {
    w: usize,
    h: usize,
    /// Broad light and shade: for highlights and shadows.
    broad: Vec<[f32; 2]>,
    /// The neighbourhood: for clarity.
    near: Vec<[f32; 2]>,
    /// How much of what is seen is haze, 0..1.
    haze: Vec<[f32; 2]>,
    /// The colour of the haze, as roots.
    air: [f32; 3],
}

/// Brightness as a JPEG stores it, for every root (see [`code`]), 4097 steps.
fn shade_table(r: Option<&Rendering>) -> Vec<f32> {
    (0..=4096)
        .map(|i| {
            let root = i as f32 / 4096.0;
            match r {
                Some(r) => r.tone_at(root),
                None => color::encode(root * root * TOP).min(1.0),
            }
        })
        .collect()
}
fn look_up(table: &[f32], x: f32) -> f32 {
    let n = table.len() - 1;
    let x = x.clamp(0.0, 1.0) * n as f32;
    let i = (x as usize).min(n - 1);
    // Safe: i + 1 <= n, the last index.
    color::lerp(table[i], table[i + 1], x - i as f32)
}
fn root_luma(c: [f32; 3]) -> f32 {
    color::luma([c[0] * c[0], c[1] * c[1], c[2] * c[2]]).sqrt()
}

impl Local {
    fn of(pw: usize, ph: usize, px: &[u16], r: Option<&Rendering>) -> Self {
        let (w, h) = fit(pw, ph, GRID);
        let shade = shade_table(r);
        let mut small = vec![[0.0f32; 3]; w * h];
        small.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                *o = block_mean(px, pw, ph, x, y, w, h);
            }
        });
        let bright: Vec<f32> = small.iter().map(|c| look_up(&shade, root_luma(*c))).collect();
        let scale = w.max(h) as f32 / GRID as f32;
        let r_px = |v: f32| ((v * scale).round() as usize).max(1);
        let ((broad, near), (haze, air)) = rayon::join(
            || rayon::join(|| guided(&bright, &bright, w, h, r_px(26.0), 0.012), || guided(&bright, &bright, w, h, r_px(7.0), 0.006)),
            || {
                let air = airlight(&small, w, h, r_px(6.0));
                let dark: Vec<f32> =
                    small.iter().map(|c| (0..3).map(|k| c[k] / air[k]).fold(f32::MAX, f32::min).min(1.0)).collect();
                let dark = lowest_nearby(&dark, w, h, r_px(6.0));
                (guided(&bright, &dark, w, h, r_px(22.0), 0.001), air)
            },
        );
        Self { w, h, broad, near, haze, air }
    }

    /// The two grid rows and the weight between them for picture row `y` of `h`.
    fn row(&self, y: usize, h: usize) -> (usize, usize, f32) {
        let v = ((y as f32 + 0.5) * self.h as f32 / h as f32 - 0.5).clamp(0.0, (self.h - 1) as f32);
        let a = v as usize;
        (a * self.w, (a + 1).min(self.h - 1) * self.w, v - a as f32)
    }
}

/// The light of the air itself: where even the darkest colour nearby is bright.
fn airlight(small: &[[f32; 3]], w: usize, h: usize, r: usize) -> [f32; 3] {
    let least: Vec<f32> = small.iter().map(|c| c[0].min(c[1]).min(c[2])).collect();
    let dark = lowest_nearby(&least, w, h, r);
    let mut by: Vec<usize> = (0..dark.len()).collect();
    let n = (by.len() / 200).max(1);
    by.select_nth_unstable_by(n - 1, |a, b| dark[*b].total_cmp(&dark[*a]));
    let mut sum = [0.0; 3];
    for i in &by[..n] {
        for k in 0..3 {
            sum[k] += small[*i][k] / n as f32;
        }
    }
    // Haze is close to grey: a strong tint here would be a wall or a sunset, and
    // taking it out would turn the photo the opposite colour.
    let mean = (sum[0] + sum[1] + sum[2]) / 3.0;
    let white = (1.0 / TOP).sqrt();
    sum.map(|v| (mean + 0.5 * (v - mean)).max(0.55 * white))
}

/// The smallest value within `r` cells, along rows and then columns.
fn lowest_nearby(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut a = vec![0.0; w * h];
    a.par_chunks_mut(w).zip(v.par_chunks(w)).for_each(|(o, i)| {
        for x in 0..w {
            o[x] = i[x.saturating_sub(r)..(x + r + 1).min(w)].iter().copied().fold(f32::MAX, f32::min);
        }
    });
    let mut b = vec![0.0; w * h];
    b.par_chunks_mut(w).enumerate().for_each(|(y, o)| {
        o.fill(f32::MAX);
        for yy in y.saturating_sub(r)..(y + r + 1).min(h) {
            for (m, v) in o.iter_mut().zip(&a[yy * w..]) {
                *m = m.min(*v);
            }
        }
    });
    b
}

/// Mean over a square of side 2r+1, cut off at the borders.
fn box_blur(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut a = vec![0.0f32; w * h];
    a.par_chunks_mut(w).zip(v.par_chunks(w)).for_each(|(o, i)| {
        let mut sum: f32 = i[..r.min(w)].iter().sum();
        for x in 0..w {
            if x + r < w {
                sum += i[x + r];
            }
            if x > r {
                sum -= i[x - r - 1];
            }
            let n = (x + r).min(w - 1) - x.saturating_sub(r) + 1;
            o[x] = sum / n as f32;
        }
    });
    let mut b = vec![0.0f32; w * h];
    // Columns in bands, each with its own running sum of rows.
    let band = (h / rayon::current_num_threads().max(1)).max(32);
    b.par_chunks_mut(w * band).enumerate().for_each(|(n, out)| {
        let y0 = n * band;
        let mut sum = vec![0.0f32; w];
        for yy in y0.saturating_sub(r)..(y0 + r).min(h) {
            for (s, v) in sum.iter_mut().zip(&a[yy * w..]) {
                *s += v;
            }
        }
        for (dy, row) in out.chunks_mut(w).enumerate() {
            let y = y0 + dy;
            if y + r < h {
                for (s, v) in sum.iter_mut().zip(&a[(y + r) * w..]) {
                    *s += v;
                }
            }
            if dy > 0 && y > r {
                for (s, v) in sum.iter_mut().zip(&a[(y - r - 1) * w..]) {
                    *s -= v;
                }
            }
            let k = 1.0 / ((y + r).min(h - 1) - y.saturating_sub(r) + 1) as f32;
            for (o, s) in row.iter_mut().zip(&sum) {
                *o = s * k;
            }
        }
    });
    b
}

/// The guided filter's lines: `p` smoothed over `r` cells, following the edges of
/// `guide`. `eps` is how much contrast counts as an edge (variance).
fn guided(guide: &[f32], p: &[f32], w: usize, h: usize, r: usize, eps: f32) -> Vec<[f32; 2]> {
    let mul = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).collect::<Vec<f32>>();
    let mean_i = box_blur(guide, w, h, r);
    let mean_p = box_blur(p, w, h, r);
    let ii = box_blur(&mul(guide, guide), w, h, r);
    let ip = box_blur(&mul(guide, p), w, h, r);
    let mut a = vec![0.0; w * h];
    let mut b = vec![0.0; w * h];
    for i in 0..w * h {
        let var = (ii[i] - mean_i[i] * mean_i[i]).max(0.0);
        let cov = ip[i] - mean_i[i] * mean_p[i];
        a[i] = cov / (var + eps);
        b[i] = mean_p[i] - a[i] * mean_i[i];
    }
    let (a, b) = (box_blur(&a, w, h, r), box_blur(&b, w, h, r));
    a.into_iter().zip(b).map(|(a, b)| [a, b]).collect()
}

// ─────────────────────────── what depends only on colour ────────────────────

/// Side of the colour table.
pub const LUT: usize = 33;
/// Steps of the per-channel curves, evenly spaced over the roots.
const STEPS: usize = 8192;

/// Everything about a [`Develop`] that treats every pixel of one colour alike.
pub struct Grade {
    gain: [f32; 3],
    white: f32,
    tone: Option<Curve>,
    sat: f32,
    vib: f32,
    look: Option<looks::Baked>,
    amount: f32,
    rendering: Option<Rendering>,
}

/// Light up to `w` rolled into 0..1: straight at the bottom, a shoulder at the
/// top, and nothing at all when `w` is 1. (Reinhard's curve with a white point,
/// started at `FOOT` so shadows and mid-tones get the exposure in full.)
fn shoulder(v: f32, w: f32) -> f32 {
    const FOOT: f32 = 0.22;
    if v <= FOOT || w <= 1.0 {
        return v;
    }
    let room = 1.0 - FOOT;
    let (t, top) = ((v - FOOT) / room, (w - FOOT) / room);
    FOOT + room * t * (1.0 + t / (top * top)) / (1.0 + t)
}

impl Grade {
    pub fn new(d: &Develop, rendering: Option<&Rendering>) -> Self {
        let s = |v: f32| v / 100.0;
        // Warmer: more red, less blue. The middle stays where it was.
        let (t, m) = (s(d.temp), s(d.tint));
        let mut gain = [0.26 * t + 0.10 * m, -0.02 * t - 0.17 * m, -0.52 * t + 0.10 * m].map(|e| (e + d.exposure).exp2());
        if t != 0.0 || m != 0.0 {
            let k = d.exposure.exp2() / color::luma(gain);
            gain = gain.map(|g| g * k);
        }
        let (c, w, b) = (s(d.contrast), s(d.whites), s(d.blacks));
        let tone = (c != 0.0 || w != 0.0 || b != 0.0).then(|| {
            let contrast = Curve::new(&[
                (0.0, 0.0),
                (0.24, 0.24 - 0.115 * c),
                (0.47, 0.47),
                (0.74, 0.74 + 0.10 * c),
                (1.0, 1.0),
            ]);
            let points: Vec<(f32, f32)> = (0..=48)
                .map(|i| {
                    let x = i as f32 / 48.0;
                    let v = x + 0.12 * b * (1.0 - color::smooth(0.0, 0.5, x));
                    let v = v * (1.0 + 0.20 * w * color::smooth(0.25, 1.0, x));
                    (x, contrast.at(v))
                })
                .collect();
            Curve::new(&points)
        });
        Self {
            gain,
            white: d.exposure.exp2().max(1.0),
            tone,
            sat: s(d.saturation),
            vib: s(d.vibrance),
            look: d.active_look().map(looks::Baked::new),
            amount: d.amount,
            rendering: rendering.cloned(),
        }
    }

    /// Channel `k` of a pixel after exposure and white balance: from the root of
    /// its light to a JPEG's value.
    fn channel(&self, k: usize, root: f32) -> f32 {
        let v = match &self.rendering {
            // The camera's own curve already has a shoulder; it is what makes an
            // exposure change on a RAW fall off the way the camera's would.
            Some(r) => {
                let lit = r.tone_at(root * self.gain[k].sqrt());
                if self.white <= 1.0 {
                    return lit;
                }
                // Pushed far, the camera's curve alone would blow what it had
                // almost blown already.
                let before = color::decode(r.tone_at(root));
                let rolled = shoulder(before * self.gain[k], self.white);
                return color::lerp(lit, color::encode(rolled), 0.5).min(1.0);
            }
            None => root * root * TOP * self.gain[k],
        };
        color::encode(shoulder(v, self.white)).min(1.0)
    }

    fn curves(&self) -> [Vec<f32>; 3] {
        [0, 1, 2].map(|k| (0..=STEPS).map(|i| self.channel(k, i as f32 / STEPS as f32)).collect())
    }

    /// From roots of light to finished colour, for one pixel.
    fn from_codes(&self, c: [f32; 3]) -> [f32; 3] {
        self.after([0, 1, 2].map(|k| self.channel(k, c[k])))
    }

    /// From a JPEG's (or a video's) colour to the finished one.
    pub fn from_srgb(&self, c: [f32; 3]) -> [f32; 3] {
        self.from_codes(c.map(|v| (color::decode(v) / TOP).sqrt()))
    }

    /// What the table holds: everything after exposure and white balance.
    fn after(&self, c: [f32; 3]) -> [f32; 3] {
        let c = match &self.rendering {
            Some(r) => r.correct(c),
            None => c,
        };
        let c = self.toned(c);
        let c = self.coloured(c);
        match &self.look {
            None => c,
            Some(l) => {
                let done = l.apply(c);
                if self.amount >= 1.0 {
                    done
                } else {
                    let mix = color::lerp3(color::oklab(color::decode3(c)), color::oklab(color::decode3(done)), self.amount);
                    color::encode3(color::from_oklab(mix).map(|v| v.clamp(0.0, 1.0)))
                }
            }
        }
    }

    fn toned(&self, c: [f32; 3]) -> [f32; 3] {
        let Some(curve) = &self.tone else { return c };
        tone_keeping_hue(c, |v| curve.at(v).clamp(0.0, 1.0), 0.8)
    }

    fn coloured(&self, c: [f32; 3]) -> [f32; 3] {
        if self.sat == 0.0 && self.vib == 0.0 {
            return c;
        }
        let lab = color::oklab(color::decode3(c));
        let was = color::chroma(lab);
        if was < 1e-5 {
            return c;
        }
        let skin = color::skin(lab);
        let h = color::hue(lab);
        // Vibrance works on what is dull and leaves strong colours and skin alone.
        let dull = (1.0 - (was / 0.24).min(1.0)).powf(1.2);
        let mut k = 1.0 + self.vib * 0.95 * dull * (1.0 - 0.62 * skin);
        // Saturation up is gentler on skin than on everything else.
        k *= 1.0 + if self.sat > 0.0 { self.sat * 0.9 * (1.0 - 0.4 * skin) } else { self.sat };
        if k > 1.0 {
            // Leaves in sun turn acid before anything else does, and yellow-greens
            // first. They keep most of the richness and lose the glow.
            let leaf = color::smooth(98.0, 116.0, h) * (1.0 - color::smooth(150.0, 168.0, h));
            let strong = color::smooth(0.09, 0.19, was * k);
            k = 1.0 + (k - 1.0) * (1.0 - 0.65 * leaf * strong);
        }
        let lab = [lab[0], lab[1] * k, lab[2] * k];
        color::encode3(color::from_oklab(color::fit_gamut(lab, was)).map(|v| v.clamp(0.0, 1.0)))
    }

    /// The colour table, red fastest, as display values.
    pub fn table(&self, n: usize) -> Vec<[f32; 3]> {
        self.fill(n, |c| self.after(c))
    }
    /// The same including exposure and white balance: for video, which has only
    /// the table.
    pub fn whole_table(&self, n: usize) -> Vec<[f32; 3]> {
        self.fill(n, |c| self.from_srgb(c))
    }
    fn fill(&self, n: usize, f: impl Fn([f32; 3]) -> [f32; 3] + Sync) -> Vec<[f32; 3]> {
        let s = 1.0 / (n - 1) as f32;
        let mut out = vec![[0.0; 3]; n * n * n];
        out.par_chunks_mut(n).enumerate().for_each(|(i, row)| {
            let (g, b) = ((i % n) as f32 * s, (i / n) as f32 * s);
            for (r, o) in row.iter_mut().enumerate() {
                *o = f([r as f32 * s, g, b]);
            }
        });
        out
    }

    fn only_curves(&self) -> bool {
        self.rendering.is_none() && self.tone.is_none() && self.sat == 0.0 && self.vib == 0.0 && self.look.is_none()
    }
}

/// Put a tone curve on a colour without turning its hue. The channels each get
/// the curve, as film and every camera do, which is what makes contrast look
/// rich; then the hue is put back. `rich` is how much of that extra strength of
/// colour is kept against a change of brightness alone.
pub fn tone_keeping_hue(c: [f32; 3], f: impl Fn(f32) -> f32, rich: f32) -> [f32; 3] {
    let was = color::oklab(color::decode3(c));
    let now = color::oklab(color::decode3(c.map(&f)));
    let (c0, c1) = (color::chroma(was), color::chroma(now));
    if c0 < 1e-5 {
        return c.map(f);
    }
    // Brightness alone: colour scales with it.
    let plain = c0 * if was[0] > 1e-4 { (now[0] / was[0]).min(1.6) } else { 1.0 };
    let k = color::lerp(plain, c1, rich) / c0;
    let lab = [now[0], was[1] * k, was[2] * k];
    color::encode3(color::from_oklab(color::fit_gamut(lab, c0 * k)).map(|v| v.clamp(0.0, 1.0)))
}

/// Read a colour from the table between its points, along the diagonal
/// (tetrahedral), which keeps greys grey.
#[inline(always)]
fn tetra(lut: &[[f32; 4]], c: [f32; 3]) -> [f32; 3] {
    const N: usize = LUT;
    let s = (N - 1) as f32;
    let (r, g, b) = (c[0] * s, c[1] * s, c[2] * s);
    let (ri, gi, bi) = ((r as usize).min(N - 2), (g as usize).min(N - 2), (b as usize).min(N - 2));
    let (r, g, b) = (r - ri as f32, g - gi as f32, b - bi as f32);
    let i = ri + N * (gi + N * bi);
    const R: usize = 1;
    const G: usize = N;
    const B: usize = N * N;
    let (hi, mid, lo, p, q) = if r > g {
        if g > b {
            (r, g, b, R, R + G)
        } else if r > b {
            (r, b, g, R, R + B)
        } else {
            (b, r, g, B, B + R)
        }
    } else if b > g {
        (b, g, r, B, B + G)
    } else if b > r {
        (g, b, r, G, G + B)
    } else {
        (g, r, b, G, G + R)
    };
    let cell = &lut[i..i + R + G + B + 1];
    let (v0, v1, v2, v3) = (cell[0], cell[p], cell[q], cell[R + G + B]);
    let (w0, w1, w2, w3) = (1.0 - hi, hi - mid, mid - lo, lo);
    [0, 1, 2].map(|k| v0[k] * w0 + v1[k] * w1 + v2[k] * w2 + v3[k] * w3)
}

// ─────────────────────────────────── render ─────────────────────────────────

/// A number in 0..1 that looks random, the same every time for the same place.
#[inline(always)]
fn noise(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / 16_777_216.0
}

/// Rounding to 8 bits with a fine, even pattern instead of a hard edge, so a
/// smooth sky shows no steps. Black stays black and white stays white.
#[inline(always)]
fn dither(v: f32, x: usize, y: usize) -> u8 {
    let t = 0.067_110_56 * x as f32 + 0.005_837_15 * y as f32;
    let t = 52.982_918 * (t - t.floor());
    (v * 255.0 + (t - t.floor())).clamp(0.0, 255.0) as u8
}

/// Film grain: noise in clumps whose size is a fraction of the picture.
struct Grain {
    cell: f32,
    amp: f32,
}
impl Grain {
    fn new(d: &Develop, edge: usize) -> Option<Self> {
        let cell = edge as f32 / 2100.0;
        // Clumps smaller than a pixel average out within it.
        let seen = cell.min(1.0);
        (d.grain > 0.0).then_some(Self { cell: cell.max(1.0), amp: d.grain / 100.0 * 0.16 * seen })
    }
    #[inline(always)]
    fn at(&self, x: usize, y: usize) -> f32 {
        if self.cell <= 1.0 {
            return noise(x as u32, y as u32) + noise(x as u32 + 7919, y as u32) - 1.0;
        }
        let (fx, fy) = (x as f32 / self.cell, y as f32 / self.cell);
        let (ix, iy) = (fx as u32, fy as u32);
        let e = |t: f32| t * t * (3.0 - 2.0 * t);
        let (tx, ty) = (e(fx - ix as f32), e(fy - iy as f32));
        let n = |a: u32, b: u32| noise(ix + a, iy + b);
        let v = color::lerp(color::lerp(n(0, 0), n(1, 0), tx), color::lerp(n(0, 1), n(1, 1), tx), ty);
        // A little of it finer, so the clumps are not all one size.
        (v - 0.5) * 1.35 + (noise(x as u32, y as u32) - 0.5) * 0.45
    }
    /// Strongest in the darker mid-tones, gone in black and in white.
    #[inline(always)]
    fn on(&self, c: [f32; 3], x: usize, y: usize) -> [f32; 3] {
        let l = color::luma(c).clamp(0.0, 1.0);
        let n = self.at(x, y) * self.amp * (6.75 * l * (1.0 - l) * (1.0 - l)).sqrt();
        c.map(|v| (v + n).clamp(0.0, 1.0))
    }
}

/// `rgb` or `rgba` pixels.
#[derive(Clone, Copy, PartialEq)]
pub enum Channels {
    Rgb = 3,
    Rgba = 4,
}

/// The finished picture at the picture's own size.
pub fn render(p: &Picture, d: &Develop, out: Channels) -> Vec<u8> {
    if d.noise > 0.0 {
        let quiet = denoise(p, d.noise / 100.0);
        return render_quiet(&quiet, d, out, 0.0);
    }
    render_quiet(p, d, out, 0.0)
}

/// Rows finished together. Sharpening looks a few rows past them, so nothing the
/// size of the whole photo has to be kept in between.
const BAND: usize = 48;

/// [`render`] for a picture whose noise has been dealt with already
/// ([`denoise`] is slow, and doesn't change with the other sliders).
/// `crisp` (0..1) is extra sharpening for a picture that was just made smaller.
pub fn render_quiet(p: &Picture, d: &Develop, out: Channels, crisp: f32) -> Vec<u8> {
    let n = out as usize;
    let mut buf = vec![255u8; p.w * p.h * n];
    let sharp = Sharpen::new(p, d, crisp);
    let only_as_is = d.is_plain() || Develop { noise: 0.0, ..d.clone() }.is_plain();
    if only_as_is && p.rendering.is_none() && sharp.is_none() {
        // Nothing to work out: the very same values, not even dithered.
        let table: Vec<u8> = (0..=u16::MAX).map(|v| (color::encode(light(v)).min(1.0) * 255.0 + 0.5) as u8).collect();
        buf.par_chunks_mut(p.w * n).zip(p.px.par_chunks(p.w * 3)).for_each(|(o, i)| {
            for (o, i) in o.chunks_exact_mut(n).zip(i.chunks_exact(3)) {
                for k in 0..3 {
                    o[k] = table[i[k] as usize];
                }
            }
        });
        return buf;
    }
    let grain = Grain::new(d, p.w.max(p.h));
    let paint = Painter::new(p, d);
    let reach = sharp.as_ref().map_or(0, |s| s.reach());
    buf.par_chunks_mut(p.w * n * BAND).enumerate().for_each_init(
        || vec![[0.0f32; 3]; p.w * (BAND + 2 * reach)],
        |rows, (i, out)| {
            let (y0, count) = (i * BAND, out.len() / (p.w * n));
            let (from, to) = (y0.saturating_sub(reach), (y0 + count + reach).min(p.h));
            let rows = &mut rows[..(to - from) * p.w];
            for (y, row) in rows.chunks_exact_mut(p.w).enumerate() {
                paint.row(from + y, row);
            }
            if let Some(s) = &sharp {
                s.on(rows, p.w, y0 - from, count);
            }
            for (y, (o, row)) in out.chunks_exact_mut(p.w * n).zip(rows[(y0 - from) * p.w..].chunks_exact(p.w)).enumerate() {
                for (x, (o, c)) in o.chunks_exact_mut(n).zip(row).enumerate() {
                    let c = grain.as_ref().map_or(*c, |g| g.on(*c, x, y0 + y));
                    for k in 0..3 {
                        o[k] = dither(c[k], x, y0 + y);
                    }
                }
            }
        },
    );
    buf
}

/// Steps 1 to 3 for one row at a time.
struct Painter<'a> {
    p: &'a Picture,
    curves: [Vec<f32>; 3],
    lut: Option<Vec<[f32; 4]>>,
    shade: Vec<f32>,
    /// Gain (on roots) for each broad brightness: highlights and shadows.
    relight: Option<Vec<f32>>,
    clarity: f32,
    dehaze: f32,
    vignette: f32,
}

impl<'a> Painter<'a> {
    fn new(p: &'a Picture, d: &Develop) -> Self {
        let g = Grade::new(d, p.rendering.as_deref());
        let lut = (!g.only_curves()).then(|| g.table(LUT).into_iter().map(|c| [c[0], c[1], c[2], 0.0]).collect());
        let (hi, sh) = (d.highlights / 100.0, d.shadows / 100.0);
        // A photo without anything above white has nothing to bring back there;
        // greying it would only make the sky dirty.
        let spare = p.rendering.is_some();
        let relight = (hi != 0.0 || sh != 0.0).then(|| {
            let k = d.exposure.exp2();
            (0..=1024)
                .map(|i| {
                    let b = i as f32 / 1024.0;
                    let seen = color::encode(shoulder(color::decode(b) * k, k.max(1.0))).min(1.0);
                    let dark = 1.0 - color::smooth(0.08, 0.62, seen);
                    let mut bright = color::smooth(0.42, 0.95, seen);
                    if !spare {
                        bright *= 1.0 - 0.55 * color::smooth(0.93, 1.0, seen);
                    }
                    let stops = sh * if sh > 0.0 { 2.1 } else { 1.7 } * dark + hi * if hi > 0.0 { 0.75 } else { 1.25 } * bright;
                    (0.5 * stops).exp2()
                })
                .collect()
        });
        Self {
            p,
            curves: g.curves(),
            lut,
            shade: shade_table(p.rendering.as_deref()),
            relight,
            clarity: d.clarity / 100.0,
            dehaze: d.dehaze / 100.0,
            vignette: d.vignette / 100.0,
        }
    }

    fn row(&self, y: usize, out: &mut [[f32; 3]]) {
        let p = self.p;
        let src = &p.px[y * p.w * 3..(y + 1) * p.w * 3];
        let local = self.relight.is_some() || self.clarity != 0.0 || self.dehaze != 0.0;
        let l = &p.local;
        let (ra, rb, ty) = l.row(y, p.h);
        let step = l.w as f32 / p.w as f32;
        let last = (l.w - 1) as f32;
        // A line of the guided filter, between the four grid cells around a pixel.
        let line = |g: &[[f32; 2]], i: usize, j: usize, tx: f32, v: f32| {
            let at = |k: usize| color::lerp(color::lerp(g[ra + i][k], g[ra + j][k], tx), color::lerp(g[rb + i][k], g[rb + j][k], tx), ty);
            at(0) * v + at(1)
        };
        let vy = (y as f32 + 0.5) / p.h as f32 * 2.0 - 1.0;
        let scale = STEPS as f32;
        for (x, (o, i)) in out.iter_mut().zip(src.chunks_exact(3)).enumerate() {
            let mut c = [i[0] as f32 / FULL, i[1] as f32 / FULL, i[2] as f32 / FULL];
            if local {
                let u = ((x as f32 + 0.5) * step - 0.5).clamp(0.0, last);
                let (gx, tx) = (u as usize, u - u.floor());
                let gy = (gx + 1).min(l.w - 1);
                let v = look_up(&self.shade, root_luma(c));
                let mut gain = 1.0;
                if let Some(t) = &self.relight {
                    gain *= look_up(t, line(&l.broad, gx, gy, tx, v));
                }
                if self.clarity != 0.0 {
                    let mid = 1.0 - (2.0 * v - 0.9).abs().min(1.0).powi(3);
                    let d = (v - line(&l.near, gx, gy, tx, v)) / (v + 0.08);
                    gain *= (self.clarity * 1.25 * mid * d).clamp(-0.5, 0.5) + 1.0;
                }
                if self.dehaze != 0.0 {
                    let h = line(&l.haze, gx, gy, tx, v).clamp(0.0, 1.0);
                    if self.dehaze > 0.0 {
                        // Never take out more than two thirds of what is there: a white
                        // wall and a kurta look like haze too.
                        let t = 1.0 / (1.0 - 0.82 * self.dehaze * h).max(0.34);
                        for k in 0..3 {
                            c[k] = ((c[k] - l.air[k]) * t + l.air[k]).max(0.0);
                        }
                    } else {
                        let t = -self.dehaze * (0.18 + 0.5 * h);
                        for k in 0..3 {
                            c[k] = color::lerp(c[k], l.air[k], t);
                        }
                    }
                }
                c = c.map(|v| v * gain);
            }
            if self.vignette != 0.0 {
                let vx = (x as f32 + 0.5) / p.w as f32 * 2.0 - 1.0;
                let r = ((vx * vx + vy * vy) * 0.5).sqrt();
                let far = color::smooth(0.32, 1.08, r);
                let k = (0.5 * self.vignette * if self.vignette < 0.0 { 2.4 } else { 1.4 } * far).exp2();
                c = c.map(|v| v * k);
            }
            for k in 0..3 {
                let t = c[k].min(1.0) * scale;
                let n = (t as usize).min(STEPS - 1);
                let curve = &self.curves[k];
                c[k] = color::lerp(curve[n], curve[n + 1], t - n as f32);
            }
            *o = match &self.lut {
                Some(lut) => tetra(lut, c),
                None => c,
            };
        }
    }
}

/// Crisper edges: the difference between each pixel's brightness and its
/// surroundings, added back. Held back where that difference is already large, so
/// no light line appears around things, and where it is tiny, so noise stays put.
struct Sharpen {
    /// Each kind: half of a blur's weights, and how strongly to add.
    kinds: Vec<(Vec<f32>, f32)>,
    /// Differences below this are taken for noise.
    quiet: f32,
}

impl Sharpen {
    fn new(p: &Picture, d: &Develop, crisp: f32) -> Option<Self> {
        let edge = p.w.max(p.h) as f32;
        let mut kinds = Vec::new();
        if let Some(r) = &p.rendering {
            // A filter pattern blurs every photo a little. The camera sharpens that
            // away in its JPEG, so a RAW gets the same; in a small preview the blur
            // has already gone.
            let real = color::smooth(0.35, 0.8, edge / p.full_edge as f32);
            if real > 0.0 && r.noise.is_finite() {
                kinds.push((bell(0.8), 1.15 * real));
            }
        }
        if d.sharpen > 0.0 {
            kinds.push((bell((edge / 4200.0).max(0.45)), 1.9 * d.sharpen / 100.0));
        }
        if crisp > 0.0 {
            kinds.push((bell(0.55), 0.9 * crisp));
        }
        let noise = p.rendering.as_ref().map_or(0.0, |r| r.noise);
        (!kinds.is_empty()).then_some(Self { kinds, quiet: 0.006 + 1.6 * noise })
    }

    fn reach(&self) -> usize {
        self.kinds.iter().map(|k| k.0.len() - 1).max().unwrap_or(0)
    }

    /// Rows `first..first + count` of `px`; the others are only looked at.
    fn on(&self, px: &mut [[f32; 3]], w: usize, first: usize, count: usize) {
        let h = px.len() / w;
        let y: Vec<f32> = px.iter().map(|c| color::luma(*c)).collect();
        let mut wide = vec![0.0f32; px.len()];
        let mut soft = vec![0.0f32; w];
        let mut add = vec![0.0f32; w * count];
        for (k, strength) in &self.kinds {
            let r = k.len() - 1;
            for (o, i) in wide.chunks_exact_mut(w).zip(y.chunks_exact(w)) {
                for (x, o) in o.iter_mut().enumerate() {
                    *o = i[x] * k[0];
                    if x >= r && x + r < w {
                        for (j, k) in k.iter().enumerate().skip(1) {
                            *o += k * (i[x - j] + i[x + j]);
                        }
                    } else {
                        for (j, k) in k.iter().enumerate().skip(1) {
                            *o += k * (i[x.saturating_sub(j)] + i[(x + j).min(w - 1)]);
                        }
                    }
                }
            }
            for (n, add) in add.chunks_exact_mut(w).enumerate() {
                let yy = first + n;
                soft.iter_mut().zip(&wide[yy * w..]).for_each(|(s, v)| *s = v * k[0]);
                for (j, k) in k.iter().enumerate().skip(1) {
                    let (up, dn) = (&wide[yy.saturating_sub(j) * w..], &wide[(yy + j).min(h - 1) * w..]);
                    for ((s, u), d) in soft.iter_mut().zip(up).zip(dn) {
                        *s += k * (u + d);
                    }
                }
                for ((a, y), s) in add.iter_mut().zip(&y[yy * w..]).zip(&soft) {
                    let d = y - s;
                    let size = d.abs();
                    *a += strength * d * (size / (size + self.quiet)) / (1.0 + size * 9.0);
                }
            }
        }
        for (c, a) in px[first * w..].iter_mut().zip(&add) {
            *c = c.map(|v| (v + a).clamp(0.0, 1.0));
        }
    }
}

/// Half of a bell curve's weights, the middle first; the whole adds up to 1.
fn bell(sigma: f32) -> Vec<f32> {
    let r = (sigma * 2.6).ceil() as usize;
    let mut k: Vec<f32> = (0..=r).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()).collect();
    let sum = k[0] + 2.0 * k[1..].iter().sum::<f32>();
    k.iter_mut().for_each(|v| *v /= sum);
    k
}

/// Take noise out while keeping edges: the picture is split into detail of 1, 2,
/// 4 and 8 pixels (of the full photo) and the faint part of each is removed,
/// colour blotches much more than brightness. In a small preview the finer kinds
/// have already averaged out, so only the coarser ones are looked at.
pub fn denoise(p: &Picture, amount: f32) -> Picture {
    let (w, h) = (p.w, p.h);
    let scale = w.max(h) as f32 / p.full_edge as f32;
    // Brightness and two colour differences, on roots.
    let mut planes: [Vec<f32>; 3] = [vec![0.0; w * h], vec![0.0; w * h], vec![0.0; w * h]];
    {
        let [a, b, c] = &mut planes;
        (a, b, c, p.px.par_chunks(3)).into_par_iter().with_min_len(1 << 14).for_each(|(a, b, c, i)| {
            let (r, g, bl) = (i[0] as f32 / FULL, i[1] as f32 / FULL, i[2] as f32 / FULL);
            *a = 0.3 * r + 0.6 * g + 0.1 * bl;
            *b = r - g;
            *c = bl - g;
        });
    }
    for (n, plane) in planes.iter_mut().enumerate() {
        let strength = amount * if n == 0 { 0.011 } else { 0.05 };
        for level in 0..if n == 0 { 3 } else { 5 } {
            let size = (1u32 << level) as f32 * scale;
            if size < 0.5 {
                continue;
            }
            let step = size.round().max(1.0) as usize;
            let soft = spread(plane, w, h, step);
            // Real noise halves with every doubling of size.
            let t = strength / (1u32 << level) as f32 * if n == 0 { 1.0 } else { 1.6 };
            plane.par_iter_mut().zip(&soft).with_min_len(1 << 14).for_each(|(v, s)| {
                let d = *v - s;
                // Faint goes, strong stays, with no seam between.
                let keep = d * d / (d * d + t * t);
                *v = s + d * keep;
            });
        }
    }
    let [a, b, c] = planes;
    let mut px = vec![0u16; w * h * 3];
    px.par_chunks_mut(3).zip((&a, &b, &c).into_par_iter()).with_min_len(1 << 14).for_each(|(o, (y, dr, db))| {
        let g = y - 0.3 * dr - 0.1 * db;
        for (o, v) in o.iter_mut().zip([g + dr, g, g + db]) {
            *o = (v * FULL + 0.5).clamp(0.0, FULL) as u16;
        }
    });
    p.with_pixels(px)
}

/// One level of an à-trous wavelet: a 5-tap blur with gaps of `step`.
fn spread(v: &[f32], w: usize, h: usize, step: usize) -> Vec<f32> {
    const K: [f32; 3] = [0.375, 0.25, 0.0625];
    let mut a = vec![0.0f32; w * h];
    a.par_chunks_mut(w).zip(v.par_chunks(w)).for_each(|(o, i)| {
        for (x, o) in o.iter_mut().enumerate() {
            let at = |d: usize| i[x.saturating_sub(d)] + i[(x + d).min(w - 1)];
            *o = K[0] * i[x] + K[1] * at(step) + K[2] * at(2 * step);
        }
    });
    let mut b = vec![0.0f32; w * h];
    b.par_chunks_mut(w).enumerate().for_each(|(y, o)| {
        let row = |yy: usize| &a[yy * w..(yy + 1) * w];
        let (m, u1, d1) = (row(y), row(y.saturating_sub(step)), row((y + step).min(h - 1)));
        let (u2, d2) = (row(y.saturating_sub(2 * step)), row((y + 2 * step).min(h - 1)));
        for x in 0..w {
            o[x] = K[0] * m[x] + K[1] * (u1[x] + d1[x]) + K[2] * (u2[x] + d2[x]);
        }
    });
    b
}

// ───────────────────────────── the table for video ──────────────────────────

/// A video has only the table: exposure, colour and the look, not the parts that
/// need the neighbourhood of a pixel.
pub fn video_table(d: &Develop, n: usize) -> Vec<[f32; 3]> {
    Grade::new(d, None).whole_table(n)
}

/// The table as a `.cube` file, which ffmpeg's `lut3d` reads.
pub fn cube(d: &Develop) -> String {
    use std::fmt::Write;
    let table = video_table(d, LUT);
    let mut s = String::with_capacity(table.len() * 27 + 64);
    let _ = write!(s, "TITLE \"FoxCull\"\nLUT_3D_SIZE {LUT}\n");
    for c in table {
        let _ = writeln!(s, "{:.6} {:.6} {:.6}", c[0], c[1], c[2]);
    }
    s
}

/// The table as RGBA bytes, red fastest, then green, then blue: 33 slices of
/// 33x33, one under the other (a 33 x 1089 texture).
pub fn lut_rgba(d: &Develop) -> Vec<u8> {
    video_table(d, LUT).iter().flat_map(|c| [(c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8, 255]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scene with a sky, a dark foreground, skin and strong colours, at any size.
    fn scene(w: usize, h: usize) -> Vec<u8> {
        let mut v = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
                let c = if fy < 0.5 {
                    [0.55 + 0.3 * fx, 0.68 + 0.2 * fx, 0.92]
                } else if fx < 0.5 {
                    let t = 0.04 + 0.2 * fx;
                    [t * 1.2, t, t * 0.8]
                } else {
                    [0.76, 0.56 + 0.1 * fx, 0.44]
                };
                v.extend(c.map(|c| (c * 255.0 + 0.5) as u8));
            }
        }
        v
    }
    fn picture(w: usize, h: usize) -> Picture {
        Picture::from_srgb(w, h, &scene(w, h), 6000)
    }
    fn busy() -> Develop {
        Develop {
            look: Some("teal-orange".into()),
            exposure: 0.4,
            contrast: 20.0,
            shadows: 40.0,
            highlights: -30.0,
            clarity: 15.0,
            dehaze: 10.0,
            vibrance: 25.0,
            temp: 8.0,
            vignette: -15.0,
            ..Develop::default()
        }
    }

    #[test]
    fn the_auto_mark_is_only_a_mark() {
        let d = Develop { exposure: 0.3, ..Develop::default() };
        let marked = Develop { auto: true, ..d.clone() };
        assert_eq!(d.key(), marked.key());
        assert!(Develop { auto: true, ..Develop::default() }.is_neutral());
        // Settings saved before the mark existed read as unmarked, and stay as short.
        assert!(!serde_json::from_str::<Develop>(r#"{"exposure":0.3}"#).unwrap().auto);
        assert!(!serde_json::to_string(&d).unwrap().contains("auto") && serde_json::to_string(&marked).unwrap().contains("auto"));
    }

    #[test]
    fn nothing_set_gives_the_same_pixels_back() {
        let every: Vec<u8> = (0..256 * 4 * 3).map(|i| (i * 7 % 256) as u8).collect();
        let p = Picture::from_srgb(256, 4, &every, 256);
        assert_eq!(render(&p, &Develop::default(), Channels::Rgb), every);
        // A look at nothing is nothing.
        let off = Develop { look: Some("vivid".into()), amount: 0.0, ..Develop::default() };
        assert!(off.is_neutral());
        assert_eq!(render(&p, &off, Channels::Rgb), every);
        let rgba = render(&p, &Develop::default(), Channels::Rgba);
        assert!(rgba.chunks(4).zip(every.chunks(3)).all(|(a, b)| a[..3] == *b && a[3] == 255));
    }

    #[test]
    fn sharpening_is_the_same_across_its_bands() {
        // A pattern that repeats every 16 rows has to stay one, wherever a band ends.
        let (w, h) = (64usize, 160usize);
        let v: Vec<u8> = (0..h).flat_map(|y| (0..w * 3).map(move |x| if (y % 16 < 8) ^ (x / 3 % 16 < 8) { 90 } else { 160 })).collect();
        let p = Picture::from_srgb(w, h, &v, 6000);
        let g = Painter::new(&p, &Develop::default());
        let s = Sharpen::new(&p, &Develop { sharpen: 80.0, ..Develop::default() }, 0.5).unwrap();
        let whole = |from: usize, to: usize, first: usize, count: usize| {
            let mut px = vec![[0.0f32; 3]; w * (to - from)];
            px.chunks_exact_mut(w).enumerate().for_each(|(y, r)| g.row(from + y, r));
            s.on(&mut px, w, first, count);
            px[first * w..(first + count) * w].to_vec()
        };
        assert_eq!(whole(0, h, 40, 20), whole(40 - s.reach(), 60 + s.reach(), s.reach(), 20));
        assert!(whole(0, h, 40, 20) != vec![[90.0 / 255.0; 3]; 20 * w]);
    }

    #[test]
    fn a_preview_looks_like_the_full_picture() {
        let (small, large) = (picture(480, 320), picture(1920, 1280));
        let d = busy();
        let (a, b) = (render(&small, &d, Channels::Rgb), render(&large, &d, Channels::Rgb));
        let mut worst = 0.0f32;
        // Away from the seams, where a cell of the grid sees both sides.
        for (fx, fy) in [(0.2, 0.2), (0.8, 0.25), (0.25, 0.8), (0.75, 0.75), (0.9, 0.9), (0.1, 0.7)] {
            let mean = |v: &[u8], w: usize, h: usize| {
                let (x, y, r) = ((fx * w as f32) as usize, (fy * h as f32) as usize, w / 80);
                let mut s = [0.0f32; 3];
                for yy in y - r..y + r {
                    for xx in x - r..x + r {
                        for k in 0..3 {
                            s[k] += v[(yy * w + xx) * 3 + k] as f32;
                        }
                    }
                }
                s.map(|s| s / (4 * r * r) as f32)
            };
            let (a, b) = (mean(&a, 480, 320), mean(&b, 1920, 1280));
            worst = (0..3).map(|k| (a[k] - b[k]).abs()).fold(worst, f32::max);
        }
        assert!(worst < 1.2, "{worst}");
    }

    #[test]
    fn brighter_in_is_never_darker_out() {
        for d in [
            Develop { exposure: 2.0, ..Develop::default() },
            Develop { exposure: -2.0, contrast: 100.0, ..Develop::default() },
            Develop { contrast: -100.0, whites: 100.0, blacks: -100.0, ..Develop::default() },
            Develop { contrast: 100.0, whites: -100.0, blacks: 100.0, ..Develop::default() },
        ] {
            let g = Grade::new(&d, None);
            let mut last = -1.0;
            for i in 0..=255 {
                let v = i as f32 / 255.0;
                let c = g.from_srgb([v; 3]);
                assert!(c[1] >= last - 1e-4, "{d:?} at {i}");
                assert!(c.iter().all(|x| (x - c[1]).abs() < 2e-3), "grey got a colour: {c:?}");
                last = c[1];
            }
        }
    }

    /// A slow sky after a strong edit: neighbouring means never step by more than
    /// one value, so no bands show.
    #[test]
    fn skies_have_no_steps() {
        let (w, h) = (2048usize, 32usize);
        let px: Vec<u16> = (0..h)
            .flat_map(|_| (0..w).flat_map(|x| [0.30f32, 0.42, 0.62].map(|c| code(color::decode(c + 0.06 * x as f32 / 2048.0)))))
            .collect();
        let p = Picture::new(w, h, px, None, w);
        let v = render(&p, &Develop { look: Some("vivid".into()), contrast: 40.0, dehaze: 30.0, ..Develop::default() }, Channels::Rgb);
        let mean = |x: usize, k: usize| {
            let mut s = 0.0;
            for y in 0..h {
                for xx in x..x + 32 {
                    s += v[(y * w + xx) * 3 + k] as f32;
                }
            }
            s / (32 * h) as f32
        };
        for k in 0..3 {
            for x in (64..w - 128).step_by(16) {
                assert!((mean(x, k) - mean(x + 16, k)).abs() < 0.6, "step at {x} in {k}");
            }
        }
    }

    #[test]
    fn shadows_lift_the_dark_and_leave_the_sky() {
        let p = picture(480, 320);
        let (a, b) = (render(&p, &Develop::default(), Channels::Rgb), render(&p, &Develop { shadows: 60.0, ..Develop::default() }, Channels::Rgb));
        let at = |v: &[u8], x: usize, y: usize| v[(y * 480 + x) * 3 + 1] as f32;
        assert!(at(&b, 120, 260) > at(&a, 120, 260) * 1.3);
        assert!((at(&b, 240, 40) - at(&a, 240, 40)).abs() < 3.0);
        // Right above the edge between sky and ground there is no glow.
        assert!((at(&b, 120, 156) - at(&b, 120, 80)).abs() < (at(&a, 120, 156) - at(&a, 120, 80)).abs() + 6.0);
    }

    #[test]
    fn settings_survive_and_bad_ones_are_mended() {
        let d = busy();
        let text = serde_json::to_string(&d).unwrap();
        assert!(text.contains("\"vignette\":-15.0") && text.contains("\"look\":\"teal-orange\""));
        assert_eq!(serde_json::from_str::<Develop>(&text).unwrap(), d);
        // Older or partial settings fill up with "nothing".
        assert!(serde_json::from_str::<Develop>("{}").unwrap().is_neutral());
        let bad = Develop { look: Some("gone".into()), exposure: f32::NAN, contrast: 900.0, grain: -4.0, ..Develop::default() }.clean();
        assert_eq!((bad.look, bad.exposure, bad.contrast, bad.grain), (None, 0.0, 100.0, 0.0));
        assert_ne!(d.key(), Develop::default().key());
        assert_eq!(d.key(), d.clone().key());
    }

    #[test]
    fn the_video_table_is_a_cube_ffmpeg_reads() {
        let text = cube(&Develop::default());
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("TITLE \"FoxCull\""));
        assert_eq!(lines.next(), Some("LUT_3D_SIZE 33"));
        let rows: Vec<Vec<f32>> = lines.map(|l| l.split(' ').map(|v| v.parse().unwrap()).collect()).collect();
        assert_eq!(rows.len(), 33 * 33 * 33);
        // Red first, and nothing changed when nothing is set.
        assert!((rows[1][0] - 1.0 / 32.0).abs() < 2e-3 && rows[1][1] < 1e-3);
        assert!((rows[33][1] - 1.0 / 32.0).abs() < 2e-3);
        assert_eq!(lut_rgba(&busy()).len(), 33 * 33 * 33 * 4);
    }
}
