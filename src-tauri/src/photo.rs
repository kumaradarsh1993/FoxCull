//! Opening any photo for the engine, whatever kind of file it is.

use std::path::Path;

use crate::develop::Picture;
use crate::frame::Frame;
use crate::media::{self, Kind};
use crate::raw_decode::{self, Opened, Size};
use crate::{icc, raw, thumbs};

/// Open `path` for developing.
pub fn open(path: &Path, size: Size) -> Result<Opened, String> {
    match media::classify(path) {
        Kind::Raw if raw::is_jpeg(path) => from_image(path, Kind::Raw, size),
        Kind::Raw => raw_decode::open(path, size, raw::preview_in),
        Kind::Image => from_image(path, Kind::Image, size),
        _ => Err("this is not a photo".into()),
    }
}

/// Open `path` and keep only what its frame keeps, still as large as `size` asks:
/// half of a photo is read twice as large.
pub fn open_framed(path: &Path, size: Size, frame: Option<&Frame>) -> Result<Opened, String> {
    let Some(f) = frame else { return open(path, size) };
    framed(open(path, enlarged(path, size, f))?, size, f)
}
pub fn open_tile_framed(path: &Path, kind: Kind, edge: usize, frame: Option<&Frame>) -> Result<Opened, String> {
    let Some(f) = frame else { return open_tile(path, kind, edge) };
    let size = enlarged(path, Size::Quick(edge), f);
    framed(open_tile(path, kind, size.edge().unwrap_or(edge))?, Size::Quick(edge), f)
}
fn framed(o: Opened, size: Size, f: &Frame) -> Result<Opened, String> {
    Ok(Opened { picture: f.of(&o.picture, size.edge().unwrap_or(usize::MAX)), ..o })
}

/// The size to open a photo at so that what its frame keeps is `size`.
pub fn enlarged(path: &Path, size: Size, f: &Frame) -> Size {
    // Not known (a HEIC): 3 to 2 is close enough for this.
    let (w, h) = shape(path).unwrap_or((3000, 2000));
    let more = |e: usize| (e as f64 * f.zoom(w, h)).ceil() as usize;
    match size {
        Size::Full => Size::Full,
        Size::Edge(e) => Size::Edge(more(e)),
        Size::Quick(e) => Size::Quick(more(e)),
    }
}

/// Width and height the right way up, from the start of the file.
pub fn shape(path: &Path) -> Option<(usize, usize)> {
    let (w, h) = match media::classify(path) {
        Kind::Raw => raw::preview_size(path)?,
        _ => image::image_dimensions(path).ok()?,
    };
    let (w, h) = (w as usize, h as usize);
    Some(if media::orientation(path) >= 5 { (h, w) } else { (w, h) })
}

/// The same from the picture a RAW carries inside: for small tiles, where a real
/// decode would take ten times as long and look no different.
pub fn open_tile(path: &Path, kind: Kind, edge: usize) -> Result<Opened, String> {
    from_image(path, kind, Size::Quick(edge))
}

fn from_image(path: &Path, kind: Kind, size: Size) -> Result<Opened, String> {
    let edge = size.edge();
    let (rgb, profile, full) = if matches!(media::ext_lower(path).as_str(), "heic" | "heif") {
        let img = heic(path, edge)?;
        // Already upright, and ffmpeg gives no profile along.
        (img, None, None)
    } else {
        // The JPEG decoder can stop at half or a quarter of the size.
        let max = edge.map_or(u32::MAX, |e| (e as u32).max(thumbs::LOUPE_HD));
        let max = if edge.is_some_and(|e| e < 700) { edge.unwrap_or(0) as u32 } else { max };
        let (img, profile) = thumbs::load_source(path, kind, max)?;
        let full = match kind {
            Kind::Raw => raw::preview_size(path),
            _ => image::image_dimensions(path).ok(),
        };
        // Shrunk before it is turned: turning a full photo takes as long as reading it.
        let img = match edge {
            Some(e) if img.width().max(img.height()) as usize > 2 * e => image::DynamicImage::ImageRgb8(thumbs::shrink(img, 2 * e as u32)?),
            _ => img,
        };
        (thumbs::apply_orientation(img, media::orientation(path)).into_rgb8(), profile, full)
    };
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let profile = profile.and_then(|p| icc::read(&p));
    let mut picture: Picture = raw_decode::from_rgb(rgb.into_raw(), w, h, edge, profile.as_ref());
    if let Some((w, h)) = full {
        picture.full_edge = picture.full_edge.max(w.max(h) as usize);
    }
    Ok(Opened { picture, note: None, match_error: None, took: String::new() })
}

/// HEIC goes through the bundled ffmpeg, which wants a file to write to.
fn heic(path: &Path, edge: Option<usize>) -> Result<image::RgbImage, String> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let ff = crate::video::ffmpeg_path().ok_or("HEIC photos need the bundled ffmpeg")?;
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("foxcull-heic-{}-{n}.jpg", std::process::id()));
    let max = edge.map_or(16_000, |e| e as u32);
    let img = crate::video::decode_still(&ff, path, &tmp, max)
        .and_then(|_| image::open(&tmp).map_err(|e| e.to_string()))
        .map(|i| i.into_rgb8());
    let _ = std::fs::remove_file(&tmp);
    img
}
