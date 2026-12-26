// From an edit and three choices to an export: what size it can be, whether it
// has to be re-encoded and why, how long that takes, and the request itself.
import type { EditExportRequest, MediaProbe } from "../types";
import { DRIFT, NEUTRAL, SHAPES, STILL_FILE, blackIn, filmLength, isPlain, pictures, untouched, voices, type Edit, type Picture } from "./model";

export type Purpose = "instagram" | "send" | "best";
export type Quality = EditExportRequest["quality"];
export type Choices = {
  purpose: Purpose;
  /** Short side in pixels; 0 = as filmed. */
  size: number;
  /** 0 = as filmed (60 at most). */
  fps: number;
  quality: Quality;
  keepHdr: boolean;
  encoder: EditExportRequest["encoder"];
  /** Of a film that could be copied: "exact" re-encodes so that it starts where
   *  it was cut, "copy" starts at the full frame before. Not said: exact when
   *  that is more than `LATE_S` off. */
  cuts?: "exact" | "copy";
};
/** A copy may start this much early without asking. */
export const LATE_S = 0.5;

export const PURPOSES: Record<Purpose, { label: string; hint: string; quality: Quality; short: number; hdr?: true }> = {
  instagram: { label: "Instagram", hint: "1080 wide, the size Instagram shows", quality: "high", short: 1080 },
  send: { label: "WhatsApp", hint: "Smaller, quick to send", quality: "standard", short: 720 },
  best: { label: "Full quality", hint: "As filmed, to keep or edit again", quality: "best", short: 0, hdr: true },
};

const even = (n: number) => Math.max(2, Math.round(n / 2) * 2);
const stem = (n: string) => n.replace(/\.[^.]+$/, "");
export const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;
/** 29.97 and 30.01 are both 30. */
export const fpsClass = (f: number) => (f > 0 ? ([12, 15, 24, 25, 30, 48, 50, 60, 72, 90, 100, 120, 240].find((c) => c >= f * 0.98) ?? Math.round(f)) : 0);
export const facing = (p: { width: number; height: number }) => (p.height > p.width ? "upright" : p.height === p.width ? "square" : "sideways");

type Kindred = Pick<MediaProbe, "width" | "height" | "fps" | "hdr" | "codec">;
/** How `p` differs from `ref` in ways one can see, or null. How it was compressed
 *  isn't one: only `plan` asks that, to know whether a copy will do. */
export function difference(p: MediaProbe | undefined, ref: Kindred | null | undefined): string | null {
  if (!p?.width || !ref?.width) return null;
  const out: string[] = [];
  if (facing(p) !== facing(ref)) out.push(facing(p));
  else if (p.width !== ref.width || p.height !== ref.height) out.push(`${p.width}×${p.height}`);
  if (fpsClass(p.fps) && fpsClass(ref.fps) && fpsClass(p.fps) !== fpsClass(ref.fps)) out.push(`${fpsClass(p.fps)} fps`);
  if (!!p.hdr !== !!ref.hdr) out.push(p.hdr ? "HDR" : "not HDR");
  return out.length ? out.join(", ") : null;
}

/** What most seconds of these have. */
function most<T>(parts: { s: number; v: T | null }[], bigger: (v: T) => number): T | null {
  const sums = new Map<string, { s: number; v: T }>();
  for (const { s, v } of parts) {
    if (v == null) continue;
    const had = sums.get(String(v));
    if (had) had.s += s;
    else sums.set(String(v), { s, v });
  }
  // Two that fill the same time: the bigger one, so nothing is thrown away.
  return [...sums.values()].sort((a, b) => b.s - a.s || bigger(b.v) - bigger(a.v))[0]?.v ?? null;
}
/** The size, speed and kind that most of the film was shot in: what it's
 *  exported in as filmed. Photos have far more pixels than any video and count
 *  only when there is nothing else. */
export function norm(e: Edit, probes: Record<string, MediaProbe>): Kindred | null {
  const all = pictures(e).filter((p) => p.clip);
  const film = all.some((p) => !p.clip!.still) ? all.filter((p) => !p.clip!.still) : all;
  const parts = film.flatMap((p) => {
    const probe = probes[p.clip!.path];
    return probe?.width ? [{ s: p.end - p.start, probe }] : [];
  });
  if (!parts.length) return null;
  const size = most(parts.map((x) => ({ s: x.s, v: `${x.probe.width}x${x.probe.height}` })), (v) => v.split("x").reduce((a, b) => a * Number(b), 1))!;
  const [width, height] = size.split("x").map(Number);
  return {
    width,
    height,
    fps: most(parts.map((x) => ({ s: x.s, v: fpsClass(x.probe.fps) || null })), (v) => v) ?? 0,
    hdr: most(parts.map((x) => ({ s: x.s, v: x.probe.hdr ? 1 : 0 })), (v) => v) === 1,
    codec: most(parts.map((x) => ({ s: x.s, v: x.probe.codec })), () => 0),
  };
}

