//! The facts of a photo (when, where, with what) for a JPEG made from it.
//!
//! They are read from the original's own tags and written as a small block of
//! their own, so a gallery sorts the new file exactly where the original was.
//! Left out on purpose: previews (of the unedited photo), and the camera maker's
//! private notes, whose inner offsets break when they are moved.

use std::path::Path;

use crate::media::{self, Kind};

struct Tag {
    id: u16,
    kind: u16,
    count: u32,
    data: Vec<u8>,
}

const ASCII: u16 = 2;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;

/// Bytes of one value of each kind.
const SIZE: [usize; 14] = [0, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8, 4];

struct Tiff<'a> {
    d: &'a [u8],
    le: bool,
}

impl<'a> Tiff<'a> {
    fn new(d: &'a [u8]) -> Option<Self> {
        let le = match d.get(..2)? {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };
        Some(Self { d, le })
    }
    fn u16(&self, i: usize) -> Option<u16> {
        let b = self.d.get(i..i.checked_add(2)?)?.try_into().ok()?;
        Some(if self.le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }
    fn u32(&self, i: usize) -> Option<u32> {
        let b = self.d.get(i..i.checked_add(4)?)?.try_into().ok()?;
        Some(if self.le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    }
    /// The tags of the directory at `at`, without any whose values are missing or
    /// larger than a fact ever is.
    fn dir(&self, at: usize) -> Vec<Tag> {
        let n = self.u16(at).unwrap_or(0).min(400) as usize;
        (0..n)
            .filter_map(|i| {
                let e = at + 2 + i * 12;
                let (id, kind, count) = (self.u16(e)?, self.u16(e + 2)?, self.u32(e + 4)?);
                let len = (*SIZE.get(kind as usize)?).checked_mul(count as usize).filter(|l| *l > 0)?;
                let from = if len <= 4 { e + 8 } else { self.u32(e + 8)? as usize };
                // The maker's notes are read, though never written.
                if len > 4096 && id != 0x927C {
                    return None;
                }
                let data = self.d.get(from..from.checked_add(len)?)?;
                if kind != ASCII {
                    return Some(Tag { id, kind, count, data: data.to_vec() });
                }
                // Some cameras fill names up to a fixed length with zeros.
                let text = data.trim_ascii_end();
                let text = &text[..text.iter().rposition(|c| *c != 0 && *c != b' ').map_or(0, |i| i + 1)];
                Some(Tag { id, kind, count: text.len() as u32 + 1, data: [text, &[0]].concat() })
            })
            .collect()
    }
}

/// What the new picture is.
pub struct Facts {
    pub w: u32,
    pub h: u32,
    pub location: bool,
}

/// An EXIF block for a JPEG made from `src`, or `None` when it has no facts to
/// carry (screenshots, pictures from chat apps).
pub fn for_copy_of(src: &Path, f: &Facts) -> Option<Vec<u8>> {
    if media::classify(src) == Kind::Raw && !crate::raw::is_jpeg(src) {
        return rebuilt(&std::fs::read(src).ok()?, f);
    }
    let file = std::fs::File::open(src).ok()?;
    let e = exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file)).ok()?;
    rebuilt(e.buf(), f)
}

