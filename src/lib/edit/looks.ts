// The looks, and how one is drawn in the browser. Everything here mirrors the
// export filters in commands.rs (eq_folded, warmth_filter, splittone_filter):
// change one side and the film no longer looks like its preview.
import type { EditAdjustments } from "../types";
import { NEUTRAL, type Look } from "./model";

export type LookId =
  | "warmportrait"
  | "softskin"
  | "goldenhour"
  | "vivid"
  | "orangeteal"
  | "mono"
  | "noir"
  | "tealorange"
  | "batman"
  | "moody"
  | "osmo"
  | "delog";

// Parameter-set presets: each is a full EditAdjustments, so the intensity
// slider can scale any of them uniformly as neutral + (preset − neutral)×t.
// Values are tuned so each look is CLEARLY visible at intensity 100% and still
// tasteful at 50%. Warmth ±0.5 = ±25% R/B channel gain; splitTone 1.0 = a full
// orange-highlight / teal-shadow separation (see warmthMatrix / splitTables below,
// which the ffmpeg export mirrors channel-for-channel).
export const LOOKS: Record<LookId, { label: string; hint: string; values: EditAdjustments }> = {
  // — Vlog & Portrait — skin-friendly warmth, soft contrast.
  // Gentle lift + real warmth, saturation barely up so skin stays believable.
  warmportrait: { label: "Warm Portrait", hint: "Flattering skin warmth", values: { brightness: 0.03, contrast: 1.06, saturation: 1.05, warmth: 0.16, sharpen: 0.1, splitTone: 0 } },
  // Beauty look: blacks lifted (contrast < 1), soft, a touch of warm/teal glow.
  softskin: { label: "Soft Skin", hint: "Soft, lifted, gentle", values: { brightness: 0.05, contrast: 0.94, saturation: 0.98, warmth: 0.1, sharpen: 0.06, splitTone: 0.18 } },
  // Golden hour: strong warmth + a hint of orange/teal for that sunset glow.
  goldenhour: { label: "Golden Hour", hint: "Warm sunset glow", values: { brightness: 0.03, contrast: 1.08, saturation: 1.12, warmth: 0.3, sharpen: 0.1, splitTone: 0.22 } },

  // — Drone & Landscape — punchy clarity, vivid but not neon.
  // Big saturation + contrast + sharpen lift for Mavic / drone footage.
  vivid: { label: "Vivid", hint: "Punchy drone pop", values: { brightness: 0.02, contrast: 1.18, saturation: 1.4, warmth: 0.05, sharpen: 0.22, splitTone: 0 } },
  // The travel split-tone — curves do the teal/orange, params add saturation polish.
  orangeteal: { label: "Orange & Teal", hint: "Travel split-tone", values: { brightness: 0.02, contrast: 1.1, saturation: 1.16, warmth: 0.06, sharpen: 0.14, splitTone: 1 } },

  // — Black & White — a clean neutral and a hard noir.
  // Neutral monochrome, mild contrast, gentle clarity.
  mono: { label: "Mono", hint: "Classic neutral B&W", values: { brightness: 0.02, contrast: 1.12, saturation: 0, warmth: 0, sharpen: 0.12, splitTone: 0 } },
  // High-contrast noir: crushed blacks, hard whites.
  noir: { label: "Noir", hint: "High-contrast mono", values: { brightness: -0.02, contrast: 1.42, saturation: 0, warmth: 0, sharpen: 0.16, splitTone: 0 } },

  // — Cinematic — teal shadows, orange highlights, moody low sat.
  // Blockbuster grade: full orange/teal split, saturation pulled back for film feel.
  tealorange: { label: "Teal & Orange", hint: "Blockbuster grade", values: { brightness: 0, contrast: 1.06, saturation: 0.9, warmth: 0.08, sharpen: 0.1, splitTone: 1.25 } },
  // The Batman (2022): underexposed-but-lifted blacks, heavily desaturated,
  // cool/teal-leaning — Fraser/Cole's grade approximated globally.
  batman: { label: "The Batman", hint: "Dark, cool, gritty", values: { brightness: 0.05, contrast: 0.9, saturation: 0.58, warmth: -0.26, sharpen: 0.06, splitTone: 0.3 } },
  // Faded matte film: low contrast, low sat, slightly cool, soft split.
  moody: { label: "Moody Film", hint: "Faded matte film", values: { brightness: 0.06, contrast: 0.88, saturation: 0.8, warmth: -0.05, sharpen: 0.05, splitTone: 0.42 } },

  // — Clean & Correction — natural, and a rescue for flat footage.
  // Osmo Pocket 3 natural: barely-there polish that keeps colours true.
  osmo: { label: "Osmo Clean", hint: "Pocket 3 natural", values: { brightness: 0.01, contrast: 1.06, saturation: 1.08, warmth: 0.05, sharpen: 0.14, splitTone: 0 } },
  // De-log: strong contrast + saturation recovery for flat / log-ish footage.
  delog: { label: "De-Log Boost", hint: "Revive flat footage", values: { brightness: -0.02, contrast: 1.32, saturation: 1.3, warmth: 0.06, sharpen: 0.16, splitTone: 0 } },
};

