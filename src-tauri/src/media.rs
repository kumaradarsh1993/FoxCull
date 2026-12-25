//! Media classification, EXIF orientation, and embedded-preview extraction.
//!
//! The speed trick for culling is *don't decode, extract*: for JPEGs the
//! browser/`image` crate reads them directly, and for Nikon `.NEF` (and other
//! RAW) files we pull the full-resolution JPEG that the camera embedded inside
//! the file rather than demosaicing the raw sensor data.

use std::path::Path;

/// Coarse kind, surfaced to the frontend so it can pick a render path.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Raw,
    Video,
    Other,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Image => "image",
            Kind::Raw => "raw",
            Kind::Video => "video",
            Kind::Other => "other",
        }
    }
}

pub fn ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn classify(path: &Path) -> Kind {
    match ext_lower(path).as_str() {
        // heic/heif decode via the bundled ffmpeg (the webview and the `image`
        // crate can't read them), but to the rest of the app they're images.
        "jpg" | "jpeg" | "png" | "webp" | "bmp" | "tif" | "tiff" | "gif" | "heic" | "heif" => {
            Kind::Image
        }
        "nef" | "dng" | "cr2" | "cr3" | "arw" | "raf" | "rw2" | "orf" | "srw" | "pef" => Kind::Raw,
        "mp4" | "mov" | "m4v" | "avi" | "mkv" | "webm" | "3gp" => Kind::Video,
        _ => Kind::Other,
    }
}

pub fn is_media(path: &Path) -> bool {
    !matches!(classify(path), Kind::Other)
}

/// How much of a RAW file is read first. Its index and EXIF block end within
/// 270 KB on the Nikons tested.
pub const RAW_HEAD: u64 = 512 * 1024;

/// A file's EXIF block. The library reads a TIFF-based RAW to its very end to
/// parse the first few hundred bytes, which is 25 MB for a date; so those get
/// only the head, and the rest of the file only if that didn't parse.
pub(crate) fn read_exif(path: &Path) -> Option<exif::Exif> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    if classify(path) == Kind::Raw {
        let mut head = Vec::new();
        (&mut file).take(RAW_HEAD).read_to_end(&mut head).ok()?;
        if head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") {
            if let Ok(e) = exif::Reader::new().read_raw(head) {
                return Some(e);
            }
        }
        file.seek(SeekFrom::Start(0)).ok()?;
    }
    exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file)).ok()
}

/// EXIF orientation tag (1..=8). Defaults to 1 (normal) when absent/unreadable.
/// Works for JPEG and TIFF-based RAW (NEF) via the kamadak-exif container reader.
pub fn orientation(path: &Path) -> u16 {
    let Some(exif) = read_exif(path) else { return 1 };
    exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .map(|v| v as u16)
        .filter(|v| (1..=8).contains(v))
        .unwrap_or(1)
}

/// EXIF capture timestamp (Unix secs) — `DateTimeOriginal`, falling back to
/// `DateTimeDigitized` then `DateTime`. Works for JPEG and TIFF-based RAW (NEF).
/// Returns `None` when the file has no EXIF date (the caller then falls back to
/// the filesystem mtime). The EXIF time has no timezone, so it's interpreted as
/// UTC — fine for grouping shots into the month they were taken.
pub fn capture_date(path: &Path) -> Option<i64> {
    let exif = read_exif(path)?;
    for tag in [
        exif::Tag::DateTimeOriginal,
        exif::Tag::DateTimeDigitized,
        exif::Tag::DateTime,
    ] {
        if let Some(field) = exif.get_field(tag, exif::In::PRIMARY) {
            if let exif::Value::Ascii(ref vals) = field.value {
                if let Some(bytes) = vals.first() {
                    if let Some(ts) = parse_exif_datetime(bytes) {
                        return Some(ts);
                    }
                }
            }
        }
    }
    None
}

/// Parse an EXIF datetime string ("YYYY:MM:DD HH:MM:SS") to a Unix timestamp.
pub(crate) fn parse_exif_datetime(b: &[u8]) -> Option<i64> {
    let s = std::str::from_utf8(b).ok()?.trim();
    if s.len() < 19 {
        return None;
    }
    let num = |a: usize, z: usize| -> Option<i64> { s.get(a..z)?.trim().parse().ok() };
    let year = num(0, 4)?;
    let month = num(5, 7)?;
    let day = num(8, 10)?;
    let hour = num(11, 13)?;
    let min = num(14, 16)?;
    let sec = num(17, 19)?;
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(civil_to_unix(year, month, day, hour, min, sec))
}

