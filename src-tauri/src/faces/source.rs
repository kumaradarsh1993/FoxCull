//! Pictures for the detector: photos, and frames of videos.
//!
//! The detector looks at a small upright copy; the crops the recogniser gets are
//! cut from the full photo, so a face at the back of a group keeps its detail.
//! Nothing is written, neither beside the photo nor into the cache.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use image::{DynamicImage, RgbImage};

use super::geom::{self, Det};
use super::takeout::long_path;
use crate::media::{self, Kind};

/// Long edge of the upright copy the detector's square is made from.
const LOOK: u32 = 1280;
/// Above this a JPEG is read at half size or less: a 200 MP phone photo would be
/// 600 MB of pixels.
const FULL_PX: u64 = 52_000_000;

pub struct Picture {
    /// As stored, not turned.
    full: RgbImage,
    orientation: u16,
    small: RgbImage,
    /// Ready for the detector: its square, how much the copy was shrunk to fit,
    /// and the square's size.
    pub input: (Vec<f32>, f32, u32),
    /// Size of the upright small copy.
    pub w: u32,
    pub h: u32,
}

impl Picture {
    fn new(full: RgbImage, orientation: u16, size: u32) -> Picture {
        let (w, h) = full.dimensions();
        let r = (LOOK as f32 / w.max(h) as f32).min(1.0);
        let small = geom::resize(&full, (w as f32 * r).round() as u32, (h as f32 * r).round() as u32);
        let small = crate::thumbs::apply_orientation(DynamicImage::ImageRgb8(small), orientation).into_rgb8();
        let (x, r) = geom::letterbox(&small, size, size);
        let (w, h) = small.dimensions();
        Picture { full, orientation, small, input: (x, r, size), w, h }
    }

    /// The input again with the picture smaller in the same square.
    pub fn input_within(&self, within: u32) -> (Vec<f32>, f32) {
        geom::letterbox(&self.small, within, self.input.2)
    }

    /// The face upright, cut from the full photo, and its size there in pixels.
    pub fn crop(&self, d: &Det) -> Option<(RgbImage, f32)> {
        let (fw, fh) = (self.full.width() as f32, self.full.height() as f32);
        let k = d.k.map(|p| {
            let (u, v) = stored(self.orientation, p[0] / self.w as f32, p[1] / self.h as f32);
            [u * fw, v * fh]
        });
        let by = fw.max(fh) / self.w.max(self.h) as f32;
        let crop = if mirrored(self.orientation) {
            // The recogniser would see the mirror image; it is used to both, but
            // left and right eye have to change places for the turn to work.
            geom::upright_crop(&self.full, &[k[1], k[0], k[2], k[4], k[3]])?
        } else {
            geom::upright_crop(&self.full, &k)?
        };
        Some((crop, d.side() * by))
    }
}

fn mirrored(o: u16) -> bool {
    matches!(o, 2 | 4 | 5 | 7)
}

/// A place in the upright picture (0..1), as a place in the picture as stored.
/// The way back of `thumbs::apply_orientation`.
fn stored(o: u16, u: f32, v: f32) -> (f32, f32) {
    match o {
        2 => (1.0 - u, v),
        3 => (1.0 - u, 1.0 - v),
        4 => (u, 1.0 - v),
        5 => (v, u),
        6 => (v, 1.0 - u),
        7 => (1.0 - v, 1.0 - u),
        8 => (1.0 - v, u),
        _ => (u, v),
    }
}

/// `size`: the detector's square (`Engine::photo_size`).
pub fn photo(ffmpeg: Option<&Path>, path: &Path, size: u32) -> Result<Picture, String> {
    let (full, orientation) = load(ffmpeg, path)?;
    Ok(Picture::new(full, orientation, size))
}