fn rebuilt(d: &[u8], f: &Facts) -> Option<Vec<u8>> {
    let t = Tiff::new(d)?;
    let first = t.dir(t.u32(4)? as usize);
    let pointer = |tags: &[Tag], id: u16| {
        let v = &tags.iter().find(|t| t.id == id)?.data;
        Tiff { d: v, le: t.le }.u32(0).map(|v| v as usize)
    };
    let mut exif = pointer(&first, 0x8769).map(|at| t.dir(at)).unwrap_or_default();
    let gps = pointer(&first, 0x8825).filter(|_| f.location).map(|at| t.dir(at)).unwrap_or_default();
    let maker = exif.iter().position(|t| t.id == 0x927C).map(|i| exif.remove(i).data);

    let int = |id: u16, kind: u16, v: u32| Tag { id, kind, count: 1, data: if kind == SHORT { t.b16(v as u16) } else { t.b32(v) } };
    // Description, maker, model, resolution, software, dates, author, copyright.
    let mut main: Vec<Tag> = first
        .into_iter()
        .filter(|t| matches!(t.id, 0x010E | 0x010F | 0x0110 | 0x011A | 0x011B | 0x0128 | 0x0131 | 0x0132 | 0x013B | 0x8298))
        .collect();
    main.push(int(0x0112, SHORT, 1));
    // Facts about the original's own pixels and compression would be wrong here.
    exif.retain(|t| !matches!(t.id, 0x9101 | 0x9102 | 0xA001 | 0xA002 | 0xA003 | 0xA005 | 0xA300 | 0xA301 | 0xA302 | 0x9000 | 0xA000));
    if exif.is_empty() && !main.iter().any(|t| matches!(t.id, 0x0132 | 0x010F)) && gps.is_empty() {
        return None;
    }
    exif.push(Tag { id: 0x9000, kind: 7, count: 4, data: b"0232".to_vec() });
    exif.push(Tag { id: 0xA000, kind: 7, count: 4, data: b"0100".to_vec() });
    exif.push(int(0xA001, SHORT, 1));
    exif.push(int(0xA002, LONG, f.w));
    exif.push(int(0xA003, LONG, f.h));
    if let Some(n) = maker.as_deref().and_then(nikon) {
        let has = |id: u16| exif.iter().any(|t| t.id == id);
        let text = |id: u16, s: &str| Tag { id, kind: ASCII, count: s.len() as u32 + 1, data: [s.as_bytes(), &[0]].concat() };
        let mut add = Vec::new();
        if let (false, Some(zone)) = (has(0x9011), &n.zone) {
            for id in [0x9010, 0x9011, 0x9012] {
                add.push(text(id, zone));
            }
        }
        if let (false, Some((spec, name))) = (has(0xA434), &n.lens) {
            add.push(Tag { id: 0xA432, kind: RATIONAL, count: 4, data: spec.iter().flat_map(|v| t.b32(*v)).collect() });
            add.push(text(0xA434, name));
        }
        exif.retain(|t| !add.iter().any(|a| a.id == t.id));
        exif.extend(add);
    }
    Some(t.write(main, exif, gps))
}

impl Tiff<'_> {
    fn b16(&self, v: u16) -> Vec<u8> {
        if self.le { v.to_le_bytes().to_vec() } else { v.to_be_bytes().to_vec() }
    }
    fn b32(&self, v: u32) -> Vec<u8> {
        if self.le { v.to_le_bytes().to_vec() } else { v.to_be_bytes().to_vec() }
    }

    /// Three directories one after the other, each followed by its values, in the
    /// byte order of the original (so its values are copied as they are).
    fn write(&self, mut main: Vec<Tag>, exif: Vec<Tag>, gps: Vec<Tag>) -> Vec<u8> {
        let size = |tags: &[Tag]| 6 + tags.len() * 12 + tags.iter().map(|t| if t.data.len() > 4 { t.data.len().next_multiple_of(2) } else { 0 }).sum::<usize>();
        let point = |id: u16, at: usize| Tag { id, kind: LONG, count: 1, data: self.b32(at as u32) };
        main.push(point(0x8769, 0));
        if !gps.is_empty() {
            main.push(point(0x8825, 0));
        }
        let exif_at = 8 + size(&main);
        let gps_at = exif_at + size(&exif);
        for t in &mut main {
            match t.id {
                0x8769 => t.data = self.b32(exif_at as u32),
                0x8825 => t.data = self.b32(gps_at as u32),
                _ => {}
            }
        }
        let mut out = if self.le { b"II*\0".to_vec() } else { b"MM\0*".to_vec() };
        out.extend(self.b32(8));
        for mut tags in [main, exif, gps] {
            if tags.is_empty() {
                continue;
            }
            tags.sort_by_key(|t| t.id);
            let mut values = Vec::new();
            let values_at = out.len() + 6 + tags.len() * 12;
            out.extend(self.b16(tags.len() as u16));
            for t in &tags {
                out.extend(self.b16(t.id));
                out.extend(self.b16(t.kind));
                out.extend(self.b32(t.count));
                if t.data.len() > 4 {
                    out.extend(self.b32((values_at + values.len()) as u32));
                    values.extend(&t.data);
                    if values.len() % 2 == 1 {
                        values.push(0);
                    }
                } else {
                    let mut v = t.data.clone();
                    v.resize(4, 0);
                    out.extend(v);
                }
            }
            out.extend([0; 4]); // no further directory
            out.extend(values);
        }
        out
    }
}

