//! Colour profiles, only as far as developing a photo needs them: phones save in
//! Display P3 and cameras can save in Adobe RGB, and the engine works in sRGB.
//!
//! Such profiles are three curves and a matrix, which is what is read here. The
//! other kind (tables, for printers and scanners) is left alone.

use crate::color;

pub struct Profile {
    /// Light for each stored value 0..255, per channel.
    pub curve: [Vec<f32>; 3],
    /// Light in the profile's colours to linear sRGB.
    pub to_srgb: [[f32; 3]; 3],
}

/// Linear sRGB to the profile connection space (XYZ under D50), as ICC has it.
const SRGB_D50: [[f32; 3]; 3] = [[0.436_065, 0.385_151, 0.143_066], [0.222_488, 0.716_873, 0.060_608], [0.013_916, 0.097_076, 0.714_096]];

/// `None` when there is nothing to convert: no profile that can be read here, or
/// one that is sRGB anyway.
pub fn read(d: &[u8]) -> Option<Profile> {
    let u32_at = |i: usize| d.get(i..i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    if d.get(16..20)? != b"RGB " || d.get(36..40)? != b"acsp" {
        return None;
    }
    let tag = |name: &[u8; 4]| -> Option<&[u8]> {
        let n = u32_at(128)?.min(200) as usize;
        let at = (0..n).map(|i| 132 + i * 12).find(|i| d.get(*i..i + 4) == Some(name))?;
        let (from, len) = (u32_at(at + 4)? as usize, u32_at(at + 8)? as usize);
        d.get(from..from.checked_add(len)?)
    };
    let xyz = |t: &[u8]| -> Option<[f32; 3]> {
        let v = |i: usize| t.get(i..i + 4).map(|b| i32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f32 / 65536.0);
        Some([v(8)?, v(12)?, v(16)?])
    };
    let (r, g, b) = (xyz(tag(b"rXYZ")?)?, xyz(tag(b"gXYZ")?)?, xyz(tag(b"bXYZ")?)?);
    let m = [[r[0], g[0], b[0]], [r[1], g[1], b[1]], [r[2], g[2], b[2]]];
    let to_srgb = color::mul3(&color::invert(SRGB_D50)?, &m);
    let curve = [curve(tag(b"rTRC")?)?, curve(tag(b"gTRC")?)?, curve(tag(b"bTRC")?)?];

    let same_colours = (0..3).all(|r| (0..3).all(|c| (to_srgb[r][c] - (r == c) as u8 as f32).abs() < 0.012));
    let same_curve = curve.iter().all(|c| (0..256).step_by(15).all(|i| (c[i] - color::decode(i as f32 / 255.0)).abs() < 0.006));
    (!(same_colours && same_curve)).then_some(Profile { curve, to_srgb })
}

/// The profile that says "these colours are sRGB", for the photos made here. Most
/// programs assume it anyway; the ones that don't show an untagged photo too bright
/// on a wide-colour screen.
pub fn srgb() -> Vec<u8> {
    let s15 = |v: f32| ((v * 65536.0).round() as i32).to_be_bytes();
    let xyz = |c: [f32; 3]| [b"XYZ \0\0\0\0".to_vec(), c.iter().flat_map(|v| s15(*v)).collect()].concat();
    let text = |t: &str| {
        let wide: Vec<u8> = t.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let mut v = b"mluc\0\0\0\0\0\0\0\x01\0\0\0\x0cenUS".to_vec();
        v.extend((wide.len() as u32).to_be_bytes());
        v.extend(28u32.to_be_bytes());
        v.extend(wide);
        v
    };
    // sRGB's curve: a power above 0.04045, a straight line below.
    let mut curve = b"para\0\0\0\0\0\x03\0\0".to_vec();
    curve.extend([2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045].iter().flat_map(|v| s15(*v)));
    let white = [0.9642, 1.0, 0.8249];
    let column = |k: usize| SRGB_D50.map(|row| row[k]);
    let tags: [(&[u8; 4], Vec<u8>); 7] = [
        (b"desc", text("sRGB")),
        (b"cprt", text("Public domain")),
        (b"wtpt", xyz(white)),
        (b"rXYZ", xyz(column(0))),
        (b"gXYZ", xyz(column(1))),
        (b"bXYZ", xyz(column(2))),
        (b"rTRC", curve),
    ];
    let count = tags.len() + 2;
    let mut table = (count as u32).to_be_bytes().to_vec();
    let mut body: Vec<u8> = Vec::new();
    for (name, data) in &tags {
        let at = ((128 + 4 + count * 12 + body.len()) as u32).to_be_bytes();
        let len = (data.len() as u32).to_be_bytes();
        // All three channels share the one curve.
        let names: &[&[u8; 4]] = if *name == b"rTRC" { &[b"rTRC", b"gTRC", b"bTRC"] } else { &[*name] };
        for n in names {
            table.extend([&n[..], &at, &len].concat());
        }
        body.extend(data);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    let mut head = vec![0u8; 128];
    head[..4].copy_from_slice(&((128 + table.len() + body.len()) as u32).to_be_bytes());
    head[8..12].copy_from_slice(&[4, 0x20, 0, 0]);
    head[12..24].copy_from_slice(b"mntrRGB XYZ ");
    head[24..36].copy_from_slice(&[0x07, 0xEA, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
    head[36..40].copy_from_slice(b"acsp");
    for (k, v) in white.iter().enumerate() {
        head[68 + k * 4..72 + k * 4].copy_from_slice(&s15(*v));
    }
    [head, table, body].concat()
}

/// Either a table (or a single power), or one of the formulas of version 4.
fn curve(t: &[u8]) -> Option<Vec<f32>> {
    let u16_at = |i: usize| t.get(i..i + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as f32);
    let each = |f: &dyn Fn(f32) -> f32| Some((0..256).map(|i| f(i as f32 / 255.0).clamp(0.0, 1.0)).collect());
    match t.get(..4)? {
        b"curv" => {
            let n = u32::from_be_bytes(t.get(8..12)?.try_into().ok()?) as usize;
            match n {
                0 => each(&|v| v),
                1 => {
                    let g = u16_at(12)? / 256.0;
                    each(&|v| v.powf(g))
                }
                _ => {
                    let p: Vec<f32> = (0..n).map(|i| u16_at(12 + 2 * i).map(|v| v / 65535.0)).collect::<Option<_>>()?;
                    each(&|v| {
                        let x = v * (n - 1) as f32;
                        let i = (x as usize).min(n - 2);
                        color::lerp(p[i], p[i + 1], x - i as f32)
                    })
                }
            }
        }
        b"para" => {
            let kind = u16_at(8)? as usize;
            let count = *[1usize, 3, 4, 5, 7].get(kind)?;
            let p: Vec<f32> = (0..count)
                .map(|i| t.get(12 + 4 * i..16 + 4 * i).map(|b| i32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f32 / 65536.0))
                .collect::<Option<_>>()?;
            let at = |i: usize| p.get(i).copied().unwrap_or(0.0);
            let (g, a, b, c) = (p[0], if count > 1 { p[1] } else { 1.0 }, at(2), at(3));
            each(&|v| match kind {
                0 => v.powf(g),
                1 => if v >= -b / a { (a * v + b).powf(g) } else { 0.0 },
                2 => if v >= -b / a { (a * v + b).powf(g) + c } else { c },
                3 => if v >= at(4) { (a * v + b).powf(g) } else { c * v },
                _ => if v >= at(4) { (a * v + b).powf(g) + at(5) } else { c * v + at(6) },
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(primaries: [[f32; 3]; 3], trc: &[u8]) -> Vec<u8> {
        let mut d = vec![0u8; 128];
        d[16..20].copy_from_slice(b"RGB ");
        d[36..40].copy_from_slice(b"acsp");
        let mut body = Vec::new();
        let mut table = Vec::new();
        let start = 128 + 4 + 6 * 12;
        let mut add = |name: &[u8; 4], data: Vec<u8>| {
            table.extend(name);
            table.extend(((start + body.len()) as u32).to_be_bytes());
            table.extend((data.len() as u32).to_be_bytes());
            body.extend(data);
        };
        for (k, n) in [b"rXYZ", b"gXYZ", b"bXYZ"].iter().enumerate() {
            let mut v = b"XYZ \0\0\0\0".to_vec();
            for row in primaries {
                v.extend(((row[k] * 65536.0) as i32).to_be_bytes());
            }
            add(n, v);
        }
        for n in [b"rTRC", b"gTRC", b"bTRC"] {
            add(n, trc.to_vec());
        }
        d.extend(6u32.to_be_bytes());
        d.extend(table);
        d.extend(body);
        d
    }

    #[test]
    fn our_own_profile_is_srgb() {
        let p = srgb();
        assert_eq!(p.len() as u32, u32::from_be_bytes(p[..4].try_into().unwrap()));
        assert!(p.len() < 600 && read(&p).is_none(), "nothing to convert");
    }

    #[test]
    fn srgb_needs_nothing_and_p3_is_wider() {
        // sRGB's own curve as a formula of kind 3.
        let mut trc = b"para\0\0\0\0\0\x03\0\0".to_vec();
        for v in [2.4f32, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045] {
            trc.extend(((v * 65536.0) as i32).to_be_bytes());
        }
        assert!(read(&profile(SRGB_D50, &trc)).is_none());
        let p3 = [[0.515_12, 0.291_98, 0.157_1], [0.241_2, 0.692_25, 0.066_57], [-0.001_05, 0.041_89, 0.784_07]];
        let p = read(&profile(p3, &trc)).unwrap();
        // White stays white; its red is more than sRGB can show.
        let white = color::mul(&p.to_srgb, [1.0; 3]);
        assert!(white.iter().all(|v| (v - 1.0).abs() < 0.01), "{white:?}");
        let red = color::mul(&p.to_srgb, [1.0, 0.0, 0.0]);
        assert!(red[0] > 1.15 && red[1] < 0.0, "{red:?}");
        assert!((p.curve[0][128] - color::decode(128.0 / 255.0)).abs() < 1e-3);
        assert!(read(b"not a profile").is_none());
    }
}
