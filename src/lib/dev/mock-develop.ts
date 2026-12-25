// Develop and photo export for the browser-only mock: settings are kept in memory
// and the "engine" only does light, contrast, warmth and colour, so that every
// slider and look visibly does something. The real one is src-tauri/src/develop.rs.
import type { Develop } from "../types";

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Args = Record<string, any>;

/** The real list (looks.rs): id, name, group, note. */
const LOOKS: [string, string, string, string][] = [
  ["clean", "Clean", "Natural", "A little more contrast and colour. Hard to go wrong with."],
  ["vivid", "Vivid", "Natural", "Deep, rich colour for travel and landscapes."],
  ["airy", "Airy", "Natural", "Bright, soft and clean, with light shadows."],
  ["golden", "Golden hour", "Natural", "Low sun: amber light, warm skin, deep shadows."],
  ["earth", "Earthy", "Natural", "Olive greens, warm browns, quiet blues."],
  ["portrait-film", "Portrait film", "Film", "Gentle contrast and creamy skin. Made for people."],
  ["slide-film", "Slide film", "Film", "Old travel slides: deep reds, warm yellows, inky blues."],
  ["soft-chrome", "Soft chrome", "Film", "Magazine colour: muted, firm shadows, dusty blue skies."],
  ["lush-film", "Lush film", "Film", "Landscape slide film: velvet greens, violet dusk skies."],
  ["faded-film", "Faded film", "Film", "A print left in the sun: milky blacks, soft yellow light."],
  ["old-print", "Old print", "Film", "Seventies family album: red shadows, honey highlights."],
  ["teal-orange", "Teal and orange", "Cinema", "The film poster look: warm people against cool shadows."],
  ["steel", "Cold steel", "Cinema", "Thriller grey: hard contrast, little colour."],
  ["moody-green", "Moody forest", "Cinema", "Dark, quiet greens and soft light. Good under trees."],
  ["neon", "Neon night", "Cinema", "City lights: blue shadows, pink and cyan glow."],
  ["blue-dusk", "Blue dusk", "Cinema", "After sunset: cool air, warm lamps."],
  ["desert", "Desert", "Cinema", "Sand and heat: everything leans to ochre."],
  ["peach", "Peach glow", "Social", "Soft pink light and glowing skin."],
  ["cafe", "Coffee shop", "Social", "Cream whites, brown shadows, calm colours."],
  ["pop", "Pop", "Social", "Bright and punchy. Stands out in a feed."],
  ["pastel", "Pastel", "Social", "Light, powdery colours with a hint of lilac."],
  ["mono", "Classic", "Black & white", "Full, even greys with a firm black."],
  ["mono-bold", "Dramatic", "Black & white", "Dark skies, bright skin, strong contrast."],
  ["mono-soft", "Warm matte", "Black & white", "Soft greys with a warm paper tone."],
];

const saved = new Map<string, Develop>();
const seed = (s: string) => [...s].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7);

/** The mock's own picture of a photo, as pixels: what the "engine" works on. */
type Pixels = { w: number; h: number; data: Uint8ClampedArray };
const bases = new Map<string, Promise<Pixels>>();
function base(path: string, w: number, h: number, art: (path: string, edge: number) => string): Promise<Pixels> {
  const key = `${path}|${w}`;
  let p = bases.get(key);
  if (!p) {
    p = (async () => {
      const im = new Image();
      im.src = art(path, Math.max(w, h));
      await im.decode();
      const c = new OffscreenCanvas(w, h);
      const g = c.getContext("2d")!;
      g.drawImage(im, 0, 0, w, h);
      return { w, h, data: g.getImageData(0, 0, w, h).data };
    })();
    bases.set(key, p);
    if (bases.size > 6) bases.delete(bases.keys().next().value!);
  }
  return p;
}