/// Convert a civil UTC date-time to a Unix timestamp without pulling in chrono
/// (Howard Hinnant's days-from-civil algorithm). Shared by image EXIF and video
/// `creation_time` parsing.
pub fn civil_to_unix(y: i64, m: i64, d: i64, hh: i64, mm: i64, ss: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400; // [0, 399]
    let mp = (m + 9) % 12; // Mar = 0 .. Feb = 11
    let doy = (153 * mp + 2) / 5 + d - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    let days = era * 146097 + doe - 719468; // days since 1970-01-01
    days * 86400 + hh * 3600 + mm * 60 + ss
}

/// Scan a byte buffer for the largest embedded JPEG (`FFD8 .. FFD9`). RAW files
/// embed a small thumbnail *and* a large preview as separate JPEG streams; the
/// largest is the full-resolution preview we want for culling.
pub fn largest_embedded_jpeg(data: &[u8]) -> Option<&[u8]> {
    let mut best: Option<(usize, usize)> = None;
    let mut i = 0usize;
    while i + 1 < data.len() {
        if data[i] == 0xFF && data[i + 1] == 0xD8 {
            // Two bytes are not proof: sensor data holds them by chance, and a long
            // enough stretch of it used to win over the camera's real picture.
            if jpeg_size(&data[i..]).is_none() {
                i += 2;
                continue;
            }
            if let Some(end) = find_eoi(data, i + 2) {
                let len = end - i;
                let better = best.map_or(true, |(s, e)| len > (e - s));
                if better {
                    best = Some((i, end));
                }
                i = end; // skip past this stream
                continue;
            }
        }
        i += 1;
    }
    best.map(|(s, e)| &data[s..e])
}

/// Width and height from a JPEG's header. `None` when the bytes aren't a picture
/// that can be shown: DNGs keep their sensor data as "lossless" JPEGs, and taking
/// one of those for the camera's picture gives noise, or nothing.
pub fn jpeg_size(data: &[u8]) -> Option<(u32, u32)> {
    if data.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut i = 2;
    loop {
        let head = data.get(i..i + 4)?;
        if head[0] != 0xFF {
            return None;
        }
        match head[1] {
            0xFF => i += 1, // padding between segments
            // The frame header, in any of its forms (C4, C8 and CC are not one).
            0xC0..=0xCF if !matches!(head[1], 0xC4 | 0xC8 | 0xCC) => {
                if head[1] > 0xC2 || *data.get(i + 4)? != 8 {
                    return None;
                }
                let s = data.get(i + 5..i + 9)?;
                let (h, w) = (u16::from_be_bytes([s[0], s[1]]), u16::from_be_bytes([s[2], s[3]]));
                return (w > 0 && h > 0).then_some((w as u32, h as u32));
            }
            // The picture data or its end, with no size before it.
            0xD0..=0xDA | 0x00 | 0x01 => return None,
            _ => i += 2 + u16::from_be_bytes([head[2], head[3]]).max(2) as usize,
        }
    }
}

/// Extract the EXIF-embedded **thumbnail** JPEG (the small preview phones/cameras
/// store in the APP1 segment). The main image's SOI sits at offset 0; the
/// thumbnail is a *complete* `FFD8 .. FFD9` JPEG that appears next, near the
/// start of the file. We skip the main SOI and return the first complete JPEG we
/// find — so we can read just the head of a multi-MB file and still get a usable
/// thumbnail without decoding the full-resolution image. Returns `None` if the
/// (truncated) buffer holds no complete embedded JPEG.
pub fn embedded_thumbnail_jpeg(data: &[u8]) -> Option<&[u8]> {
    let mut i = 2usize; // skip the main image's SOI at byte 0
    while i + 1 < data.len() {
        if data[i] == 0xFF && data[i + 1] == 0xD8 {
            if let Some(end) = find_eoi(data, i + 2) {
                return Some(&data[i..end]);
            }
        }
        i += 1;
    }
    None
}

