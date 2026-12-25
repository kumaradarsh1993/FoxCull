//! What Faces needs from the internet, fetched once and only after a click:
//! ONNX Runtime (with DirectML on Windows) and the two networks. Nothing is
//! bundled, for two reasons: the installer stays small for everyone who never
//! turns Faces on, and the networks' weights are for non-commercial use, so
//! FoxCull may point at them but not hand them out.
//!
//! Every file is pinned by its SHA-256, and only the bytes needed are asked for:
//! the two networks are 176 MB of a 289 MB archive, and `DirectML.dll` is 9 MB
//! of a 202 MB package. An archive entry is one stretch of the archive, so a
//! range request and an inflater are all it takes.

use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

enum Pack {
    /// One deflated entry of a zip: (offset, length) in the archive.
    ZipEntry(u64, #[cfg_attr(not(test), allow(dead_code))] u64),
    /// One file of a .tar.gz.
    #[cfg_attr(windows, allow(dead_code))]
    TarGz(&'static str),
}

pub struct Part {
    pub file: &'static str,
    url: &'static str,
    pack: Pack,
    /// Bytes to download.
    pub download: u64,
    /// Bytes on disk.
    size: u64,
    sha256: &'static str,
}

const BUFFALO: &str = "https://github.com/deepinsight/insightface/releases/download/model-zoo/buffalo_l.zip";

pub const DETECTOR: Part = Part {
    file: "det_10g.onnx",
    url: BUFFALO,
    pack: Pack::ZipEntry(5_862_747, 15_721_951),
    download: 15_721_951,
    size: 16_923_827,
    sha256: "5838f7fe053675b1c7a08b633df49e7af5495cee0493c7dcf6697200b85b5b91",
};

pub const RECOGNISER: Part = Part {
    file: "w600k_r50.onnx",
    url: BUFFALO,
    pack: Pack::ZipEntry(128_360_048, 160_260_914),
    download: 160_260_914,
    size: 174_383_860,
    sha256: "4c06341c33c2ca1f86781dab0e829f88ad5b64be9fba56e56bc9ebdefc619e43",
};

#[cfg(windows)]
const RUNTIME: &[Part] = &[
    Part {
        file: "onnxruntime.dll",
        url: "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.directml/1.24.4/microsoft.ml.onnxruntime.directml.1.24.4.nupkg",
        pack: Pack::ZipEntry(6_342_542, 6_039_111),
        download: 6_039_111,
        size: 17_328_152,
        sha256: "e7eedec6a6f26dc39dc948276a75ef6d2bee3fff944d874ceed0bbd3b97bff40",
    },
    Part {
        file: "DirectML.dll",
        url: "https://api.nuget.org/v3-flatcontainer/microsoft.ai.directml/1.15.4/microsoft.ai.directml.1.15.4.nupkg",
        pack: Pack::ZipEntry(142_873_434, 9_332_741),
        download: 9_332_741,
        size: 18_527_776,
        sha256: "9c9e6d822561c6c41b90e6994b3e8857cf1d66dbfb1e0c4c799c7c89b4e92da1",
    },
];
#[cfg(target_os = "macos")]
const RUNTIME: &[Part] = &[Part {
    file: "libonnxruntime.dylib",
    url: "https://github.com/microsoft/onnxruntime/releases/download/v1.24.4/onnxruntime-osx-arm64-1.24.4.tgz",
    pack: Pack::TarGz("lib/libonnxruntime.1.24.4.dylib"),
    download: 30_937_282,
    size: 35_418_600,
    sha256: "872533f130f1839a5bc01788ddb4f75c83a189763441ba1178788ed965449289",
}];
#[cfg(all(unix, not(target_os = "macos")))]
const RUNTIME: &[Part] = &[Part {
    file: "libonnxruntime.so",
    url: "https://github.com/microsoft/onnxruntime/releases/download/v1.24.4/onnxruntime-linux-x64-1.24.4.tgz",
    pack: Pack::TarGz("lib/libonnxruntime.so.1.24.4"),
    download: 8_155_822,
    size: 22_159_232,
    sha256: "d132535d051344ff5c64c9c200004150559049a81ed330eb4422c1962fb6b7e4",
}];

pub fn parts() -> Vec<&'static Part> {
    RUNTIME.iter().chain([&DETECTOR, &RECOGNISER]).collect()
}

/// The runtime library `ort` loads.
pub fn runtime_file(dir: &Path) -> PathBuf {
    dir.join(RUNTIME[0].file)
}

pub fn present(dir: &Path, p: &Part) -> bool {
    std::fs::metadata(dir.join(p.file)).is_ok_and(|m| m.len() == p.size)
}

pub fn all_present(dir: &Path) -> bool {
    parts().iter().all(|p| present(dir, p))
}

/// Bytes still to download.
pub fn missing_bytes(dir: &Path) -> u64 {
    parts().iter().filter(|p| !present(dir, p)).map(|p| p.download).sum()
}

/// Fetch whatever is missing. `progress` gets the bytes downloaded so far and
/// returns false to stop. A file only gets its name once its SHA-256 matched.
pub async fn fetch(dir: &Path, progress: &(dyn Fn(u64) -> bool + Send + Sync)) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("could not make the folder for Faces: {e}"))?;
    let http = reqwest::Client::builder()
        .user_agent("FoxCull")
        .connect_timeout(std::time::Duration::from_secs(20))
        .read_timeout(std::time::Duration::from_secs(40))
        .build()
        .map_err(|e| e.to_string())?;
    let mut done = 0u64;
    for p in parts() {
        if present(dir, p) {
            continue;
        }
        let tmp = dir.join(format!("{}.part", p.file));
        let got = fetch_one(&http, p, &tmp, done, progress).await;
        if let Err(e) = got {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        std::fs::rename(&tmp, dir.join(p.file)).map_err(|e| e.to_string())?;
        done += p.download;
    }
    Ok(())
}

