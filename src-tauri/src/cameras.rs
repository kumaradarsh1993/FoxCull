//! Which camera or phone took a file, and the moment it wrote down, read from
//! the file's own tags: EXIF for photos, the `moov` box for MP4/MOV clips.
//!
//! Only what the file says is used. A file name or a folder name is no evidence
//! of a camera, so a screenshot, a WhatsApp picture or an old phone's clip that
//! says nothing comes back empty and the library shows "Not recorded".
//!
//! Friendly names ("Galaxy S23 Ultra" for SM-S918B) are the frontend's job
//! (`src/lib/camera-names.ts`); this returns the tags as written.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::media::{self, Kind};

/// What one file says about its own making. Empty strings when it doesn't.
#[derive(Clone, Default, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Shot {
    pub make: String,
    pub model: String,
    /// Capture time recorded INSIDE the file (never the file's date), Unix
    /// seconds: a photo's local clock read as UTC, a clip's real UTC. Only
    /// comparable between two photos or two clips.
    pub taken: Option<i64>,
    /// Milliseconds past `taken`, when the camera wrote them: tells the shots
    /// of a burst apart.
    pub taken_ms: Option<i64>,
}

pub fn shot_of(path: &Path, kind: Kind) -> Shot {
    match kind {
        Kind::Image | Kind::Raw => media::read_exif(path).map(|e| from_exif(&e)).unwrap_or_default(),
        Kind::Video => std::fs::File::open(path).ok().and_then(|mut f| from_mp4(&mut f)).unwrap_or_default(),
        Kind::Other => Shot::default(),
    }
}

/// Tags arrive padded with NULs or spaces, and some cameras write only those.
fn clean(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let s: String = String::from_utf8_lossy(&bytes[..end]).chars().filter(|c| !c.is_control()).collect();
    let s = s.trim();
    // A name has at least one letter or digit; "?????" and "---" are not names.
    if s.chars().any(|c| c.is_alphanumeric()) { s.chars().take(80).collect() } else { String::new() }
}

fn from_exif(e: &exif::Exif) -> Shot {
    let text = |tag: exif::Tag| -> Option<Vec<u8>> {
        match &e.get_field(tag, exif::In::PRIMARY)?.value {
            exif::Value::Ascii(v) => v.first().cloned(),
            _ => None,
        }
    };
    let name = |tag| text(tag).map(|b| clean(&b)).unwrap_or_default();
    // Not `DateTime`: editors rewrite that one.
    let (taken, sub) = match text(exif::Tag::DateTimeOriginal).and_then(|b| media::parse_exif_datetime(&b)) {
        Some(t) => (Some(t), text(exif::Tag::SubSecTimeOriginal)),
        None => (
            text(exif::Tag::DateTimeDigitized).and_then(|b| media::parse_exif_datetime(&b)),
            text(exif::Tag::SubSecTimeDigitized),
        ),
    };
    Shot {
        make: name(exif::Tag::Make),
        model: name(exif::Tag::Model),
        taken,
        taken_ms: taken.and(sub).and_then(|b| millis(&b)),
    }
}

/// EXIF sub-seconds are decimals after the point: "05" is 50 ms, "5" is 500 ms.
fn millis(b: &[u8]) -> Option<i64> {
    let digits: String = String::from_utf8_lossy(b).trim().chars().take_while(|c| c.is_ascii_digit()).take(3).collect();
    (!digits.is_empty()).then(|| format!("{digits:0<3}").parse().ok()).flatten()
}

type Span = (u64, u64);
type Boxes = Vec<([u8; 4], u64, u64)>;

/// Seconds between 1904 (MP4's zero) and 1970 (Unix's).
const MP4_EPOCH: i64 = 2_082_844_800;

