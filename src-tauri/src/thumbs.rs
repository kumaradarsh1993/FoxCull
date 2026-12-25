//! Orientation-baked, disk-cached thumbnails (and larger loupe previews).
//!
//! Cache filename is a hash of (abs path, mtime, size, max-edge), so editing or
//! replacing a file (mtime/size change) or asking for a different size produces a
//! fresh entry and stale ones are simply never referenced again.
//!
//! CRITICAL: orientation is deliberately NOT in the key. Orientation is a property
//! of the file's bytes, so it cannot change unless mtime/size already does — adding
//! it to the key bought nothing, but reading it (which OPENS the original file to
//! parse its EXIF header) on every cache *lookup* turned a cheap of cache hits into
//! a seek storm against the originals. On a spinning disk, revisiting a folder of
//! already-cached thumbnails meant hundreds of original-file opens just to rebuild
//! keys — the "(Not Responding) that recovers if you wait" freeze. We now read
//! orientation ONLY when actually generating a missing thumbnail.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::Instant;

use image::DynamicImage;

use crate::develop::Develop;
use crate::media::{self, Kind};
use crate::raw_decode::Size;

/// Every long edge the app asks for: grid and strip tiles (`thumbTier` in
/// `display.svelte.ts`), then the two Focus sizes. Deleting a file removes its
/// cache at each of these; the list used to be 320 and 1920 only, so the 192
/// and 480 px files of every deleted photo stayed behind for good.
pub const TIERS: [u32; 8] = [192, 320, 480, 640, 960, 1280, LOUPE_HD, LOUPE_4K];
/// The picture for a whole window, on an ordinary screen and on a 4K one.
pub const LOUPE_HD: u32 = 1920;
pub const LOUPE_4K: u32 = 3840;

/// Where Focus previews made the old way (see `FOCUS_RENDER`) would be, so that
/// deleting a photo takes those along too.
pub fn retired_paths(cache_dir: &Path, path: &Path) -> Vec<PathBuf> {
    let Ok(meta) = std::fs::metadata(path) else { return Vec::new() };
    let mtime = mtime_secs(&meta);
    let abs = path.to_string_lossy();
    [LOUPE_HD, LOUPE_4K]
        .map(|max| cache_dir.join(format!("{}.jpg", hashed_name(&abs, mtime, meta.len(), max, None))))
        .to_vec()
}