pub const STOPPED: &str = "stopped";

async fn fetch_one(
    http: &reqwest::Client,
    p: &Part,
    tmp: &Path,
    before: u64,
    progress: &(dyn Fn(u64) -> bool + Send + Sync),
) -> Result<(), String> {
    let start = match p.pack {
        Pack::ZipEntry(at, _) => at,
        _ => 0,
    };
    let out = std::io::BufWriter::new(std::fs::File::create(tmp).map_err(|e| e.to_string())?);
    let mut sink = Unpack::new(&p.pack, Checked { out, sha: Sha256::new(), len: 0 });
    let mut got = 0u64;
    let mut tries = 0;
    while got < p.download {
        let from = start + got;
        let asked = http.get(p.url).header("Range", format!("bytes={from}-{}", start + p.download - 1)).send().await;
        let mut res = match asked.and_then(|r| r.error_for_status()) {
            // Anything but "partial content" is the archive from its first byte.
            Ok(r) if r.status().as_u16() == 206 || from == 0 => r,
            Ok(r) => return Err(format!("{} could not be downloaded in parts ({})", p.file, r.status())),
            Err(e) => {
                tries += 1;
                if tries > 4 {
                    return Err(format!("{} could not be downloaded: {e}", p.file));
                }
                tokio::time::sleep(std::time::Duration::from_secs(2 * tries)).await;
                continue;
            }
        };
        loop {
            match res.chunk().await {
                Ok(Some(bytes)) => {
                    let take = bytes.len().min((p.download - got) as usize);
                    sink.write(&bytes[..take])?;
                    got += take as u64;
                    tries = 0;
                    if !progress(before + got) {
                        return Err(STOPPED.into());
                    }
                    if got >= p.download {
                        break;
                    }
                }
                Ok(None) => break,
                // The line dropped: go on from here.
                Err(_) => {
                    tries += 1;
                    if tries > 4 {
                        return Err(format!("the download of {} kept breaking off", p.file));
                    }
                    break;
                }
            }
        }
    }
    let done = sink.finish()?;
    if done.len != p.size || format!("{:x}", done.sha.finalize()) != p.sha256 {
        return Err(format!("{} arrived damaged and was not used", p.file));
    }
    Ok(())
}

struct Checked {
    out: std::io::BufWriter<std::fs::File>,
    sha: Sha256,
    len: u64,
}

impl Write for Checked {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.out.write_all(b)?;
        self.sha.update(b);
        self.len += b.len() as u64;
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.out.flush()
    }
}

enum Unpack {
    Zip(flate2::write::DeflateDecoder<Checked>),
    Tar(flate2::write::GzDecoder<TarPick>),
}

impl Unpack {
    fn new(pack: &Pack, to: Checked) -> Self {
        match pack {
            Pack::ZipEntry(..) => Unpack::Zip(flate2::write::DeflateDecoder::new(to)),
            Pack::TarGz(name) => Unpack::Tar(flate2::write::GzDecoder::new(TarPick::new(name, to))),
        }
    }
    fn write(&mut self, b: &[u8]) -> Result<(), String> {
        match self {
            Unpack::Zip(w) => w.write_all(b),
            Unpack::Tar(w) => w.write_all(b),
        }
        .map_err(|e| format!("could not save the download: {e}"))
    }
    fn finish(self) -> Result<Checked, String> {
        let mut done = match self {
            Unpack::Zip(w) => w.finish().map_err(|e| e.to_string())?,
            Unpack::Tar(w) => w.finish().map_err(|e| e.to_string())?.to,
        };
        done.flush().map_err(|e| e.to_string())?;
        Ok(done)
    }
}

