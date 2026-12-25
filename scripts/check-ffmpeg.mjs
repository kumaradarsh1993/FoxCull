// Does this ffmpeg do what FoxCull asks of it? Run on the one that ships:
//   node scripts/check-ffmpeg.mjs <path to ffmpeg>
// release.yml runs it on every platform before building. It makes a short film
// the way Edit does (clips that differ, one silent, HDR, a look, a song, the
// filters in a file), then checks what an update can take away without a sound:
// encoders, filters, and the NVIDIA driver a build insists on. By July 2026 the
// newest builds needed driver 610, and every graphics-card export on the owner's
// PC quietly went to the processor for five months.
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const bin = resolve(process.argv[2] ?? "");
/** The newest NVIDIA driver a shipped build may ask for. 582 is the last series
 *  for GTX 900 and 1000 cards. */
const MAX_DRIVER = 582;
const bad = [];
const run = (...args) => {
  const r = spawnSync(bin, ["-hide_banner", ...args], { encoding: "utf8", maxBuffer: 1 << 28 });
  if (r.error) throw r.error;
  return { ok: r.status === 0, out: r.stdout ?? "", err: r.stderr ?? "" };
};

const version = run("-version").out.split("\n")[0];
console.log(version);
const mac = process.platform === "darwin";
const lists = {
  encoders: ["libx264", "libx265", "aac", "mjpeg", ...(mac ? ["hevc_videotoolbox"] : ["h264_nvenc", "hevc_nvenc"])],
  decoders: ["h264", "hevc", "mjpeg", "mpeg4", "aac", "pcm_s16le", "mp3", "flac"],
  filters: "scale crop zscale tonemap lut3d format eq curves colorchannelmixer unsharp fps tpad trim setpts setsar pad tile concat amix adelay alimiter afade volume atrim aresample aformat anullsrc".split(" "),
};
for (const [kind, names] of Object.entries(lists)) {
  const have = run(`-${kind}`).out;
  for (const n of names) if (!new RegExp(`^\\s*\\S+\\s+${n}\\s`, "m").test(have)) bad.push(`no ${n} in ${kind}`);
}

const dir = mkdtempSync(join(tmpdir(), "foxcull-ffmpeg-"));
const at = (f) => join(dir, f);
const make = (what, ...args) => {
  const r = run("-v", "error", "-y", ...args);
  if (!r.ok) bad.push(`${what}: ${r.err.trim().split("\n").slice(-3).join(" / ")}`);
  return r.ok;
};
make("a phone clip", "-f", "lavfi", "-i", "testsrc2=s=1080x1920:r=30:d=2", "-f", "lavfi", "-i", "sine=440:d=2", "-c:v", "libx265", "-x265-params", "log-level=error", "-c:a", "aac", at("a.mp4"));
make("a drone clip without sound", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=25:d=2", "-c:v", "libx264", "-pix_fmt", "yuv420p", at("b.mp4"));
make("an HDR clip", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=2", "-c:v", "libx265", "-pix_fmt", "yuv420p10le", "-color_primaries", "bt2020", "-color_trc", "arib-std-b67", "-colorspace", "bt2020nc", "-x265-params", "log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc", at("c.mp4"));
make("a song", "-f", "lavfi", "-i", "sine=220:d=6", "-c:a", "aac", at("s.m4a"));
const fit = "scale=720:1280:force_original_aspect_ratio=increase,crop=720:1280,setsar=1";
const cut = "fps=30:start_time=0,tpad=stop_mode=clone:stop_duration=1,trim=end_frame=45,setpts=PTS-STARTPTS,format=yuv420p";
const hdr = "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p";
writeFileSync(
  at("film.txt"),
  [
    `[0:v]${fit},eq=brightness=0.01:contrast=1.1:saturation=1.2,${cut}[v0]`,
    `[1:v]${fit},colorchannelmixer=rr=1.1:gg=1.0:bb=0.9,curves=r='0/0 0.5/0.55 1/1',unsharp=5:5:0.3,${cut}[v1]`,
    `[2:v]${hdr},${fit},${cut}[v2]`,
    "[v0][v1][v2]concat=n=3:v=1:a=0[vout]",
    "[0:a]atrim=0:1.5,asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=stereo,volume=0.5[a0]",
    "[3:a]atrim=0:4.5,asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=stereo,afade=t=out:st=3.5:d=1,adelay=500:all=1[a1]",
    "[a0][a1]amix=inputs=2:duration=longest:normalize=0,alimiter=limit=0.97[aout]",
  ].join(";\n"),
);
if (make("the film", ...["a.mp4", "b.mp4", "c.mp4", "s.m4a"].flatMap((f) => ["-i", at(f)]), "-/filter_complex", at("film.txt"), "-map", "[vout]", "-map", "[aout]", "-t", "4.5", "-c:v", "libx264", "-crf", "20", "-c:a", "aac", "-movflags", "+faststart", at("film.mp4"))) {
  const r = run("-i", at("film.mp4"), "-map", "0:v", "-f", "null", "-");
  const frames = Number([...r.err.matchAll(/frame=\s*(\d+)/g)].pop()?.[1]);
  if (frames !== 135) bad.push(`the film has ${frames} frames, not 135`);
  if (!/720x1280/.test(r.err)) bad.push("the film isn't 720x1280");
  if (!/Audio: aac/.test(r.err)) bad.push("the film has no sound");
}
make("a still from the film", "-ss", "1", "-i", at("film.mp4"), "-frames:v", "1", "-c:v", "mjpeg", "-f", "image2", at("still.jpg"));
rmSync(dir, { recursive: true, force: true });

// NVENC says which driver it was built for only when it refuses to start, and CI
// has no NVIDIA card to be refused by. The number is in the program itself.
if (!mac) {
  const s = readFileSync(bin).toString("latin1");
  const wants = [...s.matchAll(/\0(\d{3}\.\d{1,2})\0/g)].map((m) => m[1]);
  const i = s.indexOf("minimum required Nvidia driver");
  if (i < 0) bad.push("no NVENC driver check inside");
  console.log(`NVIDIA driver it needs: ${wants.join(", ") || "not stated"}`);
  for (const w of wants) if (Number(w) > MAX_DRIVER) bad.push(`its NVENC needs NVIDIA driver ${w}; GTX 900 and 1000 cards stop at ${MAX_DRIVER}`);
}

if (bad.length) {
  console.error(bad.map((b) => `FAIL ${b}`).join("\n"));
  process.exit(1);
}
console.log("ok: this ffmpeg does all FoxCull needs");