fn mtime_secs(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The cache file path for `path` at long-edge `max` (whether or not it exists
/// yet). Used both by `ensure` and by cleanup-on-delete to find the exact file
/// to remove. Reads the file's metadata (a cheap stat), so call it while the file
/// still exists — but never opens the file, so it stays fast on a spinning disk.
pub fn cache_path(cache_dir: &Path, path: &Path, max: u32) -> Option<PathBuf> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = mtime_secs(&meta);
    let abs = path.to_string_lossy().to_string();
    Some(cache_dir.join(format!("{}.jpg", cache_key(&abs, mtime, meta.len(), max))))
}

/// Focus previews are named by how they were made as well. Until 24-Dec-2026
/// they were shrunk by skipping pixels, which measured 33 dB against a careful
/// shrink of the same photo where today's reach 43, and these are the pictures
/// focus is judged on. A new number makes every photo get a fresh one the next
/// time it is opened; `ensure` removes the one it replaces.
const FOCUS_RENDER: u32 = 2;

/// Where a developed photo's picture goes: beside the plain one, under a name that
/// changes with every setting (`Develop::key`), so an old edit is never shown.
pub fn developed_path(cache_dir: &Path, path: &Path, max: u32, d: &Develop) -> Option<PathBuf> {
    let plain = cache_path(cache_dir, path, max)?;
    Some(cache_dir.join(format!("{}-{:016x}.jpg", plain.file_stem()?.to_string_lossy(), d.key())))
}

/// Remove every picture of `path` made with these settings.
pub fn forget_developed(cache_dir: &Path, path: &Path, d: &Develop) {
    for out in TIERS.iter().filter_map(|max| developed_path(cache_dir, path, *max, d)) {
        let _ = std::fs::remove_file(out);
    }
}

/// Tiles come from the picture inside a RAW, which is all a tile can show; the
/// Focus sizes from the sensor's own data, as an export would.
fn render_developed(path: &Path, kind: Kind, max: u32, d: &Develop, tmp: &Path) -> Result<(), String> {
    let photo = if max >= LOUPE_HD {
        crate::photo::open_framed(path, if max > LOUPE_HD { Size::Edge(max as usize) } else { Size::Quick(max as usize) }, d.frame())?
    } else {
        crate::photo::open_tile_framed(path, kind, max as usize, d.frame())?
    };
    let p = &photo.picture;
    let rgb = crate::develop::render(p, d, crate::develop::Channels::Rgb);
    let rgb = image::RgbImage::from_raw(p.w as u32, p.h as u32, rgb).ok_or("the picture has an odd size")?;
    write_jpeg(tmp, &rgb, max, None)
}

fn cache_key(abs: &str, mtime: i64, size: u64, max: u32) -> String {
    if max >= LOUPE_HD {
        return hashed_name(abs, mtime, size, max, Some(FOCUS_RENDER));
    }
    hashed_name(abs, mtime, size, max, None)
}

fn hashed_name(abs: &str, mtime: i64, size: u64, max: u32, render: Option<u32>) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    abs.hash(&mut h);
    mtime.hash(&mut h);
    size.hash(&mut h);
    max.hash(&mut h);
    if let Some(v) = render {
        v.hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

/// Bake the EXIF orientation into the pixels so the output is always upright —
/// this is the fix for "portrait phone photos showing up sideways". Also used
/// by the JPEG export (the RAW embedded preview carries no orientation tag).
pub fn apply_orientation(img: DynamicImage, o: u16) -> DynamicImage {
    match o {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

/// Read a JPEG that will be shown `max` pixels wide.
///
/// For a tile, the scaled decoder is quickest. For a Focus preview it is not:
/// that needs most of the photo's pixels anyway, and the `image` crate's
/// vectorised decoder reads ALL of a 12-24 MP photo in 67 ms where the scaled one
/// takes 100-120 (measured 24-Dec-2026). Very large photos stay on the scaled
/// path, because a full 200 MP phone photo is 600 MB of pixels.
fn decode_jpeg(bytes: &[u8], max: u32) -> Option<DynamicImage> {
    const FULL_DECODE_MAX_PX: u64 = 40_000_000;
    let full = || image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg).ok();
    let small_enough = || {
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg)
            .into_dimensions()
            .is_ok_and(|(w, h)| w as u64 * h as u64 <= FULL_DECODE_MAX_PX)
    };
    if max >= LOUPE_HD && small_enough() {
        if let Some(img) = full() {
            return Some(img);
        }
    }
    decode_jpeg_scaled(bytes, max).or_else(full)
}

/// DCT-scaled JPEG decode: ask the decoder for the smallest 1/1·1/2·1/4·1/8
/// scale that still covers `max`, so a 50MP phone JPEG targeted at a 320px
/// thumbnail does ~1/64th of the IDCT work. Returns `None` for color spaces we
/// don't fast-path (CMYK/16-bit) or on any decode hiccup, so the caller falls
/// back to the full `image` decoder for correctness.
fn decode_jpeg_scaled(bytes: &[u8], max: u32) -> Option<DynamicImage> {
    use jpeg_decoder::{Decoder, PixelFormat};
    let mut dec = Decoder::new(std::io::Cursor::new(bytes));
    dec.scale(max as u16, max as u16).ok()?;
    let pixels = dec.decode().ok()?;
    let info = dec.info()?;
    let (w, h) = (info.width as u32, info.height as u32);
    match info.pixel_format {
        PixelFormat::RGB24 => image::RgbImage::from_raw(w, h, pixels).map(DynamicImage::ImageRgb8),
        PixelFormat::L8 => image::GrayImage::from_raw(w, h, pixels).map(DynamicImage::ImageLuma8),
        // CMYK32 / L16 are rare (not phone photos) — let the caller full-decode.
        _ => None,
    }
}

/// Fast path for grid thumbnails: decode ONLY the EXIF-embedded thumbnail that
/// phones/cameras store in the file header. Reads just the first ~768 KB (not the
/// whole multi-MB file) and decodes a ~512px image, so this is ~7x less disk I/O
/// and a near-instant decode. Also returns the file's ICC profile (the APP2
/// segments sit in the same head bytes) so the cached thumbnail keeps its colors.
/// Returns `None` if there's no embedded thumbnail or it's too small to look
/// crisp at `max` — the caller then full-decodes.
fn embedded_thumb(path: &Path, max: u32) -> Option<(DynamicImage, Option<Vec<u8>>)> {
    use std::io::Read;
    let f = std::fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(768 * 1024);
    f.take(768 * 1024).read_to_end(&mut buf).ok()?;
    let jpg = media::embedded_thumbnail_jpeg(&buf)?;
    let img = image::load_from_memory(jpg).ok()?;
    // Accept only if the embedded thumb fills at least 75% of the target edge,
    // otherwise it'd look soft (some cameras embed a tiny 160px thumbnail).
    let long = img.width().max(img.height());
    if long * 4 >= max * 3 {
        let icc = media::icc_from_jpeg(&buf);
        Some((img, icc))
    } else {
        None
    }
}

/// Decoded source image plus its ICC color profile (when the source carries
/// one), so re-encoded thumbnails/previews keep wide-gamut colors instead of
/// silently being reinterpreted as sRGB.
pub fn load_source(path: &Path, kind: Kind, max: u32) -> Result<(DynamicImage, Option<Vec<u8>>), String> {
    match kind {
        // RAW: pull the embedded full-res JPEG preview rather than demosaic,
        // and DCT-scale that preview too. The profile (sRGB or — if the camera
        // was set to AdobeRGB — that) rides along in the preview's APP2.
        Kind::Raw => {
            let jpg = crate::raw::read_preview(path, max)?;
            let icc = media::icc_from_jpeg(&jpg);
            decode_jpeg(&jpg, max)
                .map(|i| (i, icc))
                .ok_or_else(|| "the RAW file's embedded preview could not be read".to_string())
        }
        _ => {
            // Fast path for the dominant case (95% of the user's library is
            // phone JPEG): read once, DCT-scaled decode from memory.
            if matches!(media::ext_lower(path).as_str(), "jpg" | "jpeg") {
                if let Ok(bytes) = std::fs::read(path) {
                    let icc = media::icc_from_jpeg(&bytes);
                    if let Some(img) = decode_jpeg(&bytes, max) {
                        return Ok((img, icc));
                    }
                }
            }
            image::open(path).map(|i| (i, None)).map_err(|e| e.to_string())
        }
    }
}

/// Splice an ICC profile into an existing JPEG file as APP2 `ICC_PROFILE`
/// segment(s), inserted after any APP0/APP1 headers. The `image` crate's
/// encoder writes untagged JPEGs, which the webview renders as sRGB — for a
/// Display P3 / AdobeRGB source that visibly mutes the colors. This puts the
/// source's profile back so the browser color-manages the preview correctly.
pub fn embed_icc(out: &Path, icc: &[u8]) -> std::io::Result<()> {
    const SIG: &[u8] = b"ICC_PROFILE\0";
    const MAX_DATA: usize = 65533 - SIG.len() - 2; // segment length field max minus headers
    let data = std::fs::read(out)?;
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return Ok(()); // not a JPEG we understand — leave it untouched
    }
    // Insert after the APP0/APP1 run (JFIF/EXIF first, per convention).
    let mut pos = 2usize;
    while pos + 4 <= data.len()
        && data[pos] == 0xFF
        && (data[pos + 1] == 0xE0 || data[pos + 1] == 0xE1)
    {
        let len = ((data[pos + 2] as usize) << 8) | data[pos + 3] as usize;
        if len < 2 || pos + 2 + len > data.len() {
            return Ok(());
        }
        pos += 2 + len;
    }
    let chunks: Vec<&[u8]> = icc.chunks(MAX_DATA).collect();
    let count = chunks.len().min(255) as u8;
    let mut seg = Vec::with_capacity(icc.len() + 32 * chunks.len());
    for (idx, chunk) in chunks.iter().enumerate().take(255) {
        let len = 2 + SIG.len() + 2 + chunk.len();
        seg.push(0xFF);
        seg.push(0xE2);
        seg.push((len >> 8) as u8);
        seg.push((len & 0xFF) as u8);
        seg.extend_from_slice(SIG);
        seg.push(idx as u8 + 1);
        seg.push(count);
        seg.extend_from_slice(chunk);
    }
    let mut rebuilt = Vec::with_capacity(data.len() + seg.len());
    rebuilt.extend_from_slice(&data[..pos]);
    rebuilt.extend_from_slice(&seg);
    rebuilt.extend_from_slice(&data[pos..]);
    std::fs::write(out, rebuilt)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small picture keeps its size, a large one is brought down to the edge
    /// asked for, and no half-written file is left beside either.
    #[test]
    fn previews_shrink_but_never_grow() {
        let dir = std::env::temp_dir().join(format!("foxcull-tier-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, w, h| {
            let p = dir.join(name);
            image::RgbImage::from_fn(w, h, |x, y| image::Rgb([x as u8, y as u8, 90])).save(&p).unwrap();
            p
        };
        let size = |p: &Path, max| {
            let out = ensure(&dir, p, Kind::Image, max).unwrap();
            assert_eq!(Some(&out), cache_path(&dir, p, max).as_ref(), "cleanup must find the same file");
            image::image_dimensions(out).unwrap()
        };
        let small = make("small.png", 800, 600);
        assert_eq!(size(&small, LOUPE_HD), (800, 600));
        assert_eq!(size(&small, LOUPE_4K), (800, 600));
        let large = make("large.png", 4200, 2800);
        assert_eq!(size(&large, LOUPE_HD), (1920, 1280));
        assert_eq!(size(&large, LOUPE_4K), (3840, 2560));
        assert_eq!(size(&large, 640), (640, 427));
        let parts = std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "part")).count();
        assert_eq!(parts, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Round-trip: encode a JPEG, splice a profile in, read it back out, and
    /// confirm the image still decodes.
    #[test]
    fn a_file_is_built_once_and_never_half_written() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let dir = std::env::temp_dir().join(format!("foxcull-once-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("a.jpg");
        let built = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    build_file(&out, |tmp| {
                        assert!(!out.exists(), "the finished name only appears when it is finished");
                        built.fetch_add(1, Ordering::SeqCst);
                        std::fs::write(tmp, b"half").unwrap();
                        std::thread::sleep(std::time::Duration::from_millis(40));
                        std::fs::write(tmp, b"whole").map_err(|e| e.to_string())
                    })
                    .unwrap();
                    assert_eq!(std::fs::read(&out).unwrap(), b"whole");
                });
            }
        });
        assert_eq!(built.load(Ordering::SeqCst), 1);

        // A build that starts another one for the same file must not wait for itself.
        let inner = dir.join("b.jpg");
        build_file(&inner, |tmp| {
            build_file(&inner, |t| std::fs::write(t, b"in").map_err(|e| e.to_string()))?;
            std::fs::write(tmp, b"out").map_err(|e| e.to_string())
        })
        .unwrap();

        // A failure says so, leaves nothing behind, and can be tried again.
        let bad = dir.join("c.jpg");
        let fail = build_file(&bad, |tmp| {
            std::fs::write(tmp, b"x").unwrap();
            Err("no".into())
        });
        assert_eq!(fail, Err("no".to_string()));
        assert!(!bad.exists());
        build_file(&bad, |tmp| std::fs::write(tmp, b"y").map_err(|e| e.to_string())).unwrap();
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 3, "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn icc_embed_roundtrip() {
        let dir = std::env::temp_dir().join("foxcull-icc-test");
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("t.jpg");
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            8,
            8,
            image::Rgb([200, 90, 30]),
        ));
        img.save(&out).unwrap();
        let profile: Vec<u8> = (0u8..255).cycle().take(200_000).collect(); // forces multi-chunk
        embed_icc(&out, &profile).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        let got = crate::media::icc_from_jpeg(&bytes).expect("profile back out");
        assert_eq!(got, profile);
        image::load_from_memory(&bytes).expect("JPEG still decodes after splice");
        let _ = std::fs::remove_file(&out);
    }
}

