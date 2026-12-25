//! The two networks, running in ONNX Runtime: SCRFD finds the faces, ArcFace
//! turns each into 512 numbers that are close for the same person.
//!
//! On Windows they run on the graphics card through DirectML. DirectML gives up
//! quietly and leaves the work to the processor unless it is told not to, so it
//! is told not to: a card that can't be used is an answer here (`device`), not a
//! slow mystery. Its other rules: fixed input sizes (with open ones a detection
//! took four times as long), no memory pattern, one run at a time.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use image::RgbImage;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::TensorRef;

use super::geom::{self, Det};
use super::models;

/// Stored with every face: vectors of different networks can't be compared.
pub const MODEL_ID: &str = "w600k_r50+flip/1";
pub const DIMS: usize = 512;
/// The detector's square for frames of videos, and for everything when the
/// processor does the work.
pub const DETECT: u32 = 640;
/// For photos on the graphics card. It takes three times as long and finds the
/// small faces: of those under 24 px in a 1600 px picture 97 % instead of 34 %.
pub const DETECT_FINE: u32 = 1280;
/// Crops per run of the recogniser (each face goes in twice, also mirrored).
const BATCH: usize = 8;
const MIN_SCORE: f32 = 0.5;

/// One runtime per process: the library can't be unloaded or swapped.
static RUNTIME: OnceLock<Result<Environment, String>> = OnceLock::new();