// Presets by what they are for, as the Look panel filters them.
export const LOOK_GROUPS: { id: string; label: string; looks: LookId[] }[] = [
  { id: "portrait", label: "Vlog & Portrait", looks: ["warmportrait", "softskin", "goldenhour"] },
  { id: "landscape", label: "Drone & Landscape", looks: ["vivid", "orangeteal"] },
  { id: "bw", label: "Black & White", looks: ["mono", "noir"] },
  { id: "cinematic", label: "Cinematic", looks: ["tealorange", "batman", "moody"] },
  { id: "clean", label: "Clean & Correction", looks: ["osmo", "delog"] },
];

/** A preset at a strength: neutral + (preset - neutral) x amount, which works
 *  for every field at once. */
export function lookOf(id: LookId, amount = 1): Look {
  const v = LOOKS[id].values;
  const adj = { ...NEUTRAL };
  for (const k of Object.keys(NEUTRAL) as (keyof EditAdjustments)[]) adj[k] = NEUTRAL[k] + (v[k] - NEUTRAL[k]) * amount;
  return { preset: id, amount, adj };
}

/** Brightness, contrast and saturation are CSS filters; warmth and the split
 *  tone need the SVG filter `svgId` (see LookFilter.svelte). Empty when the look
 *  does nothing, so an ungraded clip costs nothing. */
export function lookCss(a: EditAdjustments, svgId: string): string {
  const parts: string[] = [];
  // ffmpeg's eq works on the brightness of a pixel alone, in video levels
  // (16 to 235): out = c * in + o. CSS brightness() and contrast() work on red,
  // green and blue, so together they give the same line but also scale the
  // colour by c, which saturate() takes back. Which goes first decides what is
  // cut off at white and black on the way; this way round nothing is that eq
  // would have kept. (Until 2026-12-24 Vivid showed 23 % more colour here
  // than it had in the export.)
  // The two numbers are eq_folded's: brightness as a gain of 1 + b.
  const c = Math.max(0.05, (1 + a.brightness) * a.contrast);
  const o = (111.5 * (1 - c) + 255 * 0.5 * a.contrast * a.brightness) / 219;
  if (Math.abs(a.brightness) > 0.0005 || Math.abs(c - 1) > 0.0005) {
    if (o > 0) parts.push(`contrast(${(c / (c + 2 * o)).toFixed(4)})`, `brightness(${(c + 2 * o).toFixed(4)})`);
    else parts.push(`brightness(${(c / (1 - 2 * o)).toFixed(4)})`, `contrast(${(1 - 2 * o).toFixed(4)})`);
  }
  if (Math.abs(a.saturation / c - 1) > 0.0005) parts.push(`saturate(${(a.saturation / c).toFixed(4)})`);
  if (needsSvg(a)) parts.push(`url(#${svgId})`);
  return parts.join(" ");
}
export const needsSvg = (a: EditAdjustments) => Math.abs(a.warmth) >= 0.001 || a.splitTone >= 0.001;

/** Red up and blue down by up to a quarter: colorchannelmixer in the export. */
export function warmthMatrix(warmth: number): string {
  const w = Math.max(-0.5, Math.min(0.5, warmth));
  return `${(1 + 0.5 * w).toFixed(4)} 0 0 0 0  0 1 0 0 0  0 0 ${(1 - 0.5 * w).toFixed(4)} 0 0  0 0 0 1 0`;
}

/** Orange highlights, teal shadows: the export's curves at the same points. */
export function splitTables(amount: number): { r: string; g: string; b: string } {
  const a = Math.max(0, Math.min(1.5, amount));
  const xs = [0, 0.25, 0.5, 0.75, 1];
  const tbl = (d: number[]) => xs.map((x, i) => Math.max(0, Math.min(1, x + a * d[i])).toFixed(4)).join(" ");
  return { r: tbl([-0.08, -0.03, 0.05, 0.13, 0.09]), g: tbl([0.04, 0.02, 0, -0.03, -0.05]), b: tbl([0.13, 0.07, 0, -0.07, -0.12]) };
}