/// Shrink to `max` on the long edge, never enlarge. `thumbnail` also enlarges,
/// so an 800 px WhatsApp photo was blown up to 1920, cached at that size and
/// looked no better for it.
///
/// `fast_image_resize` uses the CPU's vector instructions; the `image` crate's
/// own `thumbnail` does not, and took 166 ms of a 4K preview where this takes 58.
pub fn shrink(img: DynamicImage, max: u32) -> Result<image::RgbImage, String> {
    use fast_image_resize as fr;
    let src = img.into_rgb8();
    let (w, h) = src.dimensions();
    let long = w.max(h);
    if long <= max {
        return Ok(src);
    }
    let fit = |v: u32| ((v as f64 * max as f64 / long as f64).round() as u32).max(1);
    let (nw, nh) = (fit(w), fit(h));
    let src = fr::images::Image::from_vec_u8(w, h, src.into_raw(), fr::PixelType::U8x3)
        .map_err(|e| e.to_string())?;
    let mut dst = fr::images::Image::new(nw, nh, fr::PixelType::U8x3);
    let how = fr::ResizeOptions::new()
        .resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::CatmullRom));
    fr::Resizer::new().resize(&src, &mut dst, &how).map_err(|e| e.to_string())?;
    image::RgbImage::from_raw(nw, nh, dst.into_vec()).ok_or_else(|| "resize size mismatch".into())
}