/// The photo as stored, and how it has to be turned.
fn load(ffmpeg: Option<&Path>, path: &Path) -> Result<(RgbImage, u16), String> {
    let p = long_path(path);
    let ext = media::ext_lower(path);
    if matches!(ext.as_str(), "heic" | "heif") {
        // ffmpeg applies the turn the file asks for.
        return heic(ffmpeg.ok_or("HEIC needs the bundled ffmpeg")?, &p).map(|i| (i, 1));
    }
    let orientation = media::orientation(&p);
    let full = if media::classify(path) == Kind::Raw {
        jpeg(&crate::raw::read_preview(&p, 2400)?).ok_or("the RAW file's embedded preview could not be read")?
    } else {
        let bytes = std::fs::read(&p).map_err(|e| e.to_string())?;
        let as_jpeg = if bytes.starts_with(&[0xFF, 0xD8]) { jpeg(&bytes) } else { None };
        match as_jpeg {
            Some(i) => i,
            None => image::load_from_memory(&bytes).map_err(|e| e.to_string())?.into_rgb8(),
        }
    };
    Ok((full, orientation))
}

fn jpeg(bytes: &[u8]) -> Option<RgbImage> {
    let (w, h) = media::jpeg_size(bytes)?;
    if w as u64 * h as u64 <= FULL_PX {
        if let Ok(i) = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg) {
            return Some(i.into_rgb8());
        }
    }
    let mut d = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
    let (w, h) = d.scale(4000, 4000).ok()?;
    let px = d.decode().ok()?;
    match d.info()?.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => RgbImage::from_raw(w as u32, h as u32, px),
        jpeg_decoder::PixelFormat::L8 => {
            image::GrayImage::from_raw(w as u32, h as u32, px).map(|g| DynamicImage::ImageLuma8(g).into_rgb8())
        }
        _ => None,
    }
}

fn quiet(cmd: &mut Command) {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL: u32 = 0x4000;
        cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL);
    }
}

/// See `video::decode_still` for why the filter has to be a complex one.
fn heic(ffmpeg: &Path, path: &Path) -> Result<RgbImage, String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-threads", "2", "-i"]).arg(path).args([
        "-frames:v",
        "1",
        "-filter_complex",
        "scale=w='min(4032,iw)':h='min(4032,ih)':force_original_aspect_ratio=decrease,format=rgb24",
        "-c:v",
        "ppm",
        "-f",
        "image2pipe",
        "-",
    ]);
    quiet(&mut cmd);
    let out = crate::procs::output_as_set(&mut cmd).map_err(|e| e.to_string())?;
    read_ppm(&mut out.stdout.as_slice()).ok_or_else(|| last_line(&out.stderr, "this HEIC could not be read"))
}

fn last_line(err: &[u8], or: &str) -> String {
    let t = String::from_utf8_lossy(err);
    t.lines().rev().find(|l| !l.trim().is_empty()).map_or(or.to_string(), |l| l.trim().to_string())
}

/// One picture of a PPM stream: `P6`, width, height, 255, then the pixels.
fn read_ppm(r: &mut impl Read) -> Option<RgbImage> {
    let mut nums = [0u32; 3];
    let mut b = [0u8; 1];
    let mut magic = [0u8; 2];
    r.read_exact(&mut magic).ok()?;
    if &magic != b"P6" {
        return None;
    }
    for n in &mut nums {
        // The space before the number, then its digits and the one space after.
        loop {
            r.read_exact(&mut b).ok()?;
            if !b[0].is_ascii_whitespace() {
                break;
            }
        }
        while b[0].is_ascii_digit() {
            *n = n.checked_mul(10)?.checked_add((b[0] - b'0') as u32)?;
            r.read_exact(&mut b).ok()?;
        }
    }
    let [w, h, _] = nums;
    if w == 0 || h == 0 || w as u64 * h as u64 > 200_000_000 {
        return None;
    }
    let mut px = vec![0u8; w as usize * h as usize * 3];
    r.read_exact(&mut px).ok()?;
    RgbImage::from_raw(w, h, px)
}

/// Frames of a clip, evenly spaced, as they come out of ffmpeg.
pub struct Frames {
    child: Child,
    id: u64,
    out: std::io::BufReader<std::process::ChildStdout>,
    err: Option<std::thread::JoinHandle<Vec<u8>>>,
    n: u64,
    pub every: f64,
}

/// Seconds between looks: one a second, less often in long clips, so that an
/// hour of a talk doesn't take longer than a holiday.
pub fn spacing(duration: f64) -> f64 {
    match duration {
        d if d <= 600.0 => 1.0,
        d if d <= 1800.0 => 2.0,
        _ => 4.0,
    }
}

