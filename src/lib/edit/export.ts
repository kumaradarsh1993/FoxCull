// From an edit and three choices to an export: what size it can be, whether it
// has to be re-encoded and why, how long that takes, and the request itself.
import type { EditExportRequest, MediaProbe } from "../types";
import { DRIFT, NEUTRAL, SHAPES, STILL_FILE, isPlain, pictures, soundUntouched, sounds, type Edit } from "./model";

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
};

export const PURPOSES: Record<Purpose, { label: string; hint: string; quality: Quality; short: number }> = {
  instagram: { label: "Instagram", hint: "1080 wide, the size Instagram shows", quality: "high", short: 1080 },
  send: { label: "WhatsApp", hint: "Smaller, quick to send", quality: "standard", short: 720 },
  best: { label: "Full quality", hint: "As filmed, to keep or edit again", quality: "best", short: 0 },
};

const even = (n: number) => Math.max(2, Math.round(n / 2) * 2);
const stem = (n: string) => n.replace(/\.[^.]+$/, "");
export const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;
/** 29.97 and 30.01 are both 30. */
export const fpsClass = (f: number) => (f > 0 ? ([12, 15, 24, 25, 30, 48, 50, 60, 72, 90, 100, 120, 240].find((c) => c >= f * 0.98) ?? Math.round(f)) : 0);
export const facing = (p: { width: number; height: number }) => (p.height > p.width ? "upright" : p.height === p.width ? "square" : "sideways");

/** How `p` differs from `ref` in ways the export has to iron out, or null. */
export function difference(p: MediaProbe | undefined, ref: MediaProbe | undefined): string | null {
  if (!p?.width || !ref?.width || p === ref) return null;
  const out: string[] = [];
  if (facing(p) !== facing(ref)) out.push(facing(p));
  else if (p.width !== ref.width || p.height !== ref.height) out.push(`${p.width}×${p.height}`);
  if (fpsClass(p.fps) && fpsClass(ref.fps) && fpsClass(p.fps) !== fpsClass(ref.fps)) out.push(`${fpsClass(p.fps)} fps`);
  if (!!p.hdr !== !!ref.hdr) out.push(p.hdr ? "HDR" : "not HDR");
  if (p.codec && ref.codec && p.codec !== ref.codec) out.push(p.codec);
  return out.length ? out.join(", ") : null;
}