/// Tiles are stored at 75. A picture that fills the screen is what focus and
/// noise get judged on, so it is stored better than that; its colour goes at
/// half resolution, as in the camera's own files, which saves a third of the time.
fn write_jpeg(tmp: &Path, rgb: &image::RgbImage, max: u32, icc: Option<&[u8]>) -> Result<(), String> {
    use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
    let (quality, sampling) = if max >= LOUPE_HD {
        (88, SamplingFactor::F_2_2)
    } else {
        (75, SamplingFactor::F_1_1)
    };
    let side = |v: u32| u16::try_from(v).map_err(|_| "picture too large for a preview".to_string());
    let mut bytes = Vec::with_capacity(rgb.as_raw().len() / 8);
    let mut enc = Encoder::new(&mut bytes, quality);
    enc.set_sampling_factor(sampling);
    enc.encode(rgb.as_raw(), side(rgb.width())?, side(rgb.height())?, ColorType::Rgb)
        .map_err(|e| e.to_string())?;
    std::fs::write(tmp, &bytes).map_err(|e| e.to_string())?;
    if let Some(icc) = icc {
        let _ = embed_icc(tmp, icc); // best-effort: an untagged preview beats none
    }
    Ok(())
}

/// Make the cache file `out` exactly once, however many places ask for it.
///
/// Stepping onto a photo whose preview was already being built ahead of time
/// used to start a second full decode from zero; now it waits for the first.
/// `build` writes to a temporary path that is renamed when it is complete, so
/// nobody can open a half-written picture and a crash can't leave one behind.
pub fn build_file(out: &Path, build: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    use parking_lot::Mutex;
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::{Arc, LazyLock};
    static BUSY: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = LazyLock::new(Default::default);
    thread_local!(static BUILDING: Cell<bool> = const { Cell::new(false) });

    if out.exists() {
        return Ok(());
    }
    // The JPEG decoder splits its work over the calling thread's rayon pool, and
    // a warming thread waiting for its share can pick up another file meanwhile.
    // Waiting for a lock there could be waiting for itself, so that inner build
    // just runs: at worst one file is made twice.
    if BUILDING.get() {
        return write_then_rename(out, build);
    }
    let lock = BUSY.lock().entry(out.to_path_buf()).or_default().clone();
    let held = lock.lock();
    BUILDING.set(true);
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            BUILDING.set(false);
        }
    }
    let done = Done;
    let result = if out.exists() { Ok(()) } else { write_then_rename(out, build) };
    drop(done);
    drop(held);
    let mut busy = BUSY.lock();
    if Arc::strong_count(&lock) == 2 {
        busy.remove(out); // the map's and ours: nobody is waiting
    }
    result
}

