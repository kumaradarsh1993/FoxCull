// Catching while dragging: the same number of pixels at every zoom, the right
// one of two that are near, and no flicker. And the table of keys.
//   node scripts/check-edit-snap.mjs
import { readFileSync } from "node:fs";
import ts from "typescript";

const compile = (file) => ts.transpileModule(readFileSync(new URL(`../src/lib/edit/${file}`, import.meta.url), "utf8"), { compilerOptions: { module: "ESNext", target: "ES2022" } }).outputText;
const asModule = (js) => `data:text/javascript,${encodeURIComponent(js)}`;
const model = asModule(compile("model.ts"));
const M = await import(model);
const S = await import(asModule(compile("snap.ts").replaceAll('"./model"', JSON.stringify(model))));
const K = await import(asModule(compile("keys.ts")));

const fail = (why, more) => {
  console.error("FAILED:", why, JSON.stringify(more ?? null).slice(0, 2000));
  process.exit(1);
};
const near = (a, b, tol = 1e-9) => Math.abs(a - b) <= tol;
const V1 = { kind: "video", track: 0 };

// The distance is the same on the screen however far it's zoomed in.
for (const scale of [0.4, 3, 40, 400, 3000]) {
  const target = [{ t: 100, behind: 2 }];
  const at = (px) => S.snapTo([100 + px / scale], target, scale, null);
  if (!at(9.9).caught || !at(-9.9).caught) fail("9.9 px away and not caught", { scale });
  if (at(10.1).caught || at(-10.1).caught) fail("10.1 px away and caught", { scale });
  if (!near(100 + 7 / scale + at(7).d, 100)) fail("caught, but not on it", { scale });
  // Pulling away: it holds to 14 px, and pushing back it has to be 10 again.
  let held = null;
  let let_go = null;
  for (let px = 0; px < 30; px += 0.25) {
    held = S.snapTo([100 + px / scale], target, scale, held).caught;
    if (!held && let_go == null) let_go = px;
  }
  if (!near(let_go, 14.25, 0.26)) fail(`let go at ${let_go} px`, { scale });
}
// Two near each other: the same track wins over another one, the playhead too.
{
  const other = { t: 10, behind: 2, on: { kind: "video", track: 1 } };
  const own = { t: 10.05, behind: 2, on: V1 };
  // 100 px a second: 5 px between them. In the middle, the one on this track.
  const r = S.snapTo([10.025], [other, own], 100, null, V1);
  if (r.caught?.t !== 10.05) fail("another track won over this one", r);
  const p = S.snapTo([10.025], [other, { t: 10.05, behind: 1 }], 100, null, null);
  if (p.caught?.t !== 10.05) fail("another track won over the playhead", p);
  const b = S.snapTo([10.025], [{ t: 10, behind: 3 }, other], 100, null, null);
  if (b.caught?.t !== 10 || S.snapTo([10.025], [{ t: 10.05, behind: 3 }, other], 100, null, null).caught.t !== 10) fail("a beat won over a clip", b);
  // The nearest wins when they aren't close to a tie.
  if (S.snapTo([10.0], [{ t: 10.0, behind: 3 }, { ...own, t: 10.06 }], 100, null, V1).caught.t !== 10) fail("the far one won");
}
// A hand that trembles by 2 px between two targets doesn't switch.
{
  const two = [{ t: 10, behind: 2 }, { t: 10.12, behind: 2 }];
  let held = null;
  let switches = 0;
  for (let i = 0; i < 400; i++) {
    const was = held?.t;
    held = S.snapTo([10.06 + ((i % 2 ? 1 : -1) * 1) / 100], two, 100, held).caught;
    if (was != null && held?.t !== was) switches++;
  }
  if (switches) fail(`${switches} switches for a trembling hand`);
  // But a real move does go to the other one.
  for (let x = 10.06; x < 10.12; x += 0.005) held = S.snapTo([x], two, 100, held).caught;
  if (held.t !== 10.12) fail("stuck to the first one", held);
}
// Both ends catch: the end of a clip on the start of another, exactly.
{
  const clip = (start, len) => ({ id: M.newId(), path: "a.mp4", name: "a", start, inS: 0, outS: len, duration: 30, cropX: 0.5, cropY: 0.5, zoom: 1, look: M.PLAIN });
  const [a, b] = [clip(0, 4), clip(20, 5)];
  const e = { ...M.emptyEdit(), video: [M.newTrack([a, b])] };
  const goals = S.targetsOf(e, new Set([a.id]), 7, () => undefined);
  if (goals.some((g) => near(g.t, 4))) fail("it catches on itself", goals);
  const start = 16.03;
  const r = S.snapTo([start, start + 4], goals, 100, null, V1);
  if (r.caught?.edge !== 1 || start + 4 + r.d !== 20) fail("its end isn't on the start of the next", r);
  const m = M.move(e, new Set([a.id]), { dt: start + r.d, tracks: 0, held: a.id });
  if (M.gapsOf(m.video[0]).length !== 1 || M.endOf(m.video[0].items[0]) !== m.video[0].items[1].start) fail("a sliver between two that caught", m.video);
}

// ── keys ───────────────────────────────────────────────────────────────────
const ids = K.KEYS.map((r) => r.id);
if (new Set(ids).size !== ids.length) fail("an action is in the table twice");
const all = K.KEYS.flatMap((r) => r.keys);
if (K.keymap().size !== all.length) fail("a key does two things", all.filter((k, i) => all.indexOf(k) !== i));
const press = (key, code, m = "") => ({ key, code, ctrlKey: m.includes("c"), metaKey: m.includes("m"), shiftKey: m.includes("s"), altKey: m.includes("a") });
for (const [e, id] of [
  [press("k", "KeyK", "c"), "cut"],
  [press("K", "KeyK", "cs"), "cutAll"],
  [press("k", "KeyK"), "stop"],
  [press("K", "KeyK", "m"), "cut"],
  [press(" ", "Space"), "play"],
  [press("Delete", "Delete", "s"), "removeClose"],
  [press("Delete", "Delete"), "remove"],
  [press("\\", "Backslash"), "whole"],
  [press("≈", "KeyX", "a"), "unmark"],
  [press("+", "Equal", "s"), undefined],
  [press("+", "NumpadAdd"), "zoomIn"],
  [press("z", "KeyZ", "cs"), "redo"],
  [press("Shift", "ShiftLeft", "s"), undefined],
  [press("ArrowLeft", "ArrowLeft", "s"), "framesBack"],
]) if (K.keymap().get(K.chordOf(e)) !== id) fail(`${K.chordOf(e)} does ${K.keymap().get(K.chordOf(e))}, not ${id}`);
if (K.keyOf("cutAll", false) !== "Ctrl+Shift+K" || K.keyOf("cutAll", true) !== "⌘⇧K" || K.keyOf("whole", false) !== "\\" || K.keyOf("frameBack", false) !== "←") fail("printed wrong", [K.keyOf("cutAll", false), K.keyOf("cutAll", true)]);
const own = K.keymap({ cut: ["B"] });
if (own.get("B") !== "cut" || own.get("Ctrl+K")) fail("a changed key", [...own]);
console.log(`ok: catching, and ${ids.length} actions with ${all.length} keys`);