/// Lets one file of a tar stream through and drops the rest. Tar is blocks of
/// 512 bytes: a header with the name and the size in octal, then the contents.
struct TarPick {
    want: &'static str,
    to: Checked,
    head: Vec<u8>,
    left: u64,
    pad: u64,
    ours: bool,
}

impl TarPick {
    fn new(want: &'static str, to: Checked) -> Self {
        TarPick { want, to, head: Vec::with_capacity(512), left: 0, pad: 0, ours: false }
    }
}

fn tar_header(h: &[u8]) -> Option<(String, u64)> {
    let text = |a: usize, b: usize| {
        let s = &h[a..b];
        String::from_utf8_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]).trim().to_string()
    };
    let name = text(0, 100);
    if name.is_empty() {
        return None;
    }
    let prefix = if &h[257..262] == b"ustar" { text(345, 500) } else { String::new() };
    let name = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
    Some((name, u64::from_str_radix(&text(124, 136), 8).unwrap_or(0)))
}

impl Write for TarPick {
    fn write(&mut self, all: &[u8]) -> std::io::Result<usize> {
        let mut b = all;
        while !b.is_empty() {
            if self.left > 0 {
                let n = b.len().min(self.left as usize);
                if self.ours {
                    self.to.write_all(&b[..n])?;
                }
                self.left -= n as u64;
                b = &b[n..];
            } else if self.pad > 0 {
                let n = b.len().min(self.pad as usize);
                self.pad -= n as u64;
                b = &b[n..];
            } else {
                let n = b.len().min(512 - self.head.len());
                self.head.extend_from_slice(&b[..n]);
                b = &b[n..];
                if self.head.len() == 512 {
                    if let Some((name, size)) = tar_header(&self.head) {
                        self.ours = name.ends_with(self.want) && self.to.len == 0;
                        self.left = size;
                        self.pad = (512 - size % 512) % 512;
                    }
                    self.head.clear();
                }
            }
        }
        Ok(all.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.to.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked(p: &Path) -> Checked {
        Checked { out: std::io::BufWriter::new(std::fs::File::create(p).unwrap()), sha: Sha256::new(), len: 0 }
    }

    fn tar_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, data) in files {
            let mut h = vec![0u8; 512];
            h[..name.len()].copy_from_slice(name.as_bytes());
            let size = format!("{:011o}", data.len());
            h[124..135].copy_from_slice(size.as_bytes());
            h[257..262].copy_from_slice(b"ustar");
            out.extend_from_slice(&h);
            out.extend_from_slice(data);
            out.resize(out.len().div_ceil(512) * 512, 0);
        }
        out.resize(out.len() + 1024, 0);
        out
    }

    /// The one file asked for comes out whole, however the stream is cut up,
    /// and a second one of the same name doesn't get mixed in.
    #[test]
    fn one_file_out_of_a_tar_gz() {
        let lib = (0..1500u32).map(|i| i as u8).collect::<Vec<_>>();
        let tar = tar_of(&[("a/README", b"hello"), ("a/lib/x.so", &lib), ("a/lib/y.so", b"no"), ("b/lib/x.so", b"later")]);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&tar).unwrap();
        let gz = gz.finish().unwrap();
        let p = std::env::temp_dir().join(format!("foxcull-tar-{}", std::process::id()));
        for step in [1usize, 7, 4096] {
            let mut u = Unpack::new(&Pack::TarGz("lib/x.so"), checked(&p));
            for c in gz.chunks(step) {
                u.write(c).unwrap();
            }
            assert_eq!(u.finish().unwrap().len, 1500);
            assert_eq!(std::fs::read(&p).unwrap(), lib);
        }
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn a_zip_entry_is_inflated_and_hashed() {
        let mut d = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        d.write_all(b"faces faces faces").unwrap();
        let packed = d.finish().unwrap();
        let p = std::env::temp_dir().join(format!("foxcull-zip-{}", std::process::id()));
        let mut u = Unpack::new(&Pack::ZipEntry(0, 0), checked(&p));
        u.write(&packed).unwrap();
        let c = u.finish().unwrap();
        assert_eq!(c.len, 17);
        assert_eq!(c.sha.finalize(), Sha256::digest(b"faces faces faces"));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn the_list_adds_up() {
        let none = Path::new("/nowhere/at/all");
        assert_eq!(missing_bytes(none), parts().iter().map(|p| p.download).sum::<u64>());
        assert!(!all_present(none));
        for p in parts() {
            assert_eq!(p.sha256.len(), 64, "{} needs its full hash", p.file);
            if let Pack::ZipEntry(_, len) = p.pack {
                assert_eq!(len, p.download);
            }
        }
    }
}