fn runtime(dir: &Path) -> Result<&'static Environment, String> {
    RUNTIME
        .get_or_init(|| {
            #[cfg(windows)]
            load_directml(dir)?;
            let builder = ort::init_from(models::runtime_file(dir)).map_err(|e| e.to_string())?;
            builder.with_name("foxcull").with_telemetry(false).build().map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Windows has an older DirectML.dll of its own in System32, too old for this
/// runtime. A library already loaded under a name is the one every later request
/// for that name gets, so ours goes first, by its full path.
#[cfg(windows)]
fn load_directml(dir: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut std::ffi::c_void, flags: u32) -> *mut std::ffi::c_void;
    }
    const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 8;
    let path: Vec<u16> = dir.join("DirectML.dll").as_os_str().encode_wide().chain([0]).collect();
    let lib = unsafe { LoadLibraryExW(path.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
    if lib.is_null() {
        return Err(format!("DirectML could not be loaded: {}", std::io::Error::last_os_error()));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Device {
    Gpu,
    Cpu,
}

impl Device {
    pub fn as_str(self) -> &'static str {
        match self {
            Device::Gpu => "gpu",
            Device::Cpu => "cpu",
        }
    }
}

pub struct Engine {
    /// Where the networks are.
    dir: PathBuf,
    /// The detector for one size of picture, the one last asked for: a second one
    /// would hold another half a gigabyte.
    detector: (u32, Session),
    recogniser: Session,
    pub device: Device,
    /// Why the graphics card isn't used, when it isn't.
    pub fallback: Option<String>,
}

fn open(env: &Environment, file: &Path, fixed: (&str, i64), device: Device, threads: usize) -> ort::Result<Session> {
    let mut b = Session::builder(env)?.with_dimension_override(fixed.0, fixed.1)?.with_intra_threads(threads)?;
    if device == Device::Gpu {
        #[cfg(windows)]
        {
            b = b
                .with_memory_pattern(false)?
                .with_parallel_execution(false)?
                .with_execution_providers([ort::ep::DirectML::default().build().error_on_failure()])?;
        }
        #[cfg(target_os = "macos")]
        {
            b = b.with_execution_providers([ort::ep::CoreML::default()
                .with_static_input_shapes(true)
                .with_model_format(ort::ep::coreml::ModelFormat::MLProgram)
                .build()
                .error_on_failure()])?;
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        return Err(ort::Error::new("no graphics card support in this build"));
    }
    b.commit_from_file(file)
}

fn detector(env: &Environment, dir: &Path, size: u32, device: Device, threads: usize) -> ort::Result<Session> {
    open(env, &dir.join(models::DETECTOR.file), ("?", size as i64), device, threads)
}

impl Engine {
    /// `threads` is for the processor; the graphics card needs one.
    pub fn open(dir: &Path, want: Device, threads: usize) -> Result<Engine, String> {
        let env = runtime(dir)?;
        let all = |device: Device| -> ort::Result<Engine> {
            let t = if device == Device::Gpu { 1 } else { threads.max(1) };
            let size = if device == Device::Gpu { DETECT_FINE } else { DETECT };
            Ok(Engine {
                dir: dir.to_path_buf(),
                detector: (size, detector(env, dir, size, device, t)?),
                recogniser: open(env, &dir.join(models::RECOGNISER.file), ("None", BATCH as i64), device, t)?,
                device,
                fallback: None,
            })
        };
        let mut fallback = None;
        if want == Device::Gpu {
            // Opened, and made to work once: a driver can accept a model and
            // then fail to run it.
            let tried = all(Device::Gpu).map_err(|e| e.to_string()).and_then(|mut e| {
                let (x, r) = geom::letterbox(&RgbImage::new(64, 64), DETECT_FINE, DETECT_FINE);
                e.detect(&x, r, DETECT_FINE)?;
                e.embed(&[RgbImage::new(geom::CROP, geom::CROP)])?;
                Ok(e)
            });
            match tried {
                Ok(e) => return Ok(e),
                Err(e) => fallback = Some(e),
            }
        }
        let e = all(Device::Cpu).map_err(|e| e.to_string())?;
        Ok(Engine { fallback, ..e })
    }

    /// The square photos should be prepared for.
    pub fn photo_size(&self) -> u32 {
        match self.device {
            Device::Gpu => DETECT_FINE,
            Device::Cpu => DETECT,
        }
    }

    /// Every face in a picture that `letterbox` fitted into `size` with ratio
    /// `r`, surest first, in pixels of that picture.
    pub fn detect(&mut self, x: &[f32], r: f32, size: u32) -> Result<Vec<Det>, String> {
        if self.detector.0 != size {
            // Photos are done and videos begin, or the other way round.
            let next = detector(runtime(&self.dir)?, &self.dir, size, self.device, 1).map_err(|e| e.to_string())?;
            self.detector = (size, next);
        }
        let session = &mut self.detector.1;
        let n = size as i64;
        let input = TensorRef::from_array_view(([1i64, 3, n, n], x)).map_err(|e| e.to_string())?;
        let out = session.run(ort::inputs![input]).map_err(|e| e.to_string())?;
        let mut outs: Vec<&[f32]> = Vec::with_capacity(9);
        for i in 0..out.len() {
            outs.push(out[i].try_extract_tensor::<f32>().map_err(|e| e.to_string())?.1);
        }
        Ok(geom::read_scrfd(&outs, size, r, MIN_SCORE))
    }

    /// One vector of length 1 per crop, and how long it was before: the network
    /// makes short ones of faces it can't read.
    pub fn embed(&mut self, crops: &[RgbImage]) -> Result<Vec<(Vec<f32>, f32)>, String> {
        let mut out = Vec::with_capacity(crops.len());
        for some in crops.chunks(BATCH / 2) {
            let mut x: Vec<f32> = Vec::with_capacity(BATCH * 3 * 112 * 112);
            for c in some {
                geom::recogniser_input(c, false, &mut x);
                geom::recogniser_input(c, true, &mut x);
            }
            x.resize(BATCH * 3 * 112 * 112, 0.0);
            let shape = [BATCH as i64, 3, 112, 112];
            let input = TensorRef::from_array_view((shape, x.as_slice())).map_err(|e| e.to_string())?;
            let res = self.recogniser.run(ort::inputs![input]).map_err(|e| e.to_string())?;
            let v = res[0].try_extract_tensor::<f32>().map_err(|e| e.to_string())?.1;
            if v.len() < some.len() * 2 * DIMS {
                return Err("the recogniser gave too few numbers".into());
            }
            for i in 0..some.len() {
                let a = &v[i * 2 * DIMS..(i * 2 + 1) * DIMS];
                let b = &v[(i * 2 + 1) * DIMS..(i * 2 + 2) * DIMS];
                let norm = a.iter().map(|x| x * x).sum::<f32>().sqrt();
                let mut both: Vec<f32> = a.iter().zip(b).map(|(x, y)| x + y).collect();
                super::assign::unit(&mut both);
                if both.iter().any(|x| !x.is_finite()) {
                    return Err("the recogniser gave no numbers".into());
                }
                out.push((both, norm));
            }
        }
        Ok(out)
    }
}
