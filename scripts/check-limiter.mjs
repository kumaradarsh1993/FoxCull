// The film's sound in the window: never over full scale, untouched below it, and
// turned down smoothly. The same loud mix goes through ffmpeg's limiter too when
// an ffmpeg is given, to see that window and export sound alike.
//   node scripts/check-limiter.mjs [ffmpeg]
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

const RATE = 48000;
let Made;
globalThis.sampleRate = RATE;
globalThis.AudioWorkletProcessor = class {
  port = { postMessage() {} };
};
globalThis.registerProcessor = (_, c) => (Made = c);
new Function(readFileSync(new URL("../static/limiter.js", import.meta.url), "utf8"))();

const fail = (why, more) => {
  console.error("FAILED:", why, more ?? "");
  process.exit(1);
};
function run(l, r) {
  const p = new Made();
  const out = [new Float32Array(l.length), new Float32Array(l.length)];
  const gains = new Float32Array(l.length);
  for (let i = 0; i + 128 <= l.length; i += 128) {
    const o = [new Float32Array(128), new Float32Array(128)];
    p.process([[l.subarray(i, i + 128), r.subarray(i, i + 128)]], [o]);
    out[0].set(o[0], i);
    out[1].set(o[1], i);
    gains[i / 128] = p.gain;
  }
  return { out, late: p.n, gains: gains.subarray(0, l.length / 128) };
}
const max = (a) => a.reduce((m, x) => Math.max(m, Math.abs(x)), 0);

const n = RATE * 6;
// Quiet: comes out as it went in, 5 ms later.
{
  const l = Float32Array.from({ length: n }, (_, i) => 0.9 * Math.sin(i / 20));
  const { out, late } = run(l, l);
  for (let i = late; i < n - 256; i++) if (Math.abs(out[0][i] - l[i - late]) > 1e-6) fail("a sound that fits was changed", { i, was: l[i - late], now: out[0][i] });
}
// A loud song (a beat, chords, close to full scale) over loud wind (rumble and
// hiss), as loud as clips from a drone in the wind.
let seed = 7;
const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647) * 2 - 1;
const song = new Float32Array(n);
const wind = new Float32Array(n);
let low = 0;
for (let i = 0; i < n; i++) {
  const t = i / RATE;
  const beat = t % 0.5;
  song[i] = Math.max(-0.98, Math.min(0.98, 0.65 * Math.sin(2 * Math.PI * (50 + 60 * Math.exp(-beat * 30)) * beat) * Math.exp(-beat * 9) + 0.3 * Math.sin(2 * Math.PI * 220 * t) + 0.25 * Math.sin(2 * Math.PI * 329.6 * t) + 0.05 * rnd()));
  low += (rnd() - low) * 0.004;
  wind[i] = Math.max(-1, Math.min(1, low * 14 * (0.7 + 0.3 * Math.sin(t * 2)) + 0.05 * rnd()));
}
const mix = song.map((x, i) => x + wind[i]);
const { out, gains } = run(mix, mix);
if (max(mix) < 1.3) fail("the test isn't loud enough", max(mix));
if (max(out[0]) > 0.97001) fail("over full scale", max(out[0]));
let jump = 0;
for (let i = 1; i < gains.length; i++) jump = Math.max(jump, Math.abs(20 * Math.log10(gains[i] / gains[i - 1])));
// 128 samples are 2.7 ms: a fall of 6 dB may take 5.
if (jump > 5) fail(`the volume jumps ${jump.toFixed(1)} dB at once`);
const flat = (a) => {
  // Cut-off tops: three in a row at the very same height near the top.
  let k = 0;
  for (let i = 2; i < a.length; i++) if (Math.abs(a[i]) > 0.95 && Math.abs(a[i] - a[i - 1]) < 1e-5 && Math.abs(a[i] - a[i - 2]) < 1e-5) k++;
  return k;
};
const hard = mix.map((x) => Math.max(-1, Math.min(1, x)));
const said = [`peak ${max(mix).toFixed(2)} in, ${max(out[0]).toFixed(3)} out`, `cut-off tops: ${flat(hard)} without it, ${flat(out[0])} with it`, `turned down by at most ${(-20 * Math.log10(Math.min(...gains.subarray(8)))).toFixed(1)} dB`];
if (flat(out[0]) > flat(hard) / 100 || !flat(hard)) fail("tops are cut off", said);

const ffmpeg = process.argv[2];
if (ffmpeg) {
  const raw = execFileSync(ffmpeg, ["-v", "error", "-f", "f32le", "-ar", `${RATE}`, "-ac", "1", "-i", "-", "-af", "alimiter=level=disabled:limit=0.97:attack=5:release=80:latency=1", "-f", "f32le", "-"], { input: Buffer.from(mix.buffer), maxBuffer: 1 << 28 });
  const theirs = new Float32Array(raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.length - (raw.length % 4)));
  // Loudness of each tenth of a second, window against export.
  const rms = (a, i) => Math.sqrt(a.subarray(i, i + RATE / 10).reduce((s, x) => s + x * x, 0) / (RATE / 10));
  let worst = 0;
  let sum = 0;
  let count = 0;
  for (let i = RATE / 10; i + RATE / 5 < Math.min(n, theirs.length); i += RATE / 10) {
    const d = Math.abs(20 * Math.log10(rms(out[0], i + 240) / rms(theirs, i)));
    worst = Math.max(worst, d);
    sum += d;
    count++;
  }
  said.push(`export's limiter: peak ${max(theirs).toFixed(3)}, ${flat(theirs)} cut-off tops, loudness differs by ${(sum / count).toFixed(2)} dB on average, ${worst.toFixed(2)} at most`);
}
console.log(`ok: ${said.join("; ")}`);