fn write_then_rename(out: &Path, build: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = out.with_extension(format!("{}-{n}.part", std::process::id()));
    let r = build(&tmp).and_then(|_| std::fs::rename(&tmp, out).map_err(|e| e.to_string()));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
        if out.exists() {
            return Ok(()); // another build finished first
        }
    }
    r
}

/// Ensure a cached, orientation-corrected JPEG (long edge <= `max`) exists for
/// `path`; returns the cache file path. Idempotent — returns immediately if the
/// keyed file already exists.
pub fn ensure(cache_dir: &Path, path: &Path, kind: Kind, max: u32) -> Result<PathBuf, String> {
    if let Some(d) = crate::developed::of(path) {
        let out = developed_path(cache_dir, path, max, &d).ok_or("the file is gone")?;
        build_file(&out, |tmp| render_developed(path, kind, max, &d, tmp))?;
        return Ok(out);
    }
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let mtime = mtime_secs(&meta);
    let abs = path.to_string_lossy().to_string();
    let out = cache_dir.join(format!("{}.jpg", cache_key(&abs, mtime, meta.len(), max)));
    build_file(&out, |tmp| {
        render(path, kind, max, tmp)?;
        if max >= LOUPE_HD {
            let old = hashed_name(&abs, mtime, meta.len(), max, None);
            let _ = std::fs::remove_file(cache_dir.join(format!("{old}.jpg")));
        }
        Ok(())
    })?;
    Ok(out)
}