/// When the photo was taken, from a block made here: the camera's clock as if it
/// were UTC, and how many minutes that clock was ahead of UTC, if known.
pub fn moment(tiff: &[u8]) -> Option<(i64, Option<i64>)> {
    let e = exif::Reader::new().read_raw(tiff.to_vec()).ok()?;
    let text = |t| match &e.get_field(t, exif::In::PRIMARY)?.value {
        exif::Value::Ascii(v) => String::from_utf8(v.first()?.clone()).ok(),
        _ => None,
    };
    let wall = [exif::Tag::DateTimeOriginal, exif::Tag::DateTimeDigitized, exif::Tag::DateTime]
        .into_iter()
        .find_map(|t| media::parse_exif_datetime(text(t)?.as_bytes()))?;
    let zone = [exif::Tag::OffsetTimeOriginal, exif::Tag::OffsetTimeDigitized, exif::Tag::OffsetTime].into_iter().find_map(|t| {
        let z = text(t)?;
        let (h, m) = z.get(1..)?.split_once(':')?;
        let minutes = h.trim().parse::<i64>().ok()? * 60 + m.trim().parse::<i64>().ok()?;
        Some(if z.starts_with('-') { -minutes } else { minutes })
    });
    Some((wall, zone))
}

/// What older Nikons say only in their private notes.
struct Nikon {
    zone: Option<String>,
    lens: Option<([u32; 8], String)>,
}

fn nikon(d: &[u8]) -> Option<Nikon> {
    if d.get(..6)? != b"Nikon\0" {
        return None;
    }
    let t = Tiff::new(d.get(10..)?)?;
    let tags = t.dir(t.u32(4)? as usize);
    let find = |id: u16| tags.iter().find(|t| t.id == id).map(|t| &t.data);
    let zone = find(0x0024).and_then(|v| {
        let minutes = Tiff { d: v, le: t.le }.u16(0)? as i16;
        // Zero is what a camera says whose clock was set and time zone wasn't.
        // India has no summer time, whatever the camera was told.
        let summer = if v.get(2) == Some(&1) && minutes != 330 { 60 } else { 0 };
        let m = minutes + summer;
        (minutes != 0 && m.abs() <= 14 * 60).then(|| format!("{}{:02}:{:02}", if m < 0 { '-' } else { '+' }, m.abs() / 60, m.abs() % 60))
    });
    let lens = find(0x0084).and_then(|v| {
        let v = Tiff { d: v, le: t.le };
        let mut spec = [0u32; 8];
        for (i, s) in spec.iter_mut().enumerate() {
            *s = v.u32(i * 4)?;
        }
        let r = |i: usize| spec[i * 2] as f32 / spec[i * 2 + 1].max(1) as f32;
        let show = |v: f32| if (v - v.round()).abs() < 0.05 { format!("{v:.0}") } else { format!("{v:.1}") };
        if !(1.0..3000.0).contains(&r(0)) {
            return None;
        }
        let range = |a: f32, b: f32| if a == b { show(a) } else { format!("{}-{}", show(a), show(b)) };
        let bits = find(0x0083).and_then(|b| b.first().copied()).unwrap_or(0);
        let kind = if bits & 4 != 0 { "G" } else if bits & 2 != 0 { "D" } else { "" };
        let steady = if bits & 8 != 0 { " VR" } else { "" };
        Some((spec, format!("{}mm f/{}{kind}{steady}", range(r(0), r(1)), range(r(2), r(3)))))
    });
    Some(Nikon { zone, lens })
}

