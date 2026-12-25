//! Auto: look at a photo, choose the sliders a careful person would.
//!
//! It works the way that person does. It renders a small copy, reads off where the
//! dark, middle and light parts and the strength of colour ended up, moves the
//! sliders, and looks again. The targets were measured on a hundred photos that
//! had been edited by hand (`docs/design/develop.md` has the numbers): blacks
//! brought down to near black, the middle nudged towards the middle, light tones
//! up to just under white, colour a fixed step stronger.
//!
//! What it leaves alone matters as much. Night stays night, candle light and
//! sunsets stay warm, mist stays light, and nobody's face is pushed to white.

use crate::color;
use crate::develop::{render_quiet, Channels, Develop, Picture};

/// Long side of the copy it looks at.
const EDGE: usize = 240;

/// What a photo looks like in a few numbers. Brightness is as in a JPEG, 0..1.
#[derive(Clone, Debug)]
pub struct Stats {
    /// Brightness below which 1, 5, 25, 50, 75, 95 and 99 % of the photo lies.
    pub at: [f32; 7],
    /// Mean strength of colour (OKLab chroma).
    pub colour: f32,
    /// Share of the photo that has the colour of skin, and its middle brightness
    /// and brightest part.
    pub skin: f32,
    pub skin_mid: f32,
    pub skin_top: f32,
    /// Share that is dark with something still in it (a black curtain has nothing
    /// to bring out), and share that is bright.
    pub dark: f32,
    pub bright: f32,
    /// Tint of the parts that ought to be grey: towards red or green, and towards
    /// yellow or blue (OKLab a and b), and how much of the photo said so.
    pub cast: [f32; 2],
    pub grey: f32,
}

impl Stats {
    pub fn of(rgb: &[u8]) -> Self {
        let n = (rgb.len() / 3).max(1);
        let mut y = Vec::with_capacity(n);
        let mut skin = Vec::new();
        let (mut colour, mut cast, mut grey) = (0.0f32, [0.0f32; 2], 0.0f32);
        let table: Vec<f32> = (0..256).map(|v| color::decode(v as f32 / 255.0)).collect();
        for c in rgb.chunks_exact(3) {
            let l = color::luma([c[0] as f32, c[1] as f32, c[2] as f32]) / 255.0;
            let lab = color::oklab([table[c[0] as usize], table[c[1] as usize], table[c[2] as usize]]);
            let chroma = color::chroma(lab);
            colour += chroma;
            if color::skin(lab) > 0.5 {
                skin.push(l);
            }
            // Lighter parts without much colour of their own: walls, clouds, shirts.
            let w = color::smooth(0.3, 0.6, l) * (1.0 - color::smooth(0.96, 1.0, l)) * (1.0 - color::smooth(0.07, 0.13, chroma));
            cast[0] += w * lab[1];
            cast[1] += w * lab[2];
            grey += w;
            y.push(l);
        }
        y.sort_unstable_by(f32::total_cmp);
        skin.sort_unstable_by(f32::total_cmp);
        let part = |v: &[f32], q: f32| v.get(((v.len() as f32 * q) as usize).min(v.len().saturating_sub(1))).copied().unwrap_or(0.0);
        let share = |f: &dyn Fn(f32) -> bool| y.iter().filter(|v| f(**v)).count() as f32 / n as f32;
        Self {
            at: [0.01, 0.05, 0.25, 0.5, 0.75, 0.95, 0.99].map(|q| part(&y, q)),
            colour: colour / n as f32,
            skin: skin.len() as f32 / n as f32,
            skin_mid: part(&skin, 0.5),
            skin_top: part(&skin, 0.97),
            dark: share(&|v| (0.05..0.17).contains(&v)),
            bright: share(&|v| v > 0.58),
            cast: cast.map(|c| c / grey.max(1.0)),
            grey: grey / n as f32,
        }
    }
}