/** The frame of an uncropped film. */
export function canvas(e: Edit, probes: Record<string, MediaProbe>): { w: number; h: number } | null {
  const n = norm(e, probes);
  return n && { w: n.width, h: n.height };
}
export function frameAspect(e: Edit, probes: Record<string, MediaProbe>): number {
  const s = SHAPES[e.shape];
  if (s.w) return s.w / s.h;
  const c = canvas(e, probes);
  return c ? c.w / c.h : 16 / 9;
}

/** The shape at a short side: 1080 → 1080×1920 for 9:16. */
function sizeAt(e: Edit, probes: Record<string, MediaProbe>, short: number): { w: number; h: number } {
  const a = frameAspect(e, probes);
  return a >= 1 ? { w: even(short * a), h: even(short) } : { w: even(short), h: even(short / a) };
}

/** Pixels of picture across the frame's short side: what most of the film has,
 *  and the clip with the fewest. */
function detail(e: Edit, probes: Record<string, MediaProbe>): { usual: number; least: number; softest: string } {
  const a = frameAspect(e, probes);
  const parts: { s: number; v: number }[] = [];
  let least = Infinity;
  let softest = "";
  for (const { clip, start, end } of pictures(e)) {
    const p = clip ? probes[clip.path] : null;
    if (!clip || !p?.width) continue;
    const w = Math.min(p.width, p.height * a) / clip.zoom;
    const short = a >= 1 ? w / a : w;
    parts.push({ s: end - start, v: Math.round(short) });
    if (short < least) {
      least = short;
      softest = clip.name;
    }
  }
  // Which of the sizes on offer most of it fills.
  const level = most(parts.map((x) => ({ s: x.s, v: [2160, 1440, 1080].find((s) => x.v >= s * 0.98) ?? 720 })), (v) => v);
  return { usual: level ?? 0, least: Number.isFinite(least) ? least : 0, softest };
}

export type Plan = {
  w: number;
  h: number;
  fps: number;
  seconds: number;
  /** Why it has to be re-encoded; empty = an exact copy. */
  reasons: string[];
  /** Something in it was filmed in HDR. */
  hdr: boolean;
  /** Why a re-encoded film can't stay HDR; null = it can. */
  hdrLost: string | null;
  /** It is exported in HDR. */
  keepsHdr: boolean;
  /** Black between clips: how many times, and how long in all. */
  gaps: { n: number; seconds: number } | null;
  /** Said when the film's files differ: what it is exported in, and why. */
  mixed: string | null;
  /** Clips enlarged past their own pixels: how much, and the worst one. */
  soft: { by: number; name: string } | null;
  sizes: { short: number; label: string }[];
  rates: { fps: number; label: string }[];
  filmed: { size: string; fps: string; codec: string };
  takes: number;
  ext: string;
  /** Only the cuts decide whether it is copied; then the owner can choose. */
  choice: boolean;
  /** How early the worst cut of a copy would start. */
  early: number;
};
/** The cuts of a film that a copy could miss. */
export const cutsOf = (e: Edit) => pictures(e).flatMap((p) => (p.clip && !p.clip.still && p.inS > 0.001 ? [{ path: p.clip.path, in_s: p.inS }] : []));

/** Seconds of work per million pixels encoded, learnt from the exports this
 *  computer has done (a GTX 1070 laptop's processor to begin with). */
const SPEED_KEY = "foxcull-export-speed-v1";
function pace(): number {
  try {
    const v = Number(localStorage.getItem(SPEED_KEY));
    return v > 0.0005 && v < 1 ? v : 0.021;
  } catch {
    return 0.021;
  }
}
const work = (p: { w: number; h: number; fps: number; seconds: number; hdr: boolean }, keepHdr: boolean) => ((p.w * p.h * p.fps * p.seconds) / 1e6) * (p.hdr ? (keepHdr ? 3 : 1.7) : 1);
export function learn(p: Plan, keepHdr: boolean, took: number) {
  const now = took / Math.max(1, work(p, keepHdr));
  if (!p.reasons.length || !(now > 0)) return;
  try {
    localStorage.setItem(SPEED_KEY, String(pace() * 0.4 + now * 0.6));
  } catch {
    /* it keeps guessing */
  }
}

