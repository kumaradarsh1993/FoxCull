//! Colour arithmetic shared by the photo engine (`develop.rs`), the looks
//! (`looks.rs`) and the RAW reader (`raw_decode.rs`).
//!
//! Three spaces are used. *Linear* sRGB is light itself (doubling a number is one
//! stop); *encoded* sRGB is what a JPEG stores; *OKLab* separates how bright a
//! colour is from its hue and strength the way an eye does, which is where
//! saturation and hue are changed so that nothing else moves with them.

/// How much each primary adds to brightness.
pub const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

#[inline]
pub fn luma(c: [f32; 3]) -> f32 {
    c[0] * LUMA[0] + c[1] * LUMA[1] + c[2] * LUMA[2]
}

/// Linear light to the value a JPEG stores. Continues past 1.
#[inline]
pub fn encode(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        12.92 * v.max(0.0)
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// The value a JPEG stores to linear light. Continues past 1.
#[inline]
pub fn decode(v: f32) -> f32 {
    if v <= 0.040_45 {
        v.max(0.0) / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
pub fn encode3(c: [f32; 3]) -> [f32; 3] {
    c.map(encode)
}
#[inline]
pub fn decode3(c: [f32; 3]) -> [f32; 3] {
    c.map(decode)
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
#[inline]
pub fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

/// 0 below `a`, 1 above `b`, smooth between. Also works with `a > b`.
#[inline]
pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Linear sRGB to OKLab (Björn Ottosson, 2020).
#[inline]
pub fn oklab(c: [f32; 3]) -> [f32; 3] {
    let l = 0.412_221_46 * c[0] + 0.536_332_55 * c[1] + 0.051_445_995 * c[2];
    let m = 0.211_903_5 * c[0] + 0.680_699_5 * c[1] + 0.107_396_96 * c[2];
    let s = 0.088_302_46 * c[0] + 0.281_718_85 * c[1] + 0.629_978_7 * c[2];
    let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// OKLab to linear sRGB. May fall outside 0..1: see [`fit_gamut`].
#[inline]
pub fn from_oklab(c: [f32; 3]) -> [f32; 3] {
    let l = c[0] + 0.396_337_78 * c[1] + 0.215_803_76 * c[2];
    let m = c[0] - 0.105_561_346 * c[1] - 0.063_854_17 * c[2];
    let s = c[0] - 0.089_484_18 * c[1] - 1.291_485_5 * c[2];
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

#[inline]
pub fn chroma(lab: [f32; 3]) -> f32 {
    (lab[1] * lab[1] + lab[2] * lab[2]).sqrt()
}

/// Hue in degrees, 0..360. Red is near 29, skin 40 to 70, yellow 110, green 142,
/// cyan 195, blue 264, magenta 328.
#[inline]
pub fn hue(lab: [f32; 3]) -> f32 {
    let h = lab[2].atan2(lab[1]).to_degrees();
    if h < 0.0 {
        h + 360.0
    } else {
        h
    }
}

/// Shortest way from hue `a` to hue `b`, in degrees (-180..180).
#[inline]
pub fn hue_gap(a: f32, b: f32) -> f32 {
    (b - a + 540.0).rem_euclid(360.0) - 180.0
}

#[inline]
pub fn lch(l: f32, c: f32, h: f32) -> [f32; 3] {
    let (s, k) = h.to_radians().sin_cos();
    [l, c * k, c * s]
}

/// How sure we are that a colour is skin, 0..1. Wide on purpose: it covers deep
/// brown to fair skin, in shade and in warm light, and fades out towards the
/// orange of a flower pot and the pink of a painted wall.
pub fn skin(lab: [f32; 3]) -> f32 {
    let (c, h) = (chroma(lab), hue(lab));
    let hue_part = smooth(22.0, 38.0, h) * (1.0 - smooth(72.0, 90.0, h));
    let chroma_part = smooth(0.015, 0.04, c) * (1.0 - smooth(0.13, 0.19, c));
    let light_part = smooth(0.18, 0.32, lab[0]) * (1.0 - smooth(0.93, 1.0, lab[0]));
    hue_part * chroma_part * light_part
}

fn in_gamut(c: [f32; 3]) -> bool {
    const E: f32 = 0.000_5;
    c.iter().all(|v| (-E..=1.0 + E).contains(v))
}

/// The strongest colour of this lightness and hue that sRGB can show.
pub fn max_chroma(l: f32, h: f32) -> f32 {
    if l <= 0.0 || l >= 1.0 {
        return 0.0;
    }
    let (mut lo, mut hi) = (0.0f32, 0.4f32);
    for _ in 0..12 {
        let mid = 0.5 * (lo + hi);
        if in_gamut(from_oklab(lch(l, mid, h))) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Bring a colour that got stronger back into what sRGB can show, by easing its
/// strength off rather than cutting one channel (which turns the hue).
/// `was` is its strength before the edit: a colour that was already near the
/// edge is not weakened by an edit that didn't touch it.
pub fn fit_gamut(lab: [f32; 3], was: f32) -> [f32; 3] {
    let l = lab[0].clamp(0.0, 1.0);
    let c = chroma(lab);
    if c < 1e-5 {
        return [l, lab[1], lab[2]];
    }
    let h = hue(lab);
    let top = max_chroma(l, h);
    let knee = (0.82 * top).max(was.min(top));
    if c <= knee {
        return [l, lab[1], lab[2]];
    }
    let room = (top - knee).max(1e-6);
    let over = (c - knee) / room;
    let k = (knee + room * (over / (1.0 + over))) / c;
    [l, lab[1] * k, lab[2] * k]
}

/// A smooth curve through points that never overshoots them (Fritsch-Carlson),
/// so a tone curve can't double back and turn two brightnesses into one.
#[derive(Clone, Debug)]
pub struct Curve {
    x: Vec<f32>,
    y: Vec<f32>,
    m: Vec<f32>,
}

impl Curve {
    pub fn new(points: &[(f32, f32)]) -> Self {
        let n = points.len();
        let x: Vec<f32> = points.iter().map(|p| p.0).collect();
        let y: Vec<f32> = points.iter().map(|p| p.1).collect();
        if n < 2 {
            return Self { m: vec![0.0; n], x, y };
        }
        let d: Vec<f32> = (0..n - 1).map(|i| (y[i + 1] - y[i]) / (x[i + 1] - x[i]).max(1e-6)).collect();
        let mut m = vec![0.0f32; n];
        m[0] = d[0];
        m[n - 1] = d[n - 2];
        for i in 1..n - 1 {
            m[i] = if d[i - 1] * d[i] <= 0.0 { 0.0 } else { 2.0 * d[i - 1] * d[i] / (d[i - 1] + d[i]) };
        }
        for i in 0..n - 1 {
            if d[i] == 0.0 {
                m[i] = 0.0;
                m[i + 1] = 0.0;
            } else {
                let (a, b) = (m[i] / d[i], m[i + 1] / d[i]);
                let s = a * a + b * b;
                if s > 9.0 {
                    let t = 3.0 / s.sqrt();
                    m[i] = t * a * d[i];
                    m[i + 1] = t * b * d[i];
                }
            }
        }
        Self { x, y, m }
    }

    /// Straight lines continue past both ends.
    #[inline]
    pub fn at(&self, v: f32) -> f32 {
        let n = self.x.len();
        match n {
            0 => return v,
            1 => return self.y[0],
            _ => {}
        }
        if v <= self.x[0] {
            return self.y[0] + (v - self.x[0]) * self.m[0];
        }
        if v >= self.x[n - 1] {
            return self.y[n - 1] + (v - self.x[n - 1]) * self.m[n - 1];
        }
        let i = self.x.partition_point(|x| *x <= v) - 1;
        let h = self.x[i + 1] - self.x[i];
        let t = (v - self.x[i]) / h;
        let (t2, t3) = (t * t, t * t * t);
        self.y[i] * (2.0 * t3 - 3.0 * t2 + 1.0)
            + self.m[i] * h * (t3 - 2.0 * t2 + t)
            + self.y[i + 1] * (3.0 * t2 - 2.0 * t3)
            + self.m[i + 1] * h * (t3 - t2)
    }
}

/// CIEDE2000: how different two colours look to a person. 1 is just visible
/// side by side; 3 needs a second look. Used by the tests and the RAW check.
pub fn delta_e(a: [f32; 3], b: [f32; 3]) -> f32 {
    delta_e_lab(cielab(a), cielab(b))
}

fn delta_e_lab(p: [f32; 3], q: [f32; 3]) -> f32 {
    let (l1, a1, b1) = (p[0] as f64, p[1] as f64, p[2] as f64);
    let (l2, a2, b2) = (q[0] as f64, q[1] as f64, q[2] as f64);
    let c7 = |c: f64| {
        let c7 = c.powi(7);
        (c7 / (c7 + 6_103_515_625.0)).sqrt()
    };
    let g = 0.5 * (1.0 - c7(((a1 * a1 + b1 * b1).sqrt() + (a2 * a2 + b2 * b2).sqrt()) / 2.0));
    let (a1, a2) = (a1 * (1.0 + g), a2 * (1.0 + g));
    let (c1, c2) = ((a1 * a1 + b1 * b1).sqrt(), (a2 * a2 + b2 * b2).sqrt());
    let ang = |b: f64, a: f64| if a == 0.0 && b == 0.0 { 0.0 } else { b.atan2(a).to_degrees().rem_euclid(360.0) };
    let (h1, h2) = (ang(b1, a1), ang(b2, a2));
    let (dl, dc) = (l2 - l1, c2 - c1);
    let mut dh = h2 - h1;
    if c1 * c2 == 0.0 {
        dh = 0.0;
    } else if dh > 180.0 {
        dh -= 360.0;
    } else if dh < -180.0 {
        dh += 360.0;
    }
    let dhh = 2.0 * (c1 * c2).sqrt() * (dh / 2.0).to_radians().sin();
    let (lm, cm) = ((l1 + l2) / 2.0, (c1 + c2) / 2.0);
    let hm = if c1 * c2 == 0.0 {
        h1 + h2
    } else if (h1 - h2).abs() <= 180.0 {
        (h1 + h2) / 2.0
    } else {
        (h1 + h2 + 360.0) / 2.0 % 360.0
    };
    let cosd = |v: f64| v.to_radians().cos();
    let t = 1.0 - 0.17 * cosd(hm - 30.0) + 0.24 * cosd(2.0 * hm) + 0.32 * cosd(3.0 * hm + 6.0) - 0.20 * cosd(4.0 * hm - 63.0);
    let lm50 = (lm - 50.0) * (lm - 50.0);
    let sl = 1.0 + 0.015 * lm50 / (20.0 + lm50).sqrt();
    let (sc, sh) = (1.0 + 0.045 * cm, 1.0 + 0.015 * cm * t);
    let rt = -2.0 * c7(cm) * (60.0 * (-((hm - 275.0) / 25.0).powi(2)).exp()).to_radians().sin();
    let (x, y, z) = (dl / sl, dc / sc, dhh / sh);
    (x * x + y * y + z * z + rt * y * z).max(0.0).sqrt() as f32
}

/// Linear sRGB to CIE L*a*b* (D65).
pub fn cielab(c: [f32; 3]) -> [f32; 3] {
    let x = (0.412_456 * c[0] + 0.357_576 * c[1] + 0.180_437 * c[2]) / 0.950_47;
    let y = 0.212_673 * c[0] + 0.715_152 * c[1] + 0.072_175 * c[2];
    let z = (0.019_334 * c[0] + 0.119_192 * c[1] + 0.950_304 * c[2]) / 1.088_83;
    let f = |t: f32| if t > 0.008_856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (x, y, z) = (f(x), f(y), f(z));
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

/// Inverse of a 3x3 matrix.
pub fn invert(m: [[f32; 3]; 3]) -> Option<[[f32; 3]; 3]> {
    let m = m.map(|r| r.map(|v| v as f64));
    let c = |a: usize, b: usize, c: usize, d: usize| m[a][b] * m[c][d] - m[a][d] * m[c][b];
    let det = m[0][0] * c(1, 1, 2, 2) - m[0][1] * c(1, 0, 2, 2) + m[0][2] * c(1, 0, 2, 1);
    if det.abs() < 1e-12 {
        return None;
    }
    let adj = [
        [c(1, 1, 2, 2), -c(0, 1, 2, 2), c(0, 1, 1, 2)],
        [-c(1, 0, 2, 2), c(0, 0, 2, 2), -c(0, 0, 1, 2)],
        [c(1, 0, 2, 1), -c(0, 0, 2, 1), c(0, 0, 1, 1)],
    ];
    Some(adj.map(|r| r.map(|v| (v / det) as f32)))
}

#[inline]
pub fn mul(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

pub fn mul3(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for (r, row) in out.iter_mut().enumerate() {
        for (c, v) in row.iter_mut().enumerate() {
            *v = (0..3).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_round_trip() {
        for i in 0..=255 {
            let v = i as f32 / 255.0;
            assert!((encode(decode(v)) - v).abs() < 1e-5);
        }
        for c in [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.8, 0.1, 0.05], [0.02, 0.3, 0.7]] {
            let back = from_oklab(oklab(c));
            for k in 0..3 {
                assert!((back[k] - c[k]).abs() < 1e-3, "{c:?} {back:?}");
            }
        }
        assert!(chroma(oklab([0.4, 0.4, 0.4])) < 1e-3, "grey has no colour");
    }

    #[test]
    fn hues_are_where_the_comments_say() {
        let h = |r: f32, g: f32, b: f32| hue(oklab([r, g, b]));
        assert!((h(1.0, 0.0, 0.0) - 29.0).abs() < 2.0);
        assert!((h(0.0, 1.0, 0.0) - 142.0).abs() < 2.0);
        assert!((h(0.0, 0.0, 1.0) - 264.0).abs() < 2.0);
        assert_eq!(hue_gap(350.0, 10.0), 20.0);
        assert_eq!(hue_gap(10.0, 350.0), -20.0);
    }

    #[test]
    fn skin_is_told_from_paint_and_leaves() {
        let of = |r: u8, g: u8, b: u8| skin(oklab(decode3([r, g, b].map(|v| v as f32 / 255.0))));
        for (r, g, b) in [(224, 172, 138), (141, 85, 54), (92, 58, 41), (198, 134, 94)] {
            assert!(of(r, g, b) > 0.6, "{r} {g} {b}: {}", of(r, g, b));
        }
        for (r, g, b) in [(60, 120, 40), (90, 140, 200), (128, 128, 128), (250, 90, 10), (255, 255, 255)] {
            assert!(of(r, g, b) < 0.25, "{r} {g} {b}: {}", of(r, g, b));
        }
    }

    #[test]
    fn the_curve_never_doubles_back() {
        let c = Curve::new(&[(0.0, 0.0), (0.2, 0.05), (0.21, 0.5), (0.9, 0.52), (1.0, 1.0)]);
        let mut last = -1.0;
        for i in 0..=1000 {
            let v = c.at(i as f32 / 1000.0);
            assert!(v >= last - 1e-5);
            last = v;
        }
        assert_eq!(Curve::new(&[]).at(0.3), 0.3);
    }

    #[test]
    fn colours_come_back_into_range_without_turning() {
        let vivid = lch(0.6, 0.35, 142.0);
        let fitted = fit_gamut(vivid, 0.1);
        let rgb = from_oklab(fitted);
        assert!(rgb.iter().all(|v| (-0.01..=1.01).contains(v)), "{rgb:?}");
        assert!((hue(fitted) - 142.0).abs() < 0.5);
        // Pure red is at the very edge; not touching it must not weaken it.
        let red = oklab([1.0, 0.0, 0.0]);
        assert!((chroma(fit_gamut(red, chroma(red))) - chroma(red)).abs() < 2e-3);
    }

    #[test]
    fn delta_e_matches_the_published_pairs() {
        // Sharma, Wu and Dalal's test data for CIEDE2000.
        for (p, q, want) in [
            ([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485], 2.0425),
            ([50.0, -1.3802, -84.2814], [50.0, 0.0, -82.7485], 1.0),
            ([50.0, 2.5, 0.0], [73.0, 25.0, -18.0], 27.1492),
            ([60.2574, -34.0099, 36.2677], [60.4626, -34.1751, 39.4387], 1.2644),
        ] {
            assert!((delta_e_lab(p, q) - want).abs() < 2e-3, "{p:?} {q:?}: {}", delta_e_lab(p, q));
        }
    }

    #[test]
    fn inverse_undoes() {
        let m = [[0.8, -0.3, 0.1], [0.1, 1.2, -0.2], [0.0, 0.1, 0.9]];
        let i = mul3(&m, &invert(m).unwrap());
        for (r, row) in i.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                assert!((v - (r == c) as u8 as f32).abs() < 1e-5);
            }
        }
        assert!(invert([[1.0, 2.0, 3.0], [2.0, 4.0, 6.0], [1.0, 1.0, 1.0]]).is_none());
    }
}