/// Put an EXIF block into a finished JPEG, right after its start.
pub fn put(jpeg: &[u8], tiff: &[u8]) -> Option<Vec<u8>> {
    let len = tiff.len() + 8;
    if jpeg.get(..2)? != [0xFF, 0xD8] || len > 0xFFFF {
        return None;
    }
    let mut out = Vec::with_capacity(jpeg.len() + len + 2);
    out.extend([0xFF, 0xD8, 0xFF, 0xE1, (len >> 8) as u8, len as u8]);
    out.extend(b"Exif\0\0");
    out.extend(tiff);
    out.extend(&jpeg[2..]);
    Some(out)
}

/// One picture in a JPEG file.
struct Shape {
    /// Its marked parts up to the picture data: the marker, where it starts, and
    /// where the next one does.
    parts: Vec<(u8, usize, usize)>,
    end: usize,
}

/// The picture that starts at `start`; none when it isn't whole.
fn shape(d: &[u8], start: usize) -> Option<Shape> {
    if d.get(start..start + 2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut parts = Vec::new();
    let mut i = start + 2;
    let mut data = false;
    loop {
        if *d.get(i)? != 0xFF {
            return None;
        }
        let marker = *d.get(i + 1)?;
        match marker {
            0xFF => i += 1, // filled up
            0xD9 => return Some(Shape { parts, end: i + 2 }),
            _ => {
                let len = u16::from_be_bytes([*d.get(i + 2)?, *d.get(i + 3)?]) as usize;
                let next = i + 2 + len;
                if len < 2 || next > d.len() {
                    return None;
                }
                data |= marker == 0xDA;
                if !data {
                    parts.push((marker, i, next));
                }
                i = next;
                // The picture itself goes on until a marker that isn't part of it.
                while marker == 0xDA {
                    i += d[i..].iter().position(|b| *b == 0xFF)?;
                    match *d.get(i + 1)? {
                        0 | 0xD0..=0xD7 => i += 2,
                        0xFF => i += 1,
                        _ => break,
                    }
                }
            }
        }
    }
}

const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const MORE_XMP: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";

fn find(d: &[u8], what: &[u8]) -> Option<usize> {
    d.windows(what.len()).position(|w| w == what)
}

/// The picture after the main one that says how bright its parts are on a screen
/// that can show more (Ultra HDR): from where to where.
fn gain_map(d: &[u8], after: usize) -> Option<(usize, usize)> {
    let start = after + d[after..].iter().position(|b| *b != 0)?;
    let s = shape(d, start)?;
    let says = |what: &[u8]| s.parts.iter().any(|(m, a, b)| matches!(m, 0xE1 | 0xE2) && find(&d[*a..*b], what).is_some());
    (says(b"hdr-gain-map") || says(b"iso:ts:21496")).then_some((start, s.end))
}

/// A JPEG without the place it was taken, its picture untouched to the last bit.
/// None when it isn't a whole JPEG: then nothing about it is sure.
///
/// What comes after the picture goes too: the clip of a motion photo has the place
/// in itself, and Samsung writes there in which country the phone was. Only the
/// picture that makes a photo HDR stays, or it would look flat afterwards; anything
/// about the place is blanked in it, and nothing before it changes its length,
/// because the file says how far on it is.
pub fn without_location(jpeg: &[u8]) -> Option<Vec<u8>> {
    let main = shape(jpeg, 0)?;
    let hdr = gain_map(jpeg, main.end);
    let mut out = jpeg[..2].to_vec();
    let mut from = 2;
    for (marker, a, b) in main.parts {
        from = b;
        let at = out.len();
        out.extend(&jpeg[a..b]);
        if !blank_place(marker, &mut out[at + 4..], hdr.is_some()) {
            match hdr {
                Some(_) => out[at + 4..].fill(0),
                None => out.truncate(at),
            }
        }
    }
    out.extend(&jpeg[from..main.end]);
    if let Some((start, end)) = hdr {
        let moved = out.len();
        out.extend(&jpeg[main.end..end]);
        for (marker, a, b) in shape(jpeg, start)?.parts {
            let body = &mut out[moved + a + 4 - main.end..moved + b - main.end];
            if !blank_place(marker, body, true) {
                body.fill(0);
            }
        }
    }
    Some(out)
}

/// Take the place out of one part of a JPEG, in its place. False: this part has to
/// go as a whole. `more`: another picture follows, and is listed.
fn blank_place(marker: u8, body: &mut [u8], more: bool) -> bool {
    match marker {
        0xE1 if body.starts_with(b"Exif\0\0") => blank_gps(&mut body[6..]),
        0xE1 if body.starts_with(XMP) => blank_xmp(&mut body[XMP.len()..]),
        // The rest of a long one, cut anywhere: copies of the original among it.
        0xE1 if body.starts_with(MORE_XMP) => return false,
        // The list of the pictures in the file.
        0xE2 if body.starts_with(b"MPF\0") => return more,
        // City, district, state and country, as photo programs write them.
        0xED => return !body.windows(3).any(|w| w[0] == 0x1C && w[1] == 2 && matches!(w[2], 90 | 92 | 95 | 100 | 101)),
        _ => {}
    }
    true
}

/// The same for the facts written as text: what says where becomes spaces, and a
/// motion photo becomes an ordinary one, because its clip is gone.
fn blank_xmp(x: &mut [u8]) {
    let part = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b':' | b'_' | b'-' | b'.');
    let mut i = 0;
    while i < x.len() {
        let len = x[i..].iter().take_while(|c| part(c)).count();
        if len == 0 {
            i += 1;
            continue;
        }
        let name = String::from_utf8_lossy(&x[i..i + len]).to_ascii_lowercase();
        let own = name.rsplit(':').next().unwrap_or_default();
        let place = ["gps", "latitude", "longitude"].iter().any(|w| name.contains(w))
            || matches!(own, "city" | "state" | "country" | "countrycode" | "countryname" | "provincestate" | "location" | "locationcreated" | "locationshown" | "sublocation");
        let clip = matches!(own, "motionphoto" | "microvideo");
        let next = i + len;
        i = match (place || clip).then(|| around(x, i, next)).flatten() {
            Some((from, to)) if place => {
                x[from..to].fill(b' ');
                to
            }
            Some((_, to)) => {
                if let Some(one) = x[next..to].iter().position(|c| *c == b'1') {
                    x[next + one] = b'0';
                }
                to
            }
            None => next,
        };
    }
}