fn from_mp4<R: Read + Seek>(f: &mut R) -> Option<Shot> {
    let end = f.seek(SeekFrom::End(0)).ok()?;
    let moov = find(&boxes(f, 0, end), b"moov")?;
    let top = boxes(f, moov.0, moov.1);
    let mut shot = Shot { taken: find(&top, b"mvhd").and_then(|s| mp4_made(&read(f, s, 24))), ..Shot::default() };

    // Apple, Google and newer Android phones: named keys beside the tracks.
    if let Some(meta) = find(&top, b"meta") {
        let (make, model) = keyed(f, meta);
        shot.make = make;
        shot.model = model;
    }
    if let Some(udta) = find(&top, b"udta") {
        let inside = boxes(f, udta.0, udta.1);
        if shot.model.is_empty() {
            (shot.make, shot.model) = user_data(f, &inside);
        }
    }
    // DJI's cameras name themselves in the track that carries their settings
    // ("dvtm_PP-101.proto"), or at least in the names of the tracks.
    if shot.model.is_empty() && !matches!(shot.make.as_str(), "GoPro" | "Apple" | "samsung") {
        if let Some(code) = dji_track(f, &top) {
            shot.make = "DJI".into();
            shot.model = code;
        }
    }
    Some(shot)
}

fn mp4_made(mvhd: &[u8]) -> Option<i64> {
    let v = if *mvhd.first()? == 1 {
        i64::from_be_bytes(mvhd.get(4..12)?.try_into().ok()?)
    } else {
        u32::from_be_bytes(mvhd.get(4..8)?.try_into().ok()?) as i64
    };
    // Zero, or a clock that was never set, is no date.
    (v > MP4_EPOCH + 86_400 * 365).then_some(v - MP4_EPOCH)
}

/// `meta` with `keys` + `ilst`: (make, model) by the key names phones use.
fn keyed<R: Read + Seek>(f: &mut R, meta: Span) -> (String, String) {
    // QuickTime's `meta` starts with its children, ISO's with 4 bytes of version.
    let head = read(f, meta, 8);
    let from = if head.get(4..8) == Some(b"hdlr") { meta.0 } else { meta.0 + 4 };
    let inside = boxes(f, from, meta.1);
    let (Some(keys), Some(ilst)) = (find(&inside, b"keys"), find(&inside, b"ilst")) else { return Default::default() };
    let table = read(f, keys, 16 * 1024);
    let mut names: Vec<String> = Vec::new();
    let mut at = 8;
    while let Some(size) = be32(&table, at).filter(|&n| n >= 8) {
        let Some(name) = table.get(at + 8..at + size) else { break };
        names.push(String::from_utf8_lossy(name).to_ascii_lowercase());
        at += size;
    }
    let (mut make, mut model) = (String::new(), String::new());
    for (kind, a, b) in boxes(f, ilst.0, ilst.1) {
        let Some(name) = (u32::from_be_bytes(kind) as usize).checked_sub(1).and_then(|i| names.get(i)) else { continue };
        let slot = match name.as_str() {
            "com.apple.quicktime.make" | "com.android.manufacturer" => &mut make,
            "com.apple.quicktime.model" | "com.android.model" => &mut model,
            _ => continue,
        };
        *slot = data_text(f, (a, b));
    }
    (make, model)
}

/// The text of an `ilst` entry: its `data` box, past the type and the locale.
fn data_text<R: Read + Seek>(f: &mut R, entry: Span) -> String {
    let Some(data) = find(&boxes(f, entry.0, entry.1), b"data") else { return String::new() };
    let v = read(f, data, 256);
    // Type 1 is text; numbers are not names.
    if be32(&v, 0) == Some(1) { clean(v.get(8..).unwrap_or_default()) } else { String::new() }
}

