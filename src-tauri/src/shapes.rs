//! How wide and how tall a photo or clip is as you see it (turned upright),
//! read from the file's header alone. The grid lays photos out in their own
//! shape, so it needs these before any picture has been decoded: at most a few
//! hundred KB per file, and remembered in the catalog (`shapes`).

use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use crate::media::{self, Kind};

/// `None` when the header doesn't say: the grid then assumes an ordinary photo.
pub fn shape_of(path: &Path, kind: Kind) -> Option<(u32, u32)> {
    match kind {
        Kind::Raw => {
            let size = crate::raw::preview_size(path)?;
            Some(upright(size, media::orientation(path)))
        }
        Kind::Video => mp4_shape(&mut std::fs::File::open(path).ok()?),
        Kind::Image => match media::ext_lower(path).as_str() {
            "jpg" | "jpeg" => jpeg_shape(path),
            "heic" | "heif" => media::heif_shape(path),
            _ => Some(upright(image::image_dimensions(path).ok()?, media::orientation(path))),
        },
        Kind::Other => None,
    }
}

/// EXIF orientations 5 to 8 lie on their side.
fn upright((w, h): (u32, u32), orientation: u16) -> (u32, u32) {
    if orientation >= 5 { (h, w) } else { (w, h) }
}

fn jpeg_shape(path: &Path) -> Option<(u32, u32)> {
    // Past the EXIF block and its thumbnail, which come before the size.
    let mut head = Vec::new();
    std::fs::File::open(path).ok()?.take(256 * 1024).read_to_end(&mut head).ok()?;
    let size = media::jpeg_size(&head).or_else(|| image::image_dimensions(path).ok())?;
    let turned = exif::Reader::new()
        .read_from_container(&mut Cursor::new(&head))
        .ok()
        .and_then(|e| e.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?.value.get_uint(0))
        .unwrap_or(1);
    Some(upright(size, turned as u16))
}

/// The picture track of an MP4/MOV, turned the way its matrix says: a phone
/// films upright video lying down and notes the turn.
fn mp4_shape<R: Read + Seek>(f: &mut R) -> Option<(u32, u32)> {
    let end = f.seek(SeekFrom::End(0)).ok()?;
    let (moov, moov_end) = boxes(f, 0, end).into_iter().find(|b| &b.0 == b"moov").map(|b| (b.1, b.2))?;
    for (kind, at, to) in boxes(f, moov, moov_end) {
        if &kind != b"trak" {
            continue;
        }
        let Some((_, tk, tk_end)) = boxes(f, at, to).into_iter().find(|b| &b.0 == b"tkhd") else { continue };
        let mut body = vec![0u8; (tk_end - tk).min(96) as usize];
        f.seek(SeekFrom::Start(tk)).ok()?;
        f.read_exact(&mut body).ok()?;
        // Dates and duration are 8 bytes each in version 1, 4 in version 0.
        let matrix = if body[0] == 1 { 52 } else { 40 };
        let int = |o: usize| Some(i32::from_be_bytes(body.get(o..o + 4)?.try_into().ok()?));
        let (a, b, w, h) = (int(matrix)?, int(matrix + 4)?, int(matrix + 36)? >> 16, int(matrix + 40)? >> 16);
        if w > 0 && h > 0 {
            let on_its_side = a == 0 && b != 0;
            return Some(if on_its_side { (h as u32, w as u32) } else { (w as u32, h as u32) });
        }
    }
    None
}

/// The boxes between two offsets: type, start and end of the contents.
fn boxes<R: Read + Seek>(f: &mut R, mut at: u64, end: u64) -> Vec<([u8; 4], u64, u64)> {
    let mut out = Vec::new();
    while at + 8 <= end && out.len() < 256 {
        let mut head = [0u8; 16];
        if f.seek(SeekFrom::Start(at)).is_err() || f.read_exact(&mut head[..8]).is_err() {
            break;
        }
        let kind = [head[4], head[5], head[6], head[7]];
        let (size, header) = match u32::from_be_bytes([head[0], head[1], head[2], head[3]]) {
            0 => (end - at, 8),
            1 => {
                if f.read_exact(&mut head[8..]).is_err() {
                    break;
                }
                (u64::from_be_bytes(head[8..].try_into().unwrap()), 16)
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(body);
        v
    }
    fn track(a: i32, b: i32, w: i32, h: i32) -> Vec<u8> {
        let mut body = vec![0u8; 84];
        body[40..44].copy_from_slice(&a.to_be_bytes());
        body[44..48].copy_from_slice(&b.to_be_bytes());
        body[76..80].copy_from_slice(&(w << 16).to_be_bytes());
        body[80..84].copy_from_slice(&(h << 16).to_be_bytes());
        bx(b"trak", &bx(b"tkhd", &body))
    }
    fn mov(tracks: &[Vec<u8>]) -> Vec<u8> {
        let mut f = bx(b"ftyp", b"isom0000");
        f.extend(bx(b"mdat", &[0u8; 500]));
        f.extend(bx(b"moov", &tracks.concat()));
        f
    }

    #[test]
    fn a_clip_is_as_wide_as_it_looks() {
        let of = |b: Vec<u8>| mp4_shape(&mut Cursor::new(b));
        let one = 1 << 16;
        assert_eq!(of(mov(&[track(one, 0, 3840, 2160)])), Some((3840, 2160)));
        assert_eq!(of(mov(&[track(0, one, 3840, 2160)])), Some((2160, 3840)));
        // A sound track first has no size of its own.
        assert_eq!(of(mov(&[track(one, 0, 0, 0), track(0, -one, 1920, 1080)])), Some((1080, 1920)));
        assert_eq!(of(mov(&[track(one, 0, 0, 0)])), None);
        let whole = mov(&[track(one, 0, 640, 480)]);
        for n in 0..whole.len() {
            assert_eq!(of(whole[..n].to_vec()), None, "cut at {n}");
        }
    }
}