/// Extract the embedded ICC color profile from a JPEG byte stream (the APP2
/// `ICC_PROFILE` segments, reassembled in sequence order). Phone photos shot in
/// wide gamut (Display P3) and cameras set to AdobeRGB carry one; without it a
/// re-encoded thumbnail is interpreted as sRGB and looks washed out / shifted.
/// Returns `None` for untagged (effectively sRGB) files.
pub fn icc_from_jpeg(data: &[u8]) -> Option<Vec<u8>> {
    const SIG: &[u8] = b"ICC_PROFILE\0";
    let mut chunks: Vec<(u8, &[u8])> = Vec::new();
    let mut i = 2usize; // past SOI
    while i + 4 <= data.len() {
        if data[i] != 0xFF {
            break; // not a marker — malformed or we ran into entropy data
        }
        let marker = data[i + 1];
        // Standalone markers (no length): skip. SOS = start of entropy data: stop.
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        if (0xD0..=0xD8).contains(&marker) || marker == 0x01 {
            i += 2;
            continue;
        }
        let len = ((data[i + 2] as usize) << 8) | data[i + 3] as usize;
        if len < 2 || i + 2 + len > data.len() {
            break;
        }
        let payload = &data[i + 4..i + 2 + len];
        if marker == 0xE2 && payload.len() > SIG.len() + 2 && payload.starts_with(SIG) {
            let seq = payload[SIG.len()];
            chunks.push((seq, &payload[SIG.len() + 2..]));
        }
        i += 2 + len;
    }
    if chunks.is_empty() {
        return None;
    }
    chunks.sort_by_key(|(seq, _)| *seq);
    let mut icc = Vec::with_capacity(chunks.iter().map(|(_, c)| c.len()).sum());
    for (_, c) in chunks {
        icc.extend_from_slice(c);
    }
    Some(icc)
}

/// Index just past the `FFD9` end-of-image marker, searching from `start`.
fn find_eoi(data: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    while i + 1 < data.len() {
        if data[i] == 0xFF && data[i + 1] == 0xD9 {
            return Some(i + 2);
        }
        i += 1;
    }
    None
}

/// The item number of the small picture a phone stores beside the photo in a
/// HEIC/HEIF file, read from the file's index (the `meta` box, which Samsung
/// writes after the picture data). `None` when there isn't one.
pub fn heif_thumbnail_item(path: &Path) -> Option<u32> {
    heif_thumbnail_item_in(&mut std::fs::File::open(path).ok()?)
}

fn heif_thumbnail_item_in<R: std::io::Read + std::io::Seek>(f: &mut R) -> Option<u32> {
    thumbnail_item_in_meta(&heif_meta(f)?)
}

/// Width and height of a HEIC/HEIF photo, turned upright. The photo's own size
/// is the largest the index lists (the rest are its tiles and thumbnail).
pub fn heif_shape(path: &Path) -> Option<(u32, u32)> {
    let meta = heif_meta(&mut std::fs::File::open(path).ok()?)?;
    let iprp = heif_boxes(&meta).find(|(k, _)| *k == b"iprp")?.1;
    let ipco = heif_boxes(iprp).find(|(k, _)| *k == b"ipco")?.1;
    let num = |b: &[u8], at: usize| Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let (w, h) = heif_boxes(ipco)
        .filter(|(k, _)| *k == b"ispe")
        .filter_map(|(_, b)| Some((num(b, 4)?, num(b, 8)?)))
        .max_by_key(|(w, h)| *w as u64 * *h as u64)?;
    let on_its_side = heif_boxes(ipco).any(|(k, b)| k == b"irot" && b.first().is_some_and(|a| a & 1 == 1));
    Some(if on_its_side { (h, w) } else { (w, h) })
}

/// The contents of the file's index box, past its version.
fn heif_meta<R: std::io::Read + std::io::Seek>(f: &mut R) -> Option<Vec<u8>> {
    use std::io::SeekFrom;
    /// Far more than any real index; a damaged length must not fill the memory.
    const MAX_META: u64 = 4 * 1024 * 1024;
    let end = f.seek(SeekFrom::End(0)).ok()?;
    let mut at = 0u64;
    while at + 8 <= end {
        f.seek(SeekFrom::Start(at)).ok()?;
        let mut head = [0u8; 16];
        f.read_exact(&mut head[..8]).ok()?;
        let mut size = u32::from_be_bytes(head[..4].try_into().ok()?) as u64;
        let mut header = 8u64;
        if size == 1 {
            f.read_exact(&mut head[8..]).ok()?;
            size = u64::from_be_bytes(head[8..].try_into().ok()?);
            header = 16;
        } else if size == 0 {
            size = end - at;
        }
        if size < header || size > end - at {
            return None;
        }
        if &head[4..8] == b"meta" {
            if size - header > MAX_META {
                return None;
            }
            let mut meta = vec![0u8; (size - header) as usize];
            f.read_exact(&mut meta).ok()?;
            meta.drain(..4.min(meta.len()));
            return Some(meta);
        }
        at += size;
    }
    None
}