/// The settings Auto would choose for this photo (about 20 ms once it is open).
pub fn auto(photo: &Picture) -> Develop {
    let p = photo.shrunk(EDGE);
    let see = |d: &Develop| Stats::of(&render_quiet(&p, d, Channels::Rgb, 0.0));
    let first = see(&Develop::default());
    let mut d = Develop::default();

    // White balance, only for a cast no daylight or lamp gives: towards magenta or
    // green. Warm light is the point of most photos that have it. A clear blue cast
    // (open shade) goes part of the way.
    let [red, yellow] = first.cast;
    // Magenta has red without yellow; a brick wall has both, and is no cast. Green
    // light is hard to tell from leaves, so nearly all of the greys must agree.
    let stage = (first.grey > 0.10 && red > 0.014 && yellow < 0.4 * red) || (first.grey > 0.45 && red < -0.028);
    let warm = color::smooth(0.025, 0.065, yellow);
    if first.grey > 0.12 {
        // Otherwise a touch warmer than cameras make it, unless it is warm already.
        d.temp = ((-yellow - 0.030).max(0.0) * 420.0).min(18.0) + 4.0 * (1.0 - color::smooth(0.0, 0.03, yellow));
    }

    let [p1, _, _, mid, p75, p95, p99] = first.at;
    let night = (1.0 - color::smooth(0.18, 0.36, p75)) * (1.0 - color::smooth(0.04, 0.09, first.bright));
    // A person or a foreground in the dark against something bright.
    let backlit = color::smooth(0.10, 0.27, first.dark) * color::smooth(0.08, 0.28, first.bright);
    // Or mostly dark with a glaring gap in it: under trees, in a doorway.
    let backlit = backlit.max(color::smooth(0.28, 0.45, first.dark) * color::smooth(0.86, 0.97, p95));
    let dim_face = if first.skin > 0.03 { color::smooth(0.40, 0.20, first.skin_mid) * color::smooth(0.03, 0.08, first.skin) } else { 0.0 };
    // A face that is well lit says the exposure was right, however dark the rest:
    // most "dark against bright" photos are only people in dark clothes.
    let lit_face = color::smooth(0.28, 0.44, first.skin_mid) * color::smooth(0.008, 0.03, first.skin);
    let show = if stage { 0.25 } else { 1.0 };
    let backlit = backlit * (1.0 - 0.9 * lit_face) * (1.0 - 0.7 * warm) * show;
    let dim_face = dim_face * (1.0 - 0.8 * warm) * show;
    // Veiled: even the darkest parts are light.
    let veil = color::smooth(0.085, 0.20, p1);

    d.shadows = (8.0 + 56.0 * backlit + 34.0 * dim_face).min(62.0) * (1.0 - 0.8 * night);
    d.highlights = -14.0 * color::smooth(0.90, 0.99, p99) - 22.0 * backlit;
    d.contrast = 9.0 + 6.0 * veil - 5.0 * backlit;
    d.clarity = 8.0 + 6.0 * veil;
    d.dehaze = 22.0 * veil;

    let black = if p1 > 0.045 { (0.42 * p1).clamp(0.028, 0.06) } else { p1.min(0.03).max(0.7 * p1) };
    // At night the dark is the picture: it may get no darker and hardly lighter.
    let black = color::lerp(black, p1.min(0.05), night);
    let middle = {
        let up = 0.32 * (0.46 - mid).max(0.0) * (1.0 - 0.95 * night) * (1.0 - 0.5 * lit_face);
        let down = 0.18 * (mid - 0.54).max(0.0);
        mid + up.min(0.065) - down + 0.06 * backlit + 0.015 * dim_face
    };
    let white = if p99 < 0.93 { p99 + 0.42 * (0.93 - p99) * (1.0 - 0.7 * night) } else { p99.min(0.975) };
    let colour = first.colour + 0.0125 * color::smooth(0.004, 0.014, first.colour) * (1.0 - 0.8 * color::smooth(0.045, 0.10, first.colour));

    for _ in 0..5 {
        let now = see(&d);
        let stops = (color::decode(middle) / color::decode(now.at[3]).max(1e-4)).log2();
        d.exposure = (d.exposure + 0.7 * stops).clamp(-0.6 * (1.0 - backlit), 0.8 - 0.5 * night);
        d.blacks = (d.blacks + 70.0 * (black - now.at[0]) / 0.12).clamp(-70.0, 12.0);
        d.whites = (d.whites + 60.0 * (white / now.at[6].max(0.05) - 1.0) / 0.20).clamp(-40.0, 45.0 - 35.0 * night);
        if first.colour > 0.004 {
            d.vibrance = (d.vibrance + 60.0 * (colour / now.colour - 1.0)).clamp(-10.0, 55.0);
        }
        if stage {
            // A quarter of it stays: it was that kind of evening.
            d.tint = (d.tint + 700.0 * (0.25 * red - now.cast[0])).clamp(-60.0, 60.0);
        }
        // A face that is getting close to white comes first.
        if now.skin > 0.02 && now.skin_top > 0.93 && first.skin_top < 0.97 {
            d.exposure -= 0.12;
            d.highlights -= 8.0;
        }
    }
    rounded(d).clean()
}

/// Whole numbers, as a person would have set them; tiny ones are none at all.
fn rounded(mut d: Develop) -> Develop {
    d.exposure = (d.exposure * 20.0).round() / 20.0;
    for v in [
        &mut d.contrast, &mut d.highlights, &mut d.shadows, &mut d.whites, &mut d.blacks, &mut d.temp, &mut d.tint, &mut d.vibrance,
        &mut d.clarity, &mut d.dehaze,
    ] {
        *v = if v.abs() < 1.5 { 0.0 } else { v.round() };
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat grey-ish scene between two brightnesses, with a tint.
    fn scene(lo: f32, hi: f32, tint: [f32; 3]) -> Picture {
        let (w, h) = (240, 160);
        let v: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let t = ((i % w) as f32 / w as f32 + (i / w) as f32 / h as f32) / 2.0;
                tint.map(|k| ((lo + (hi - lo) * t) * k * 255.0).clamp(0.0, 255.0) as u8)
            })
            .collect();
        Picture::from_srgb(w, h, &v, 6000)
    }

    #[test]
    fn a_flat_photo_gets_blacks_and_whites() {
        let d = auto(&scene(0.22, 0.72, [1.0, 1.0, 0.98]));
        assert!(d.blacks < -8.0 && d.whites > 3.0 && d.dehaze > 0.0, "{d:?}");
        assert!(d.temp.abs() < 6.0 && d.tint == 0.0, "{d:?}");
    }

    #[test]
    fn night_and_warm_light_are_left_alone() {
        let night = auto(&scene(0.0, 0.22, [1.0, 0.9, 0.8]));
        assert!(night.exposure < 0.35 && night.shadows < 12.0, "{night:?}");
        let candle = auto(&scene(0.05, 0.8, [1.0, 0.62, 0.3]));
        assert_eq!((candle.temp, candle.tint), (0.0, 0.0), "{candle:?}");
    }

    #[test]
    fn a_magenta_cast_goes_and_black_and_white_stays() {
        assert!(auto(&scene(0.1, 0.9, [1.0, 0.86, 1.0])).tint < -8.0);
        assert_eq!(auto(&scene(0.1, 0.9, [1.0; 3])).vibrance, 0.0);
    }
}