impl Frames {
    /// `keys_only`: only the frames stored whole, which every camera writes about
    /// once a second. The others need all frames between decoded, which for 4K
    /// takes as long as watching the clip.
    pub fn open(ffmpeg: &Path, path: &Path, every: f64, keys_only: bool) -> Result<Frames, String> {
        let mut cmd = Command::new(ffmpeg);
        cmd.args(["-v", "error", "-threads", "2"]);
        if keys_only {
            // The demuxer then skips the others too, instead of reading them.
            cmd.args(["-discard:v", "nokey", "-discard:a", "all", "-skip_frame", "nokey"]);
        }
        cmd.arg("-i").arg(long_path(path)).args(["-an", "-sn", "-dn", "-vf"]).arg(format!(
            "fps=1/{every}:round=near,scale=w='min({LOOK},iw)':h='min({LOOK},ih)':force_original_aspect_ratio=decrease,format=rgb24"
        ));
        cmd.args(["-c:v", "ppm", "-f", "image2pipe", "-"]);
        quiet(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| e.to_string())?;
        let id = crate::procs::register_quiet(&child);
        let out = std::io::BufReader::with_capacity(1 << 20, child.stdout.take().ok_or("no picture from ffmpeg")?);
        let err = child.stderr.take().map(|mut e| {
            std::thread::spawn(move || {
                let mut v = Vec::new();
                let _ = e.read_to_end(&mut v);
                v
            })
        });
        Ok(Frames { child, id, out, err, n: 0, every })
    }

    /// The next frame and its second in the clip.
    pub fn next(&mut self) -> Option<(f64, RgbImage)> {
        let img = read_ppm(&mut self.out)?;
        let t = self.n as f64 * self.every;
        self.n += 1;
        Some((t, img))
    }

    /// Why there were no frames.
    pub fn problem(mut self) -> String {
        let _ = self.child.kill();
        let err = self.err.take().and_then(|h| h.join().ok()).unwrap_or_default();
        last_line(&err, "no picture in this video")
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        let _ = self.child.kill();
        crate::procs::unregister(self.id);
        let _ = self.child.wait();
    }
}

/// The frame the detector saw at second `t`. The `fps` filter above hands out,
/// for second t, the last frame before t + 0.5.
pub fn still(ffmpeg: &Path, path: &Path, t: f64, keyed: bool) -> Result<RgbImage, String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-threads", "2"]);
    if keyed {
        // Seeking lands on the whole frame before that moment, which is the one.
        cmd.args(["-noaccurate_seek", "-skip_frame", "nokey"]);
    }
    cmd.args(["-ss", &format!("{:.3}", if keyed { t + 0.499 } else { t + 0.42 }), "-i"]).arg(long_path(path));
    cmd.args(["-an", "-sn", "-dn", "-frames:v", "1", "-vf", &format!(
        "scale=w='min({LOOK},iw)':h='min({LOOK},ih)':force_original_aspect_ratio=decrease,format=rgb24"
    )]);
    cmd.args(["-c:v", "ppm", "-f", "image2pipe", "-"]);
    quiet(&mut cmd);
    let out = crate::procs::output_as_set(&mut cmd).map_err(|e| e.to_string())?;
    read_ppm(&mut out.stdout.as_slice()).ok_or_else(|| last_line(&out.stderr, "no picture at that second"))
}

/// A square picture of one face with some room around it, upright, at most
/// `side` pixels. `at` as in the database; `t`: second and `keyed`, for a video.
pub fn portrait(ffmpeg: Option<&Path>, path: &Path, at: [f64; 4], t: Option<(f64, bool)>, side: u32) -> Result<RgbImage, String> {
    let (img, o) = match t {
        Some((t, keyed)) => (still(ffmpeg.ok_or("no ffmpeg")?, path, t, keyed)?, 1),
        None => load(ffmpeg, path)?,
    };
    Ok(cut(&img, o, at, side))
}