/** The frame of an uncropped film: its largest clip's. */
export function canvas(e: Edit, probes: Record<string, MediaProbe>): { w: number; h: number } | null {
  let best: { w: number; h: number } | null = null;
  // A film with any video in it is as big as the video: a photo has far more
  // pixels and would make every one of them 4K.
  const all = [...e.clips, ...e.covers];
  for (const c of all.some((x) => !x.still) ? all.filter((x) => !x.still) : all) {
    const p = probes[c.path];
    if (p?.width && p.height && (!best || p.width * p.height > best.w * best.h)) best = { w: p.width, h: p.height };
  }
  return best;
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

/** Pixels of picture across the frame's short side, for the clip that has the
 *  most and the one that has the least. */
function detail(e: Edit, probes: Record<string, MediaProbe>): { most: number; least: number; softest: string } {
  const a = frameAspect(e, probes);
  let most = 0;
  let least = Infinity;
  let softest = "";
  for (const c of [...e.clips, ...e.covers]) {
    const p = probes[c.path];
    if (!p?.width) continue;
    const w = Math.min(p.width, p.height * a) / c.zoom;
    const short = a >= 1 ? w / a : w;
    most = Math.max(most, short);
    if (short < least) {
      least = short;
      softest = c.name;
    }
  }
  return { most, least: Number.isFinite(least) ? least : 0, softest };
}

export type Plan = {
  w: number;
  h: number;
  fps: number;
  seconds: number;
  /** Why it has to be re-encoded; empty = an exact copy. */
  reasons: string[];
  hdr: boolean;
  /** Clips enlarged past their own pixels: how much, and the worst one. */
  soft: { by: number; name: string } | null;
  sizes: { short: number; label: string }[];
  rates: { fps: number; label: string }[];
  filmed: { size: string; fps: string; codec: string };
  takes: number;
  ext: string;
};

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

export function plan(e: Edit, probes: Record<string, MediaProbe>, c: Choices): Plan {
  const parts = pictures(e);
  const seconds = parts.reduce((t, p) => t + p.end - p.start, 0);
  const paths = [...new Set(parts.filter((p) => !p.clip.still).map((p) => p.clip.path))];
  const photos = parts.some((p) => p.clip.still);
  const read = paths.map((p) => probes[p]).filter((p): p is MediaProbe => !!p?.width);
  const first = probes[paths[0]];
  const own = canvas(e, probes);
  const crops = e.shape !== "original";
  const { most, least, softest } = detail(e, probes);
  const filmedFps = Math.max(0, ...read.map((p) => fpsClass(p.fps)));
  const fps = Math.min(60, c.fps || filmedFps || 30);
  const hdr = read.some((p) => p.hdr);

  // As filmed, but never enlarged on purpose: a 1080p crop isn't "4K".
  const asFilmed = crops ? [2160, 1440, 1080].find((s) => most >= s * 0.98) ?? 1080 : 0;
  const short = c.size || asFilmed;
  const { w, h } = short ? sizeAt(e, probes, short) : { w: own?.w ?? 0, h: own?.h ?? 0 };

  const reasons: string[] = [];
  if (crops) reasons.push(`the ${SHAPES[e.shape].label} shape`);
  if (!crops && c.size && own && (w !== own.w || h !== own.h)) reasons.push("the new size");
  if (read.some((p) => p !== first && (p.width !== first?.width || p.height !== first?.height || p.codec !== first?.codec || p.hdr !== first?.hdr || fpsClass(p.fps) !== fpsClass(first?.fps ?? 0)))) reasons.push("clips that differ");
  if ([...e.clips, ...e.covers].some((x) => !isPlain(x.look))) reasons.push("the look");
  if (photos) reasons.push("the photos");
  if (e.covers.length) reasons.push(e.covers.length > 1 ? "the covers" : "the cover");
  if (e.songs.length) reasons.push(e.songs.length > 1 ? "the songs" : "the song");
  else if ((e.clipSound !== 1 || e.clips.some((x) => !x.still && x.volume !== 1)) && !e.covers.length) reasons.push("the volume");
  if (c.fps && filmedFps && fps !== Math.min(60, filmedFps)) reasons.push("the frame rate");
  if (c.purpose !== "best" && hdr && !c.keepHdr) reasons.push("the HDR colours");
  if (c.purpose !== "best" && !reasons.length && filmedFps > 60) reasons.push("the frame rate");

  const sizes: Plan["sizes"] = [];
  if (!crops) sizes.push({ short: 0, label: own ? `${own.w} × ${own.h}, as filmed` : "As filmed" });
  for (const s of [2160, 1440, 1080, 720]) {
    if (crops ? s > 1080 && most < s * 0.98 : own && s >= Math.min(own.w, own.h)) continue;
    const z = sizeAt(e, probes, s);
    sizes.push({ short: s, label: `${z.w} × ${z.h}` });
  }
  const rates: Plan["rates"] = [{ fps: 0, label: filmedFps ? `${Math.min(60, filmedFps)} fps${filmedFps > 60 ? ` (filmed at ${filmedFps})` : ", as filmed"}` : "As filmed" }];
  for (const f of [30, 25, 24]) if (filmedFps > f) rates.push({ fps: f, label: `${f} fps` });

  const out = { w, h, fps, seconds, hdr };
  const kinds = [...new Set(read.map((p) => `${p.width}×${p.height}`))];
  const speeds = [...new Set(read.map((p) => fpsClass(p.fps)))].sort((a, b) => a - b);
  const codecs = [...new Set(read.map((p) => p.codec ?? "?"))];
  return {
    ...out,
    reasons,
    soft: crops && least > 0 && least < short * 0.9 ? { by: short / least, name: softest } : null,
    sizes,
    rates,
    filmed: {
      size: kinds.length > 2 ? `${kinds.length} sizes` : kinds.join(", "),
      fps: speeds.length ? `${speeds.join(", ")} fps` : "",
      codec: codecs.join(", ") + (hdr ? ", HDR" : "") + (photos ? (codecs.length ? " and photos" : "photos") : ""),
    },
    takes: reasons.length ? Math.max(2, 1.5 + work(out, c.keepHdr) * pace()) : Math.max(1, seconds / 60),
    ext: reasons.length ? "mp4" : (baseName(paths[0] ?? "a.mp4").match(/\.([^.]+)$/)?.[1] ?? "mp4"),
  };
}

/** Names carry their history: the grid reads its badges and stacks from these
 *  endings (DJI_0674_IG_reel sits with DJI_0674). */
export function suggestName(e: Edit, purpose: Purpose): string {
  const parts = pictures(e);
  if (!parts.length) return "film";
  const a = parts[0].clip;
  const other = parts.find((p) => p.clip.path !== a.path);
  if (other) return `${stem(a.name)}_${stem(other.clip.name)}_mix`;
  const bits = [stem(a.name)];
  if (purpose === "instagram") bits.push("IG", ...(e.shape === "portrait" ? ["reel"] : e.shape === "square" ? ["sq"] : e.shape === "wide" ? ["wide"] : e.shape === "post" ? ["post"] : []));
  else if (purpose === "send") bits.push("mobile");
  else {
    if (e.clips.length > 1 || a.inS > 0.05 || a.outS < a.duration - 0.05) bits.push("trim");
    if (e.shape !== "original") bits.push("crop");
    if (bits.length === 1) bits.push("edit");
  }
  return bits.join("_");
}

export function request(e: Edit, p: Plan, c: Choices, name: string, folder: string | null): EditExportRequest {
  const render = p.reasons.length > 0;
  const crops = e.shape !== "original";
  const heard = sounds(e);
  return {
    clips: pictures(e).map((x) => ({
      path: x.clip.path,
      in_s: x.inS,
      out_s: x.outS,
      crop_x: x.clip.cropX,
      crop_y: x.clip.cropY,
      zoom: x.clip.zoom,
      adjustments: isPlain(x.clip.look) ? null : x.clip.look.adj,
      photo: x.clip.still ? { zoom_from_s: x.inS - STILL_FILE / 2, zoom_per_s: x.clip.drift ? DRIFT : 0 } : null,
    })),
    output_w: crops || c.size ? p.w : 0,
    output_h: crops || c.size ? p.h : 0,
    fit: crops ? "crop" : "original",
    encoder: c.encoder,
    quality: c.quality,
    adjustments: NEUTRAL,
    music_path: null,
    preserve_source_audio: true,
    sounds: soundUntouched(e) ? null : heard.map((s) => ({ path: s.path, in_s: s.inS, out_s: s.outS, at_s: s.at, volume: s.volume, fade_out_s: s.fadeOut })),
    destination: folder,
    basename: name,
    friendly_name: true,
    normalize: render,
    cap_bitrate: c.purpose === "instagram",
    keep_hdr: render && p.hdr && c.keepHdr,
    fps: render ? p.fps : null,
  };
}