/** `early`: how many seconds early the worst cut would start in a copy. */
export function plan(e: Edit, probes: Record<string, MediaProbe>, c: Choices, early = 0): Plan {
  const parts = pictures(e);
  const seconds = filmLength(e);
  const shown = parts.filter((p) => p.clip);
  const paths = [...new Set(shown.filter((p) => !p.clip!.still).map((p) => p.clip!.path))];
  const photos = shown.some((p) => p.clip!.still);
  const read = paths.map((p) => probes[p]).filter((p): p is MediaProbe => !!p?.width);
  const first = read[0];
  const usual = norm(e, probes);
  const own = canvas(e, probes);
  const crops = e.shape !== "original";
  const { usual: pixels, least, softest } = detail(e, probes);
  const filmedFps = photos && !paths.length ? 0 : (usual?.fps ?? 0);
  const fastest = Math.max(0, ...read.map((p) => fpsClass(p.fps)));
  const fps = Math.min(60, c.fps || filmedFps || 30);
  const hdr = read.some((p) => p.hdr);
  const black = blackIn(e);
  // One file has one kind of colours, and what isn't in it would come out wrong. The
  // looks work in 8 bits: in HDR a sky would get steps.
  const hdrLost = !hdr
    ? null
    : photos
      ? "photos have no HDR"
      : read.some((p) => !p.hdr)
        ? "some of the clips have none"
        : read.some((p) => !!p.pq !== !!first.pq)
          ? "the clips have two kinds of it"
          : shown.some((p) => !isPlain(p.clip!.look))
            ? "a look can't be put on it"
            : null;
  const keepsHdr = hdr && c.keepHdr && !hdrLost;

  // As filmed, but never enlarged on purpose: a 1080p crop isn't "4K".
  const asFilmed = crops ? Math.max(1080, pixels) : 0;
  const short = c.size || asFilmed;
  const { w, h } = short ? sizeAt(e, probes, short) : { w: even(own?.w ?? 0), h: even(own?.h ?? 0) };

  const reasons: string[] = [];
  if (crops) reasons.push(`the ${SHAPES[e.shape].label} shape`);
  if (!crops && c.size && own && (w !== even(own.w) || h !== even(own.h))) reasons.push("the new size");
  const differ = read.some((p) => p !== first && (p.width !== first.width || p.height !== first.height || p.codec !== first.codec || !!p.hdr !== !!first.hdr || fpsClass(p.fps) !== fpsClass(first.fps)));
  // A copy of a clip with sound and one without ends up silent from there on.
  const uneven = read.some((p) => (p.audio === false) !== (first.audio === false));
  if (differ || uneven) reasons.push("clips that differ");
  if (shown.some((p) => !isPlain(p.clip!.look))) reasons.push("the look");
  if (photos) reasons.push("the photos");
  if (black.length) reasons.push(black.length > 1 ? "the gaps" : "the gap");
  const heard = voices(e);
  const songs = new Set(heard.filter((v) => !v.linked).map((v) => v.path)).size;
  if (!photos && !black.length && !untouched(e, (p) => probes[p]?.audio === false)) reasons.push(songs ? (songs > 1 ? "the added sounds" : "the added sound") : "changes to the sound");
  else if (songs) reasons.push(songs > 1 ? "the added sounds" : "the added sound");
  if (c.fps && filmedFps && fps !== Math.min(60, filmedFps)) reasons.push("the frame rate");
  if (c.purpose !== "best" && hdr && !keepsHdr) reasons.push("the HDR colours");
  if (c.purpose !== "best" && !reasons.length && fastest > 60) reasons.push("the frame rate");
  const choice = !reasons.length && early > 0.04;
  if (choice && (c.cuts ? c.cuts === "exact" : early > LATE_S)) reasons.push("the cuts, which fall between full frames");

  const sizes: Plan["sizes"] = [];
  if (!crops) sizes.push({ short: 0, label: own ? `${own.w} × ${own.h}, as filmed` : "As filmed" });
  for (const s of [2160, 1440, 1080, 720]) {
    if (crops ? s > 1080 && pixels < s : own && s >= Math.min(own.w, own.h)) continue;
    const z = sizeAt(e, probes, s);
    sizes.push({ short: s, label: `${z.w} × ${z.h}` });
  }
  const rates: Plan["rates"] = [{ fps: 0, label: filmedFps ? `${Math.min(60, filmedFps)} fps${filmedFps > 60 ? ` (filmed at ${filmedFps})` : ", as filmed"}` : "As filmed" }];
  for (const f of [30, 25, 24]) if (filmedFps > f) rates.push({ fps: f, label: `${f} fps` });

  const out = { w, h, fps, seconds, hdr };
  const kinds = [...new Set(read.map((p) => `${p.width}×${p.height}`))];
  const speeds = [...new Set(read.map((p) => fpsClass(p.fps)))].sort((a, b) => a - b);
  const codecs = [...new Set(read.map((p) => p.codec ?? "?"))];
  const said = kinds.length > 1 || speeds.length > 1;
  return {
    ...out,
    reasons,
    hdrLost,
    keepsHdr: keepsHdr && reasons.length > 0,
    gaps: black.length ? { n: black.length, seconds: black.reduce((t, g) => t + g.b - g.a, 0) } : null,
    mixed: said && !crops && !c.size && !c.fps ? `Most of the film is ${[kinds.length > 1 && own ? `${own.w} × ${own.h}` : null, speeds.length > 1 && filmedFps ? `${filmedFps} fps` : null].filter(Boolean).join(" at ")}, so all of it is exported like that.` : null,
    soft: crops && least > 0 && least < short * 0.9 ? { by: short / least, name: softest } : null,
    sizes,
    rates,
    filmed: {
      size: kinds.length > 2 ? `${kinds.length} sizes` : kinds.join(", "),
      fps: speeds.length ? `${speeds.join(", ")} fps` : "",
      codec: codecs.join(", ") + (hdr ? ", HDR" : "") + (photos ? (codecs.length ? " and photos" : "photos") : ""),
    },
    takes: reasons.length ? Math.max(2, 1.5 + work(out, keepsHdr) * pace()) : Math.max(1, seconds / 60),
    choice,
    early,
    ext: reasons.length ? "mp4" : (baseName(paths[0] ?? "a.mp4").match(/\.([^.]+)$/)?.[1] ?? "mp4"),
  };
}