fn cut(img: &RgbImage, o: u16, at: [f64; 4], side: u32) -> RgbImage {
    let (fw, fh) = (img.width() as f32, img.height() as f32);
    let corner = |x: f64, y: f64| {
        let (u, v) = stored(o, x as f32, y as f32);
        (u * fw, v * fh)
    };
    let (a, b) = (corner(at[0], at[1]), corner(at[0] + at[2], at[1] + at[3]));
    let (cx, cy) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let room = ((a.0 - b.0).abs().max((a.1 - b.1).abs()) * 1.7).max(8.0).min(fw.min(fh));
    let (x, y) = ((cx - room / 2.0).clamp(0.0, fw - room), (cy - room / 2.0).clamp(0.0, fh - room));
    let cut = image::imageops::crop_imm(img, x as u32, y as u32, room as u32, room as u32).to_image();
    let small = if room as u32 > side { geom::resize(&cut, side, side) } else { cut };
    crate::thumbs::apply_orientation(DynamicImage::ImageRgb8(small), o).into_rgb8()
}

/// A frame ready for the detector.
pub fn frame(img: RgbImage) -> Picture {
    Picture::new(img, 1, super::engine::DETECT)
}

/// A frame at 16 x 16, to notice that nothing moved.
pub fn glance(p: &Picture) -> Vec<u8> {
    geom::resize(&p.full, 16, 16).into_raw()
}

pub fn same_glance(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as u32).sum::<u32>() < a.len() as u32 * 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_goes_back_to_where_it_is_stored() {
        // One bright pixel, turned every way a camera can, must be found again.
        for o in 1..=8u16 {
            let mut img = RgbImage::new(8, 4);
            img.put_pixel(6, 1, image::Rgb([255; 3]));
            let up = crate::thumbs::apply_orientation(DynamicImage::ImageRgb8(img), o).into_rgb8();
            let (x, y, _) = up.enumerate_pixels().find(|p| p.2 .0[0] == 255).unwrap();
            let (u, v) = stored(o, (x as f32 + 0.5) / up.width() as f32, (y as f32 + 0.5) / up.height() as f32);
            assert_eq!(((u * 8.0) as u32, (v * 4.0) as u32), (6, 1), "orientation {o}");
        }
    }

    #[test]
    fn a_portrait_is_cut_around_the_face_whichever_way_the_camera_was_held() {
        for o in 1..=8u16 {
            let mut img = RgbImage::new(80, 40);
            for (x, y) in [(60, 10), (61, 10), (60, 11), (61, 11)] {
                img.put_pixel(x, y, image::Rgb([255; 3]));
            }
            let up = crate::thumbs::apply_orientation(DynamicImage::ImageRgb8(img.clone()), o).into_rgb8();
            let (w, h) = (up.width() as f64, up.height() as f64);
            let (x, y, _) = up.enumerate_pixels().find(|p| p.2 .0[0] == 255).unwrap();
            let face = cut(&img, o, [(x as f64 - 3.0) / w, (y as f64 - 3.0) / h, 8.0 / w, 8.0 / h], 320);
            assert_eq!(face.dimensions(), (13, 13));
            let (cx, cy, _) = face.enumerate_pixels().find(|p| p.2 .0[0] == 255).unwrap();
            assert!((4..=8).contains(&cx) && (4..=8).contains(&cy), "orientation {o}: {cx},{cy}");
        }
    }

    #[test]
    fn a_ppm_stream_is_read_picture_by_picture() {
        let mut s = b"P6\n2 1\n255\n".to_vec();
        s.extend([1, 2, 3, 10, 32, 6]); // pixels may look like spaces and line ends
        s.extend(b"P6\n1 1\n255\n");
        s.extend([7, 8, 9]);
        let mut r = s.as_slice();
        assert_eq!(read_ppm(&mut r).unwrap().into_raw(), [1, 2, 3, 10, 32, 6]);
        assert_eq!(read_ppm(&mut r).unwrap().into_raw(), [7, 8, 9]);
        assert!(read_ppm(&mut r).is_none());
        assert!(read_ppm(&mut b"P6\n5 5\n255\nxx".as_slice()).is_none(), "cut short");
    }

    #[test]
    fn long_clips_are_looked_at_less_often() {
        assert_eq!([30.0, 900.0, 7200.0].map(spacing), [1.0, 2.0, 4.0]);
        assert!(same_glance(&[10; 12], &[11; 12]) && !same_glance(&[10; 12], &[40; 12]));
    }
}