/// From where to where an attribute, or an element with all that is in it, goes
/// whose name is at `a..b`. None for a word in a text.
fn around(x: &[u8], a: usize, b: usize) -> Option<(usize, usize)> {
    if a > 0 && x[a - 1] == b'<' {
        let open = b + find(&x[b..], b">")?;
        if x[open - 1] == b'/' {
            return Some((a - 1, open + 1));
        }
        let close = [b"</", &x[a..b], b">"].concat();
        return Some((a - 1, open + find(&x[open..], &close)? + close.len()));
    }
    let sign = b + x[b..].iter().position(|c| !c.is_ascii_whitespace())?;
    let quote = sign + 1 + x[sign + 1..].iter().position(|c| !c.is_ascii_whitespace())?;
    if x[sign] != b'=' || !matches!(x[quote], b'"' | b'\'') {
        return None;
    }
    let end = quote + 1 + x[quote + 1..].iter().position(|c| *c == x[quote])?;
    Some((a, end + 1))
}

fn blank_gps(d: &mut [u8]) {
    let mut wipe = Vec::new();
    {
        let Some(t) = Tiff::new(d) else { return };
        let Some(first) = t.u32(4).map(|v| v as usize) else { return };
        for i in 0..t.u16(first).unwrap_or(0) as usize {
            let e = first + 2 + i * 12;
            if t.u16(e) != Some(0x8825) {
                continue;
            }
            let Some(at) = t.u32(e + 8).map(|v| v as usize) else { continue };
            let n = t.u16(at).unwrap_or(0).min(64) as usize;
            for k in 0..n {
                let g = at + 2 + k * 12;
                let len = t.u16(g + 2).and_then(|k| SIZE.get(k as usize)).copied().unwrap_or(0) * t.u32(g + 4).unwrap_or(0) as usize;
                if len > 4 {
                    if let Some(from) = t.u32(g + 8) {
                        wipe.push((from as usize, len));
                    }
                }
            }
            wipe.push((at, 2 + n * 12));
        }
    }
    for (from, len) in wipe {
        if let Some(b) = from.checked_add(len).and_then(|to| d.get_mut(from..to)) {
            b.fill(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up original in either byte order, with everything a photo can have.
    fn original(le: bool) -> Vec<u8> {
        let t = Tiff { d: &[], le };
        let text = |id, s: &str| Tag { id, kind: ASCII, count: s.len() as u32 + 1, data: [s.as_bytes(), &[0]].concat() };
        let mut note = b"Nikon\0\x02\x10\0\0".to_vec();
        let nt = Tiff { d: &[], le: false };
        // Notes have one directory; the writer adds an empty second one, unread.
        let zone = Tag { id: 0x24, kind: 7, count: 4, data: [nt.b16(330), vec![0, 2]].concat() };
        let lens: Vec<u8> = [180u32, 10, 550, 10, 35, 10, 56, 10].iter().flat_map(|v| nt.b32(*v)).collect();
        note.extend(nt.write(vec![zone, Tag { id: 0x83, kind: 1, count: 1, data: vec![14] }, Tag { id: 0x84, kind: RATIONAL, count: 4, data: lens }], Vec::new(), Vec::new()));
        t.write(
            vec![text(0x010F, "NIKON CORPORATION"), text(0x0110, "NIKON D5200\0\0\0 \0"), Tag { id: 0x0112, kind: SHORT, count: 1, data: t.b16(6) }],
            vec![
                text(0x9003, "2016:10:17 11:20:05"),
                Tag { id: 0x927C, kind: 7, count: note.len() as u32, data: note },
                Tag { id: 0x829A, kind: RATIONAL, count: 1, data: [t.b32(1), t.b32(250)].concat() },
            ],
            vec![text(1, "N"), Tag { id: 2, kind: RATIONAL, count: 3, data: [12u32, 1, 58, 1, 30, 1].iter().flat_map(|v| t.b32(*v)).collect() }],
        )
    }

    fn read(tiff: Vec<u8>) -> exif::Exif {
        exif::Reader::new().read_raw(tiff).unwrap()
    }

    #[test]
    fn facts_survive_in_both_byte_orders() {
        for le in [true, false] {
            let e = read(rebuilt(&original(le), &Facts { w: 6000, h: 4000, location: true }).unwrap());
            let show = |t| e.get_field(t, exif::In::PRIMARY).map(|f| f.display_value().to_string()).unwrap_or_default();
            assert_eq!(show(exif::Tag::Model), "\"NIKON D5200\"");
            assert_eq!(show(exif::Tag::DateTimeOriginal), "2016-10-17 11:20:05");
            assert_eq!(show(exif::Tag::OffsetTimeOriginal), "\"+05:30\"");
            assert_eq!(show(exif::Tag::ExposureTime), "1/250");
            assert_eq!(show(exif::Tag::LensModel), "\"18-55mm f/3.5-5.6G VR\"");
            assert_eq!(e.get_field(exif::Tag::Orientation, exif::In::PRIMARY).unwrap().value.get_uint(0), Some(1));
            assert_eq!(show(exif::Tag::PixelXDimension), "6000");
            assert!(show(exif::Tag::GPSLatitude).starts_with("12 deg 58 min"), "{}", show(exif::Tag::GPSLatitude));
            assert!(e.get_field(exif::Tag::MakerNote, exif::In::PRIMARY).is_none());
            // 11:20:05 in India.
            let block = rebuilt(&original(le), &Facts { w: 1, h: 1, location: true }).unwrap();
            assert_eq!(moment(&block), Some((1_476_703_205, Some(330))));
        }
    }

    #[test]
    fn location_can_be_left_out() {
        let small = Facts { w: 10, h: 10, location: false };
        let e = read(rebuilt(&original(true), &small).unwrap());
        assert!(e.get_field(exif::Tag::GPSLatitude, exif::In::PRIMARY).is_none());
        // And taken out of a JPEG that is otherwise left as it is.
        let jpeg = put(&[0xFF, 0xD8, 0xFF, 0xDA, 0, 2, 7, 7, 0xFF, 0xD9], &original(false)).unwrap();
        let clean = without_location(&jpeg).unwrap();
        assert_eq!(clean.len(), jpeg.len());
        let e = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(&clean)).unwrap();
        assert!(e.get_field(exif::Tag::GPSLatitude, exif::In::PRIMARY).is_none());
        assert!(e.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY).is_some());
    }

    fn part(marker: u8, body: &[&[u8]]) -> Vec<u8> {
        let body = body.concat();
        [&[0xFF, marker], &(body.len() as u16 + 2).to_be_bytes()[..], &body].concat()
    }
    fn picture(parts: &[Vec<u8>]) -> Vec<u8> {
        [&[0xFF, 0xD8][..], &parts.concat(), &[0xFF, 0xDA, 0, 2, 7, 0xFF, 0, 9, 0xFF, 0xD0, 8, 0xFF, 0xD9]].concat()
    }

    #[test]
    fn what_follows_the_picture_goes_but_not_what_makes_it_hdr() {
        let facts = b"<x a:MotionPhoto=\"1\" exif:GPSLatitude=\"12,58N\" drone-dji:GpsLongitude = '77.5'><photoshop:City>Pune</photoshop:City><b:MicroVideo>1</b:MicroVideo><dc:title>Location: 1 =</dc:title></x>";
        let exif = put(&[0xFF, 0xD8], &original(false)).unwrap()[2..].to_vec();
        let main = picture(&[exif, part(0xE1, &[XMP, facts]), part(0xE1, &[MORE_XMP, b"copy"]), part(0xE2, &[b"MPF\0list"]), part(0xED, &[b"8BIM\x1c\x02\x5aPune"])]);
        let has = |d: &[u8], what: &str| find(d, what.as_bytes()).is_some();
        // A motion photo: the clip and the maker's notes after it.
        let clean = without_location(&[&main[..], b"\0\0MotionPhoto_Data ftyp +12.97+77.59 MCC_Data404 SEFT"].concat()).unwrap();
        assert!(clean.ends_with(&[8, 0xFF, 0xD9]) && !has(&clean, "MPF") && !has(&clean, "copy"));
        for word in ["12,58", "77.5", "Pune", "GPS", "Gps", "ftyp", "404"] {
            assert!(!has(&clean, word), "{word}");
        }
        assert!(has(&clean, "a:MotionPhoto=\"0\"") && has(&clean, "<b:MicroVideo>0<") && has(&clean, "Location: 1 ="));
        // HDR: the second picture stays where the file says it is, without the place.
        let map = picture(&[part(0xE1, &[XMP, b"<hdr-gain-map exif:GPSLatitude=\"12,58N\"/>"])]);
        let clean = without_location(&[&main[..], &map, b"ftyp clip"].concat()).unwrap();
        assert_eq!(clean.len(), main.len() + map.len());
        assert!(has(&clean[main.len()..], "hdr-gain-map") && has(&clean, "MPF") && !has(&clean, "12,58") && !has(&clean, "ftyp") && !has(&clean, "copy"));
        // Another second picture (a preview, the other lens) goes.
        let other = picture(&[]);
        assert!(without_location(&[&main[..], &other].concat()).unwrap().len() < main.len());
        // One that is cut off is made anew.
        assert!(without_location(&main[..main.len() - 2]).is_none() && without_location(b"PNG").is_none());
    }

    #[test]
    fn rubbish_gives_nothing() {
        assert!(rebuilt(b"II*\0\xff\xff\xff\xff", &Facts { w: 1, h: 1, location: true }).is_none());
        assert!(rebuilt(b"hello", &Facts { w: 1, h: 1, location: true }).is_none());
    }
}