/// `udta`: every maker's own way of signing a clip.
fn user_data<R: Read + Seek>(f: &mut R, inside: &Boxes) -> (String, String) {
    let mut text = |kind: &[u8; 4], skip: usize| -> String {
        find(inside, kind).map(|s| clean(read(f, s, 256).get(skip..).unwrap_or_default())).unwrap_or_default()
    };
    // Older iPhones and some cameras: a length, a language, then the text.
    let (make, model) = (text(b"\xa9mak", 4), text(b"\xa9mod", 4));
    if !model.is_empty() {
        return (make, model);
    }
    // DJI drones: the bare model code.
    let dji = text(b"\xa9mdl", 0);
    if !dji.is_empty() {
        return ("DJI".into(), dji);
    }
    // 3GPP phones: 4 bytes of version and 2 of language before the text.
    let (make, model) = (text(b"manu", 6), text(b"modl", 6));
    if !model.is_empty() {
        return (make, model);
    }
    let canon = text(b"CNMN", 0);
    if !canon.is_empty() {
        return ("Canon".into(), canon);
    }
    // Samsung: the model code inside `smta`, the marketing name in `auth`.
    let author = text(b"auth", 6);
    if let Some(s) = find(inside, b"smta") {
        let v = read(f, s, 1024);
        if let Some(i) = v.windows(4).position(|w| w == b"mdln") {
            let len = be32(&v, i.wrapping_sub(4)).unwrap_or(0).saturating_sub(8);
            let code = clean(v.get(i + 4..(i + 4 + len).min(v.len())).unwrap_or_default());
            if !code.is_empty() {
                return ("samsung".into(), code);
            }
        }
    }
    if find(inside, b"SDLN").is_some() && !author.is_empty() {
        return ("samsung".into(), author);
    }
    // GoPro: its own telemetry block, with the model under MINF.
    if let Some(s) = find(inside, b"GPMF") {
        let v = read(f, s, 16 * 1024);
        if let Some(i) = v.windows(5).position(|w| w == b"MINFc") {
            let size = v.get(i + 5).copied().unwrap_or(0) as usize;
            let repeat = v.get(i + 6..i + 8).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize).unwrap_or(0);
            let name = clean(v.get(i + 8..(i + 8 + size * repeat).min(v.len())).unwrap_or_default());
            if !name.is_empty() {
                return ("GoPro".into(), name);
            }
        }
    }
    // Nikon: numbered records, 1 = make, 2 = model.
    if let Some(ncdt) = find(inside, b"NCDT") {
        if let Some(s) = find(&boxes(f, ncdt.0, ncdt.1), b"NCTG") {
            let v = read(f, s, 4096);
            let (mut make, mut model) = (String::new(), String::new());
            let mut at = 0;
            while let (Some(tag), Some(kind), Some(count)) = (be32(&v, at), be16(&v, at + 4), be16(&v, at + 6)) {
                let unit = match kind {
                    1 | 2 | 6 | 7 => 1,
                    3 | 8 => 2,
                    4 | 9 | 11 => 4,
                    5 | 10 | 12 => 8,
                    _ => break,
                };
                let body = v.get(at + 8..at + 8 + unit * count).unwrap_or_default();
                match tag {
                    1 => make = clean(body),
                    2 => model = clean(body),
                    _ => {}
                }
                at += 8 + unit * count;
            }
            if !model.is_empty() {
                return (make, model);
            }
        }
    }
    // The software that wrote the file, when it is a DJI camera's own.
    if let Some(meta) = find(inside, b"meta") {
        let from = if read(f, meta, 8).get(4..8) == Some(b"hdlr") { meta.0 } else { meta.0 + 4 };
        if let Some(ilst) = find(&boxes(f, from, meta.1), b"ilst") {
            if let Some(too) = find(&boxes(f, ilst.0, ilst.1), b"\xa9too") {
                let by = data_text(f, too);
                if let Some(rest) = by.strip_prefix("DJI ") {
                    return ("DJI".into(), rest.trim().to_string());
                }
            }
        }
    }
    Default::default()
}

/// The code in a DJI camera's settings track ("PP-101"), `Some("")` when a track
/// is only named after DJI, None when nothing says DJI.
fn dji_track<R: Read + Seek>(f: &mut R, top: &Boxes) -> Option<String> {
    let mut named = false;
    for (_, a, b) in top.iter().filter(|x| &x.0 == b"trak") {
        let Some(mdia) = find(&boxes(f, *a, *b), b"mdia") else { continue };
        let inside = boxes(f, mdia.0, mdia.1);
        if let Some(h) = find(&inside, b"hdlr") {
            let v = read(f, h, 128);
            named |= v.windows(3).any(|w| w == b"DJI");
        }
        let Some(minf) = find(&inside, b"minf") else { continue };
        let Some(stbl) = find(&boxes(f, minf.0, minf.1), b"stbl") else { continue };
        let tables = boxes(f, stbl.0, stbl.1);
        let is_settings = find(&tables, b"stsd").map(|s| read(f, s, 64)).is_some_and(|v| v.get(12..16) == Some(b"djmd"));
        if !is_settings {
            continue;
        }
        let first = match (find(&tables, b"stco"), find(&tables, b"co64")) {
            (Some(s), _) => be32(&read(f, s, 12), 8).map(|n| n as u64),
            (_, Some(s)) => read(f, s, 16).get(8..16).map(|b| u64::from_be_bytes(b.try_into().unwrap())),
            _ => None,
        };
        let Some(first) = first else { continue };
        let v = read(f, (first, first.saturating_add(256)), 256);
        if let Some(code) = dji_code(&v) {
            return Some(code);
        }
        named = true;
    }
    named.then(String::new)
}