/** Names carry their history: the grid reads its badges and stacks from these
 *  endings (DJI_0674_IG_reel sits with DJI_0674). */
export function suggestName(e: Edit, purpose: Purpose): string {
  const parts = pictures(e).filter((p) => p.clip);
  if (!parts.length) return stem(voices(e)[0] ? baseName(voices(e)[0].path) : "film");
  const a = parts[0].clip!;
  const other = parts.find((p) => p.clip!.path !== a.path);
  if (other) return `${stem(a.name)}_${stem(other.clip!.name)}_mix`;
  const bits = [stem(a.name)];
  if (purpose === "instagram") bits.push("IG", ...(e.shape === "portrait" ? ["reel"] : e.shape === "square" ? ["sq"] : e.shape === "wide" ? ["wide"] : e.shape === "post" ? ["post"] : []));
  else if (purpose === "send") bits.push("mobile");
  else {
    if (parts.length > 1 || parts[0].inS > 0.05 || parts[0].outS < a.duration - 0.05) bits.push("trim");
    if (e.shape !== "original") bits.push("crop");
    if (bits.length === 1) bits.push("edit");
  }
  return bits.join("_");
}

/** The film's stretches on whole frames, the way the export counts them: one too
 *  short for a frame of its own goes, and nothing drifts over many cuts. */
function onFrames(parts: Picture[], fps: number): Picture[] {
  const at = (t: number) => Math.round(t * fps) / fps;
  return parts.flatMap((p) => {
    const [a, b] = [at(p.start), at(p.end)];
    if (b - a < 1e-6) return [];
    return [{ ...p, start: a, end: b, inS: Math.max(0, p.inS + a - p.start), outS: Math.max(0, p.inS + a - p.start) + b - a }];
  });
}

export function request(e: Edit, p: Plan, c: Choices, name: string, folder: string | null): EditExportRequest {
  const render = p.reasons.length > 0;
  const crops = e.shape !== "original";
  const parts = render ? onFrames(pictures(e), p.fps) : pictures(e);
  return {
    clips: parts.map((x) => {
      const k = x.clip;
      if (!k) return { path: "", gap: true, in_s: 0, out_s: x.end - x.start, crop_x: 0.5, crop_y: 0.5, zoom: 1, adjustments: null, photo: null };
      return {
        path: k.path,
        in_s: x.inS,
        out_s: x.outS,
        crop_x: k.cropX,
        crop_y: k.cropY,
        zoom: k.zoom,
        adjustments: isPlain(k.look) ? null : k.look.adj,
        photo: k.still ? { zoom_from_s: x.inS - STILL_FILE / 2, zoom_per_s: k.drift ? DRIFT : 0 } : null,
      };
    }),
    output_w: render ? p.w : 0,
    output_h: render ? p.h : 0,
    fit: crops ? "crop" : "original",
    encoder: c.encoder,
    quality: c.quality,
    adjustments: NEUTRAL,
    music_path: null,
    preserve_source_audio: true,
    sounds: render ? voices(e).map((s) => ({ path: s.path, in_s: s.inS, out_s: s.outS, at_s: s.at, volume: s.volume, fade_in_s: s.fadeIn, faded_s: s.faded, fade_out_s: s.fadeOut })) : null,
    destination: folder,
    basename: name,
    friendly_name: true,
    normalize: render,
    cap_bitrate: c.purpose === "instagram",
    keep_hdr: p.keepsHdr,
    fps: render ? p.fps : null,
  };
}