/// The boxes inside `data`, as (type, contents). Stops at the first bad length.
fn heif_boxes(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = u32::from_be_bytes(data.get(..4)?.try_into().ok()?) as usize;
        let (kind, body) = (data.get(4..8)?, data.get(8..size)?);
        data = &data[size..];
        Some((kind, body))
    })
}

fn thumbnail_item_in_meta(meta: &[u8]) -> Option<u32> {
    // Item numbers are 2 bytes wide, or 4 when the box's version says so.
    let id = |b: &[u8], at: usize, wide: bool| -> Option<u32> {
        if wide {
            Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
        } else {
            Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?) as u32)
        }
    };
    let pitm = heif_boxes(meta).find(|(k, _)| *k == b"pitm")?.1;
    let primary = id(pitm, 4, *pitm.first()? > 0)?;
    let iref = heif_boxes(meta).find(|(k, _)| *k == b"iref")?.1;
    let wide = *iref.first()? > 0;
    let w = if wide { 4 } else { 2 };
    heif_boxes(iref.get(4..)?).filter(|(k, _)| *k == b"thmb").find_map(|(_, r)| {
        let count = u16::from_be_bytes(r.get(w..w + 2)?.try_into().ok()?) as usize;
        let of_primary = (0..count).any(|n| id(r, w + 2 + n * w, wide) == Some(primary));
        if of_primary { id(r, 0, wide) } else { None }
    })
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

    /// A file laid out as Samsung's are: the picture data first, the index last.
    fn heic(refs: &[(u16, u16)]) -> Vec<u8> {
        let mut iref = vec![0u8; 4];
        for (thumb, of) in refs {
            let mut r = thumb.to_be_bytes().to_vec();
            r.extend_from_slice(&1u16.to_be_bytes());
            r.extend_from_slice(&of.to_be_bytes());
            iref.extend(bx(b"thmb", &r));
        }
        let mut meta = vec![0u8; 4];
        meta.extend(bx(b"pitm", &[0, 0, 0, 0, 0, 49]));
        meta.extend(bx(b"iref", &iref));
        let mut f = bx(b"ftyp", b"heic0000");
        f.extend(bx(b"mdat", &[7u8; 300]));
        f.extend(bx(b"meta", &meta));
        f
    }

    #[test]
    fn sensor_data_is_not_a_picture() {
        let jpeg = |kind: u8, bits: u8| [0xFF, 0xD8, 0xFF, kind, 0, 11, bits, 0x0B, 0xB8, 0x0F, 0xA0, 1, 1, 0x11, 0];
        assert_eq!(jpeg_size(&jpeg(0xC0, 8)), Some((4000, 3000)));
        assert_eq!(jpeg_size(&jpeg(0xC2, 8)), Some((4000, 3000)));
        assert_eq!(jpeg_size(&jpeg(0xC3, 12)), None);
        assert_eq!(jpeg_size(&jpeg(0xC1, 12)), None);
    }

    #[test]
    fn finds_the_small_picture_in_a_heic() {
        let of = |b: Vec<u8>| heif_thumbnail_item_in(&mut Cursor::new(b));
        assert_eq!(of(heic(&[(50, 49)])), Some(50));
        // Another picture's thumbnail is not this photo's.
        assert_eq!(of(heic(&[(12, 11), (50, 49)])), Some(50));
        assert_eq!(of(heic(&[(12, 11)])), None);
        assert_eq!(of(heic(&[])), None);
        // Cut short, or not a HEIC at all: no answer, and no panic.
        let whole = heic(&[(50, 49)]);
        for n in 0..whole.len() {
            assert_eq!(of(whole[..n].to_vec()), None, "cut at {n}");
        }
        assert_eq!(of(vec![0xFF; 64]), None);
        assert_eq!(of(Vec::new()), None);
    }
}