/// "dvtm_PP-101.proto" → "PP-101".
fn dji_code(v: &[u8]) -> Option<String> {
    let at = v.windows(5).position(|w| w == b"dvtm_")? + 5;
    let rest = &v[at..];
    let end = rest.windows(6).position(|w| w == b".proto")?;
    let code = clean(&rest[..end]);
    (!code.is_empty() && code.len() <= 24).then_some(code)
}

fn be32(v: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(v.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}
fn be16(v: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes(v.get(at..at.checked_add(2)?)?.try_into().ok()?) as usize)
}

fn find(list: &Boxes, kind: &[u8; 4]) -> Option<Span> {
    list.iter().find(|b| &b.0 == kind).map(|b| (b.1, b.2))
}

/// Up to `max` bytes of a box's contents; short or empty when it can't be read.
fn read<R: Read + Seek>(f: &mut R, (a, b): Span, max: u64) -> Vec<u8> {
    let mut out = Vec::new();
    if f.seek(SeekFrom::Start(a)).is_ok() {
        let _ = f.take(b.saturating_sub(a).min(max)).read_to_end(&mut out);
    }
    out
}

/// The boxes between two offsets: type, start and end of the contents.
fn boxes<R: Read + Seek>(f: &mut R, mut at: u64, end: u64) -> Boxes {
    let mut out = Vec::new();
    while at + 8 <= end && out.len() < 256 {
        let head = read(f, (at, end), 16);
        if head.len() < 8 {
            break;
        }
        let kind = [head[4], head[5], head[6], head[7]];
        let (size, header) = match u32::from_be_bytes([head[0], head[1], head[2], head[3]]) {
            0 => (end - at, 8),
            1 if head.len() == 16 => (u64::from_be_bytes(head[8..].try_into().unwrap()), 16),
            1 => break,
            n => (n as u64, 8),
        };
        if size < header || size > end - at {
            break;
        }
        out.push((kind, at + header, at + size));
        at += size;
    }
    out
}

/// Is `json` (a file name) the note Google's Takeout writes beside `media`?
/// `Certain` for its own long suffix, however far it was cut; `Look` when only
/// the contents can tell, because other tools write `photo.jpg.json` too.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Sidecar {
    Certain,
    Look,
}

pub fn takeout_note(media: &str, json: &str) -> Option<Sidecar> {
    let (media, json) = (media.to_lowercase(), json.to_lowercase());
    let body = json.strip_suffix(".json")?;
    // "IMG_1.jpg(2).json" and "…supplemental-metadata(1).json" number repeats.
    let body = match body.rfind('(') {
        Some(i) if body.ends_with(')') && body[i + 1..body.len() - 1].bytes().all(|b| b.is_ascii_digit()) => &body[..i],
        _ => body,
    };
    let Some(rest) = body.strip_prefix(media.as_str()) else {
        // Long names are cut to 46 characters, before the media extension even.
        let stem = media.rsplit_once('.').map_or(media.as_str(), |x| x.0);
        return (body.len() >= 40 && media.starts_with(body)) .then_some(Sidecar::Look).or((body == stem).then_some(Sidecar::Look));
    };
    match rest.strip_prefix('.') {
        None if rest.is_empty() => Some(Sidecar::Look),
        Some(tail) if tail.len() >= 4 && "supplemental-metadata".starts_with(tail) => Some(Sidecar::Certain),
        Some(tail) if "supplemental-metadata".starts_with(tail) => Some(Sidecar::Look),
        _ => None,
    }
}