function paint(out: Uint8ClampedArray, from: Pixels, d: Develop) {
  const k = LOOKS.findIndex((l) => l[0] === d.look);
  const amount = k < 0 ? 0 : (d.amount ?? 1);
  const mono = k >= 0 && LOOKS[k][2] === "Black & white";
  const tint = [Math.sin(k * 2.1) * 0.16, Math.sin(k * 1.3 + 1) * 0.06, Math.cos(k * 1.7) * 0.16].map((v) => (mono ? 0 : v * amount));
  const gain = 2 ** ((d.exposure ?? 0) / 2.2);
  const contrast = 1 + (d.contrast ?? 0) / 160 + (k < 0 ? 0 : 0.12 * amount);
  const colour = (1 + ((d.saturation ?? 0) + (d.vibrance ?? 0) * 0.7) / 100) * (mono ? 1 - amount : 1);
  const warm = (d.temp ?? 0) / 500;
  const lift = (d.shadows ?? 0) / 900;
  const c = from.data;
  for (let i = 0; i < c.length; i += 4) {
    const grey = c[i] * 0.3 + c[i + 1] * 0.6 + c[i + 2] * 0.1;
    for (let p = 0; p < 3; p++) {
      const q = ((grey + (c[i + p] - grey) * colour) / 255) * gain * (1 + tint[p] + (p === 0 ? warm : p === 2 ? -warm : 0)) + lift;
      out[i + p] = 255 * (0.45 + (q - 0.45) * contrast);
    }
    out[i + 3] = 255;
  }
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const newest = new Map<string, number>();

export function developHandlers(
  emit: (event: string, payload: unknown) => void,
  job: (id: string, total: number, ms: number, o: { label: string; detail?: (f: number) => string }) => Promise<boolean>,
  finish: (id: string, label: string, done: number, total: number, state: "done" | "cancelled") => Promise<void>,
  /** The mock's picture of a photo, and its shape. */
  art: (path: string, edge: number) => string,
  shape: (path: string) => [number, number],
): Record<string, (a: Args) => unknown> {
  const set = (paths: string[], d: Develop | null) => {
    for (const p of paths) d ? saved.set(p, d) : saved.delete(p);
    emit("develop-changed", { paths, develop: d });
  };
  const sizeOf = (path: string, edge: number) => {
    const [a, b] = shape(path);
    const long = Math.min(edge || 6000, 6000);
    return a >= b ? [long, Math.round((long * b) / a)] : [Math.round((long * a) / b), long];
  };
  return {
    develop_get: (a) => Object.fromEntries(a.paths.filter((p: string) => saved.has(p)).map((p: string) => [p, saved.get(p)])),
    develop_set: (a) => set(a.paths, a.develop),
    develop_auto: async (a) => {
      const n = a.paths.length;
      const label = `Auto for ${n} photo${n === 1 ? "" : "s"}`;
      const ok = await job(a.job, n, 300 + n * 200, { label });
      const done = ok ? n : Math.floor(n / 2);
      for (const p of a.paths.slice(0, done)) set([p], { ...saved.get(p), exposure: ((seed(p) % 9) - 3) / 8, shadows: 18, highlights: -22, vibrance: 14, auto: true });
      await finish(a.job, label, done, n, ok ? "done" : "cancelled");
      return { done, failed: [], cancelled: !ok };
    },
    develop_open: async (a) => {
      await wait(300);
      const [width, height] = sizeOf(a.path, a.edge);
      const raw = /\.nef$/i.test(a.path);
      if (seed(a.path) % 23 === 1) throw "The file is damaged or not a photo";
      const own = !raw || seed(a.path) % 9 !== 2;
      return { width, height, fullEdge: 6000, raw: raw && own, note: own ? null : "FoxCull can't read this camera's RAW, so this is the camera's own JPEG from inside the file. Blown highlights can't come back." };
    },
    develop_preview: async (a) => {
      const mine = (newest.get(a.lane) ?? 0) + 1;
      newest.set(a.lane, mine);
      await wait(30);
      if (newest.get(a.lane) !== mine) throw "stale";
      const [w, h] = sizeOf(a.path, a.draft ? Math.round(a.edge / 2) : a.edge);
      const px = new ImageData(w, h);
      paint(px.data, await base(a.path, w, h, art), a.develop ?? {});
      const c = new OffscreenCanvas(w, h);
      c.getContext("2d")!.putImageData(px, 0, 0);
      const jpeg = new Uint8Array(await (await c.convertToBlob({ type: "image/jpeg", quality: 0.92 })).arrayBuffer());
      const b = new Uint8Array(8 + jpeg.length);
      new DataView(b.buffer).setUint32(0, w, true);
      new DataView(b.buffer).setUint32(4, h, true);
      b.set(jpeg, 8);
      return b.buffer;
    },
    looks_list: () => LOOKS.map(([id, name, group, note]) => ({ id, name, group, note })),
    look_strip: async (a) => {
      const [w, h] = sizeOf(a.path, a.draft ? Math.round(a.edge / 2) : a.edge);
      const from = await base(a.path, w, h, art);
      const b = new ArrayBuffer(12 + LOOKS.length * w * h * 4);
      [LOOKS.length, w, h].forEach((v, i) => new DataView(b).setUint32(i * 4, v, true));
      LOOKS.forEach((l, i) => paint(new Uint8ClampedArray(b, 12 + i * w * h * 4, w * h * 4), from, { ...a.develop, look: l[0], amount: 1 }));
      return b;
    },
    look_lut: () => {
      const t = new Uint8Array(33 ** 3 * 4);
      for (let i = 0; i < 33 ** 3; i++) t.set([(i % 33) * 7.97, (Math.floor(i / 33) % 33) * 7.97, Math.floor(i / 1089) * 7.97, 255], i * 4);
      return t.buffer;
    },
    look_cube: () => "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n",
    export_photos: async (a) => {
      const n = a.paths.length;
      const label = `Exporting ${n} photo${n === 1 ? "" : "s"}`;
      const ok = await job(a.job, n, 600 + n * 400, { label, detail: (f) => a.paths[Math.min(n - 1, Math.floor(f * n))].split("/").pop() });
      const done = ok ? n : Math.floor(n / 2);
      await finish(a.job, label, done, n, ok ? "done" : "cancelled");
      const dir = (p: string) => p.slice(0, p.lastIndexOf("/"));
      const to = (p: string) => {
        const at = a.options.place === "folder" ? a.options.folder : a.options.place === "subfolder" ? `${dir(p)}/${a.options.folder}` : dir(p);
        return `${at}/${p.slice(p.lastIndexOf("/") + 1).replace(/\.[^.]+$/, "")}.jpg`;
      };
      const made = a.paths.slice(0, done).map((p: string) => ({ from: p, to: to(p) }));
      return { made, copied: 0, fromPreview: [], failed: [], skipped: 0, cancelled: !ok, bytes: done * 9.4e6, originalBytes: done * 25.1e6 };
    },
    export_photos_estimate: async (a) => {
      await wait(900);
      const q = { high: 1, standard: 0.42, small: 0.27 }[(a.options.quality ?? "high") as "high" | "standard" | "small"];
      const k = a.options.maxEdge ? Math.min(1, a.options.maxEdge / 6000) ** 2 : 1;
      return { photos: a.paths.length, bytes: a.paths.length * 9.4e6 * q * k, originalBytes: a.paths.length * 25.1e6 };
    },
  };
}