/// Width and height from the picture's own header: a file still being built is
/// called `.part`, which says nothing about its format.
fn picture_size(p: &Path) -> Option<(u32, u32)> {
    image::ImageReader::open(p).ok()?.with_guessed_format().ok()?.into_dimensions().ok()
}

/// Decode, shrink, turn upright and write one thumbnail or preview to `tmp`.
fn render(path: &Path, kind: Kind, max: u32, tmp: &Path) -> Result<(), String> {
    // HEIC/HEIF: the webview and the `image` crate can't decode these — hand
    // the whole job (decode + container rotation + scale + JPEG encode) to the
    // bundled ffmpeg. ICC is not carried over (ffmpeg writes an untagged JPEG).
    if matches!(media::ext_lower(path).as_str(), "heic" | "heif") {
        let ff = crate::video::ffmpeg_path()
            .ok_or_else(|| "HEIC preview needs the bundled ffmpeg".to_string())?;
        // Same rule as the JPEG fast path below: tiles only, and only when the
        // stored picture fills at least 75 % of the size asked for.
        if max <= 512 {
            if let Some(item) = media::heif_thumbnail_item(path) {
                let big_enough = crate::video::decode_still_thumb(&ff, path, tmp, max, item).is_ok()
                    && picture_size(tmp).is_some_and(|(w, h)| w.max(h) * 4 >= max * 3);
                if big_enough {
                    return Ok(());
                }
            }
        }
        return crate::video::decode_still(&ff, path, tmp, max);
    }
    // Only now — for a thumbnail we actually have to build — do we open the
    // original to read its EXIF orientation (so it gets baked into the pixels).
    let o = media::orientation(path);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let t0 = Instant::now();
    // Grid-sized JPEG thumbnails: try the embedded-thumbnail fast path first.
    let mut source = "full";
    let (img, icc) = if max <= 512
        && matches!(kind, Kind::Image)
        && matches!(media::ext_lower(path).as_str(), "jpg" | "jpeg")
    {
        match embedded_thumb(path, max) {
            Some(i) => {
                source = "embed";
                i
            }
            None => load_source(path, kind, max)?,
        }
    } else {
        load_source(path, kind, max)?
    };
    let (sw, sh) = (img.width(), img.height());
    let decode_ms = t0.elapsed().as_millis();
    let t1 = Instant::now();
    // Downscale FIRST, then bake orientation into the small image — rotating a
    // full 12MP buffer before downscaling was a big chunk of the resize cost.
    // JPEG has no alpha channel, so this also flattens to RGB.
    let img = shrink(img, max)?;
    let rgb = apply_orientation(DynamicImage::ImageRgb8(img), o).into_rgb8();
    // The source's color profile (wide-gamut phone shots / AdobeRGB camera
    // previews) goes back in, so the cached JPEG renders with the right colors.
    write_jpeg(tmp, &rgb, max, icc.as_deref())?;
    crate::log::line(&format!(
        "THUMB-GEN {} {}x{} max={} src={} decode={}ms resize+enc={}ms",
        name,
        sw,
        sh,
        max,
        source,
        decode_ms,
        t1.elapsed().as_millis()
    ));
    Ok(())
}