/// Does this JSON hold what Google Photos writes about a picture?
pub fn is_takeout_json(text: &str) -> bool {
    text.contains("\"photoTakenTime\"") && (text.contains("googlePhotosOrigin") || text.contains("photos.google.com"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(body);
        v
    }
    fn mvhd(unix: i64) -> Vec<u8> {
        let mut b = vec![0u8; 100];
        b[4..8].copy_from_slice(&((unix + MP4_EPOCH) as u32).to_be_bytes());
        bx(b"mvhd", &b)
    }
    fn clip(moov: &[Vec<u8>]) -> Shot {
        let mut f = bx(b"ftyp", b"isom0000");
        f.extend(bx(b"mdat", &[7u8; 300]));
        f.extend(bx(b"moov", &moov.concat()));
        from_mp4(&mut Cursor::new(f)).unwrap()
    }
    fn keys(pairs: &[(&str, &str)], iso: bool) -> Vec<u8> {
        let mut k = vec![0u8; 4];
        k.extend((pairs.len() as u32).to_be_bytes());
        let mut l = Vec::new();
        for (i, (name, value)) in pairs.iter().enumerate() {
            k.extend(bx(b"mdta", name.as_bytes()));
            let mut d = vec![0, 0, 0, 1, 0, 0, 0, 0];
            d.extend(value.as_bytes());
            l.extend(bx(&((i as u32 + 1).to_be_bytes()), &bx(b"data", &d)));
        }
        let mut body = if iso { vec![0u8; 4] } else { Vec::new() };
        body.extend(bx(b"hdlr", &[0u8; 25]));
        body.extend(bx(b"keys", &k));
        body.extend(bx(b"ilst", &l));
        bx(b"meta", &body)
    }

    #[test]
    fn iphones_and_pixels_name_themselves_in_keys() {
        let k = [("com.apple.quicktime.make", "Apple"), ("com.apple.quicktime.model", "iPhone 7")];
        for iso in [false, true] {
            let s = clip(&[mvhd(1_700_000_000), keys(&k, iso)]);
            assert_eq!((s.make.as_str(), s.model.as_str(), s.taken), ("Apple", "iPhone 7", Some(1_700_000_000)));
        }
        let s = clip(&[keys(&[("com.android.version", "14"), ("com.android.model", "Pixel 8")], false)]);
        assert_eq!((s.make.as_str(), s.model.as_str(), s.taken), ("", "Pixel 8", None));
    }

    #[test]
    fn samsung_clips_say_their_code() {
        let mut smta = vec![0u8; 4];
        smta.extend(bx(b"saut", &[0u8; 6]));
        smta.extend(bx(b"mdln", b"SM-S918B"));
        let auth = bx(b"auth", b"\0\0\0\0\x15\xc7Galaxy S23 Ultra\0");
        let udta = bx(b"udta", &[bx(b"SDLN", b"SEQ_PLAY"), auth.clone(), bx(b"smta", &smta)].concat());
        // The Android keys beside it hold no model, and must not get in the way.
        let s = clip(&[udta, keys(&[("com.android.version", "14")], false)]);
        assert_eq!((s.make.as_str(), s.model.as_str()), ("samsung", "SM-S918B"));
        let older = clip(&[bx(b"udta", &[bx(b"SDLN", b"SEQ_PLAY"), auth.clone()].concat())]);
        assert_eq!(older.model, "Galaxy S23 Ultra");
        // An author on its own is a person's name as often as a phone's.
        assert_eq!(clip(&[bx(b"udta", &auth)]), Shot::default());
    }

    #[test]
    fn dji_nikon_and_gopro() {
        let mut code = b"FC7203".to_vec();
        code.resize(24, 0);
        let s = clip(&[bx(b"udta", &bx(b"\xa9mdl", &code))]);
        assert_eq!((s.make.as_str(), s.model.as_str()), ("DJI", "FC7203"));

        let rec = |tag: u32, text: &[u8]| {
            let mut v = tag.to_be_bytes().to_vec();
            v.extend([0, 2]);
            v.extend((text.len() as u16).to_be_bytes());
            v.extend(text);
            v
        };
        let nctg = bx(b"NCTG", &[rec(1, b"NIKON CORPORATION\0"), rec(2, b"NIKON D5200\0")].concat());
        let s = clip(&[bx(b"udta", &bx(b"NCDT", &nctg))]);
        assert_eq!((s.make.as_str(), s.model.as_str()), ("NIKON CORPORATION", "NIKON D5200"));

        let gp = [b"DEVC\0\x01\0\x20MINFc\x01\0\x0b".as_slice(), b"HERO8 Black\0"].concat();
        let s = clip(&[bx(b"udta", &bx(b"GPMF", &gp))]);
        assert_eq!((s.make.as_str(), s.model.as_str()), ("GoPro", "HERO8 Black"));
    }

    #[test]
    fn a_dji_settings_track_names_the_camera() {
        assert_eq!(dji_code(b"\x0a\x11dvtm_PP-101.proto\x12\x03").as_deref(), Some("PP-101"));
        assert_eq!(dji_code(b"nothing here"), None);
        let trak = |entry: &[u8; 4], first: u32, handler: &[u8]| {
            let mut stsd = vec![0u8; 8];
            stsd.extend(bx(entry, &[0u8; 20]));
            let mut stco = vec![0, 0, 0, 0, 0, 0, 0, 1];
            stco.extend(first.to_be_bytes());
            let stbl = bx(b"stbl", &[bx(b"stsd", &stsd), bx(b"stco", &stco)].concat());
            bx(b"trak", &bx(b"mdia", &[bx(b"hdlr", handler), bx(b"minf", &stbl)].concat()))
        };
        let mut f = bx(b"ftyp", b"isom0000");
        let mut data = vec![1u8; 40];
        data.extend(b"\x0a\x11dvtm_PP-101.proto\x12");
        f.extend(bx(b"mdat", &data));
        f.extend(bx(b"moov", &[trak(b"hvc1", 24, b"VideoHandler"), trak(b"djmd", 24, b"CAM meta")].concat()));
        let s = from_mp4(&mut Cursor::new(f)).unwrap();
        assert_eq!((s.make.as_str(), s.model.as_str()), ("DJI", "PP-101"));
        // Only the name of a track: the maker is known, the model isn't.
        let s = clip(&[trak(b"avc1", 0, b"\x08DJI.AVC")]);
        assert_eq!((s.make.as_str(), s.model.as_str()), ("DJI", ""));
    }

    #[test]
    fn a_clip_that_says_nothing_stays_unknown() {
        let s = clip(&[mvhd(-MP4_EPOCH), bx(b"udta", &bx(b"\xa9xyz", b"\0\x12\x15\xc7+26.8+080.9/"))]);
        assert_eq!(s, Shot::default());
        assert_eq!(from_mp4(&mut Cursor::new(vec![0u8; 40])), None);
        assert_eq!(from_mp4(&mut Cursor::new(Vec::new())), None);
        // Cut off in the middle of a box.
        let mut f = bx(b"moov", &bx(b"udta", &bx(b"smta", b"\0\0\0\0\0\0\0\x10mdlnSM-")));
        f.truncate(f.len() - 3);
        assert_eq!(from_mp4(&mut Cursor::new(f)), None);
    }

    #[test]
    fn padding_and_subseconds() {
        assert_eq!(clean(b"DJI\0\0\0\0junk"), "DJI");
        assert_eq!(clean(b"  \0"), "");
        assert_eq!(clean(b"----"), "");
        assert_eq!(millis(b"5"), Some(500));
        assert_eq!(millis(b"05 "), Some(50));
        assert_eq!(millis(b"123456"), Some(123));
        assert_eq!(millis(b""), None);
    }

    #[test]
    fn takeout_notes_by_name() {
        use Sidecar::*;
        let t = takeout_note;
        assert_eq!(t("20231109_120734.heic", "20231109_120734.heic.supplemental-metadata.json"), Some(Certain));
        assert_eq!(t("Screenshot_1_WhatsApp.jpg", "Screenshot_1_WhatsApp.jpg.supple.json"), Some(Certain));
        assert_eq!(t("IMG_1.JPG", "IMG_1.JPG.supplemental-metadata(1).json"), Some(Certain));
        assert_eq!(t("a.jpg", "a.jpg.json"), Some(Look));
        assert_eq!(t("a.jpg", "a.jpg..json"), Some(Look));
        assert_eq!(t("a.jpg", "a.jpg(2).json"), Some(Look));
        assert_eq!(t("a.jpg", "a.json"), Some(Look));
        assert_eq!(t("a.jpg", "ab.jpg.supplemental-metadata.json"), None);
        assert_eq!(t("a.jpg", "a.jpg.xmp"), None);
        assert_eq!(t("a.jpg", "a.jpg.notes.json"), None);
        assert!(is_takeout_json(r#"{"title":"a.jpg","photoTakenTime":{"timestamp":"1"},"url":"https://photos.google.com/photo/x"}"#));
        assert!(!is_takeout_json(r#"{"category":"instagram","date":"2020"}"#));
    }
}
