// Moments: grabbing a part in passing, its stars, which frames Skim shows, where
// a crop lies, Ctrl+Z after files were moved, and a few places in the interface
// that have to keep up with others.
//   node scripts/check-moments.mjs
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import ts from "typescript";

const load = async (f, stub = "") => {
  const src = readFileSync(new URL(`../src/lib/${f}`, import.meta.url), "utf8").replace(/^import .* from ".*";$/gm, "");
  const js = ts.transpileModule(stub + src, { compilerOptions: { module: "ESNext", target: "ES2022" } }).outputText;
  return import(`data:text/javascript,${encodeURIComponent(js)}`);
};
const { grab, shorten, rateSeg, rejectSeg, kept, toUse, allRejected, withFrames, emptyMarks, normalize, markIn, MIN_LEN } = await load("segments.ts");
const { nextSpeed, picturesPer, disposable, spread, Skimmer } = await load("skim.ts", "const api = { readFileRange: async () => new ArrayBuffer(0) }, paintFrame = () => {};");
const { canLetGo } = await load("second-screen.ts");
const { cropOf, middleOf, rectOf, hasRoom, CENTRE } = await load("crop-frame.ts");
const { followed, renamer, wayBack, filesOf, bareMoves } = await load("undo-follow.ts");
const near = (a, b, e = 1e-6) => assert.ok(Math.abs(a - b) <= e, `${a} is not ${b}`);
const at = (st) => st.segments.map((s) => `${+s.in_s.toFixed(2)}-${+s.out_s.toFixed(2)}`).join(" ");

// ── grabbing ───────────────────────────────────────────────────────────────
let st = emptyMarks();
const press = (t, len = 4, dur = 100) => {
  const r = grab(st, t, len, dur);
  st = r.state;
  return r;
};
press(10);
assert.equal(at(st), "8-12", "four seconds around it");
press(30);
assert.equal(at(st), "8-12 28-32");
assert.equal(st.last, 1);
press(11);
assert.equal(at(st), "8-13 28-32", "inside a part: that one gets longer");
assert.equal(st.last, 0);
press(14.5);
assert.equal(at(st), "8-16.5 28-32", "touching it: the same");
press(21);
assert.equal(at(st), "8-16.5 19-23 28-32", "a new one between them");
press(26);
assert.equal(at(st), "8-16.5 19-23 24-32", "it stops at nothing, or at its neighbour");
press(23.5);
assert.equal(at(st), "8-16.5 19-24 24-32", "never into the next one, and never two in one");
press(1);
assert.equal(at(st), "0-3 8-16.5 19-24 24-32", "clipped at the start");
press(99.5);
assert.equal(at(st).split(" ").pop(), "97.5-100", "and at the end");
assert.equal(grab(emptyMarks(), 0.02, 4, 0.04).changed, false, "a video too short for a part");
{
  // It has all of that already: a second more, the opposite of Shift+M.
  const at20 = (dur, next = []) => grab({ segments: [{ in_s: 0, out_s: 20 }, ...next], open: null, last: null }, 10, 4, dur);
  assert.equal(at(at20(100).state), "0-21");
  assert.equal(at(at20(20.4).state), "0-20.4", "no further than the video");
  assert.match(at20(20).note, /the video ends there/);
  assert.equal(at20(20).changed, false);
  assert.match(at20(100, [{ in_s: 20, out_s: 22 }]).note, /the next part begins there/);
  // The very first and the very last picture.
  const first = grab(emptyMarks(), 0, 4, 100).state;
  assert.equal(at(first), "0-2");
  assert.equal(at(grab(first, 0, 4, 100).state), "0-3");
  const last = grab(emptyMarks(), 100, 4, 100).state;
  assert.equal(at(last), "98-100");
  assert.equal(grab(last, 100, 4, 100).changed, false);
}
{
  // An in that waits for its out isn't swallowed by a part that covers it.
  const open = markIn(emptyMarks(), 10, 100).state;
  assert.equal(grab(open, 10.5, 4, 100).state.open, null);
  assert.equal(grab(open, 50, 4, 100).state.open, 10);
}
{
  const r = grab(emptyMarks(), 10.003, 4, 100, 25).state.segments[0];
  near((r.in_s * 25) % 1, 0, 1e-6);
  near((r.out_s * 25) % 1, 0, 1e-6);
}

// ── shorter, stars, reject ─────────────────────────────────────────────────
let one = grab(emptyMarks(), 10, 4, 100).state;
one = shorten(one, 0).state;
assert.equal(at(one), "8-11", "a second off its end");
one = shorten(shorten(one, 0).state, 0).state;
assert.equal(at(one), "8-9");
assert.equal(shorten(one, 0).changed, false, "a second is the shortest");
one = rateSeg(one, 0, 4).state;
assert.equal(one.segments[0].stars, 4);
assert.equal(rateSeg(one, 0, 4).state.segments[0].stars, undefined, "the same number again takes them off");
one = rejectSeg(one, 0).state;
assert.equal(kept(one.segments).length, 0);
assert.equal(one.segments.length, 1, "rejected isn't removed");
const again = grab(one, 8.5, 4, 100).state.segments[0];
assert.equal(again.reject, undefined, "grabbing it again keeps it after all");
assert.equal(again.stars, 4);
{
  const frame = { x: 0.3, y: 0.5, zoom: 1 };
  const [n] = normalize([{ in_s: 1, out_s: 3, stars: 2, frame }], 100);
  assert.deepEqual([n.stars, n.frame], [2, frame], "what a part has besides survives");
}
{
  // Nothing marked is the whole clip; everything rejected is nothing of it.
  const a = { in_s: 1, out_s: 3 };
  const no = { in_s: 5, out_s: 8, reject: true };
  assert.deepEqual([toUse(undefined), toUse([])], [null, null]);
  assert.deepEqual(toUse([a, no]), [a]);
  assert.deepEqual(toUse([no]), []);
  assert.deepEqual(toUse([a, no], no), [a, no], "a rejected part that was asked for itself");
  assert.deepEqual([[], [a], [a, no], [no], [no, no]].map(allRejected), [false, false, false, true, true]);
}
{
  // Frames placed after a step stay when that step is undone.
  const [left, right] = [{ x: 0.2, y: 0.5, zoom: 1 }, { x: 0.8, y: 0.5, zoom: 1 }];
  const present = [{ in_s: 10, out_s: 16, stars: 4, frame: left }, { in_s: 20, out_s: 24, frame: right }, { in_s: 40, out_s: 44 }];
  const before = [{ in_s: 10, out_s: 14 }, { in_s: 15, out_s: 23 }, { in_s: 30, out_s: 34, frame: left }, { in_s: 40, out_s: 44, frame: left }];
  assert.deepEqual(withFrames(before, present), [
    { in_s: 10, out_s: 14, frame: left },
    { in_s: 15, out_s: 23, frame: right }, // shares more with the second one
    { in_s: 30, out_s: 34, frame: left }, // removed since: as it was
    { in_s: 40, out_s: 44, frame: left },
  ]);
  assert.equal(before[0].frame, undefined, "the step itself isn't changed");
}
// Whatever is pressed, in any order: parts in order, apart, within the clip.
let seed = 7;
const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
for (let run = 0; run < 400; run++) {
  let s = emptyMarks();
  const dur = 2 + rnd() * 200;
  for (let i = 0; i < 40; i++) {
    const k = Math.floor(rnd() * Math.max(1, s.segments.length));
    const r = [() => grab(s, rnd() * dur, 1 + Math.floor(rnd() * 15), dur, 60), () => shorten(s, k), () => rateSeg(s, k, Math.floor(rnd() * 6)), () => rejectSeg(s, k), () => markIn(s, rnd() * dur, dur)][Math.floor(rnd() * 5)]();
    s = r.state;
    s.segments.forEach((x, j) => {
      assert.ok(x.in_s >= 0 && x.out_s <= dur + 1e-6 && x.out_s - x.in_s >= MIN_LEN - 1e-6, JSON.stringify(x));
      if (j) assert.ok(x.in_s >= s.segments[j - 1].out_s - 1e-6, "two parts lie over each other");
    });
  }
}

// ── skim ───────────────────────────────────────────────────────────────────
assert.deepEqual([nextSpeed(0, 2), nextSpeed(2, 2), nextSpeed(5, 2), nextSpeed(10, 2), nextSpeed(0, 5)], [2, 5, 10, 2, 5]);
assert.deepEqual([nextSpeed(10, 2, true), nextSpeed(5, 2, true), nextSpeed(2, 2, true)], [5, 2, 0]);
// Osmo 4K60: half a second a group, 15 frames of 30 needed, 78 a second can be decoded.
assert.equal(picturesPer(0.5, 15, 5, 78), 1 + Number(5 / 0.5 * (15 / 2 + 1) <= 78));
assert.equal(picturesPer(0.5, 15, 10, 78), 1);
// A phone in 1080p: enough for thirty pictures a second.
assert.equal(picturesPer(1, 60, 5, 310), 6);
assert.equal(picturesPer(1, 60, 5, 50), 1, "a slow machine: whole pictures only");
assert.deepEqual(spread([0, 1, 2, 3, 4, 5, 6, 7], 0, 8, 4), [0, 2, 4, 6]);
assert.deepEqual(spread([0], 0, 8, 1), [0]);
const nal = (...b) => new Uint8Array([0, 0, 0, b.length, ...b, 0, 0, 0, 0, 0]);
assert.equal(disposable("hvc1.2.4.L153", nal(0 << 1, 2, 9, 9)), true, "TRAIL_N");
assert.equal(disposable("hvc1.2.4.L153", nal(1 << 1, 1, 9, 9)), false, "TRAIL_R");
assert.equal(disposable("avc1.64", nal(0x01, 9, 9, 9)), true);
assert.equal(disposable("avc1.64", nal(0x61, 9, 9, 9)), false);
assert.equal(disposable("vp09", nal(0x01, 9, 9, 9)), false);

{
  // The decoder is asked for what worked when the clip was opened.
  const asked = [];
  Object.assign(globalThis, {
    requestAnimationFrame: () => 0,
    cancelAnimationFrame: () => {},
    VideoDecoder: class { configure(c) { asked.push(c.hardwareAcceleration); } close() {} async flush() {} },
  });
  const index = { codec: "hvc1", codedWidth: 1920, codedHeight: 1080, rotation: 0, durationS: 1, samples: [{ offset: 0, size: 4, cts: 0, isSync: true }], syncIdx: [0] };
  for (const hardware of [true, false]) new Skimmer("a.mp4", { ...index, hardware }, 5, 0, {}).close();
  assert.deepEqual(asked, ["prefer-hardware", "no-preference"]);
}
// Esc on the second screen ends what goes on in the player first, then full screen.
assert.deepEqual([null, {}, { picked: true }, { part: true }, { skim: 5 }, { skim: 0 }].map((s) => canLetGo(s && { picked: false, part: false, skim: 0, ...s })), [false, false, true, true, true, false]);

// ── the crop ───────────────────────────────────────────────────────────────
const wide = { w: 3840, h: 2160 };
for (const aspect of [9 / 16, 4 / 5, 1]) {
  for (const m of [CENTRE, { x: 0.4, y: 0.5, zoom: 1 }, { x: 0.5, y: 0.6, zoom: 2 }]) {
    const back = middleOf(cropOf(m, wide, aspect), wide, aspect);
    near(back.x, m.x);
    near(back.y, m.zoom === 1 ? 0.5 : m.y);
    const r = rectOf(cropOf(m, wide, aspect), wide, aspect);
    near((r.w * wide.w) / (r.h * wide.h), aspect);
    assert.ok(r.x >= -1e-9 && r.y >= -1e-9 && r.x + r.w <= 1 + 1e-9 && r.y + r.h <= 1 + 1e-9);
  }
}
assert.equal(cropOf({ x: 0, y: 0.5, zoom: 1 }, wide, 1).cropX, 0, "as far as it goes");
assert.equal(hasRoom({ w: 1080, h: 1920 }, 9 / 16), false);
assert.equal(hasRoom(wide, 9 / 16), true);

// ── undo after a move ──────────────────────────────────────────────────────
const moved = [{ from: "\\\\?\\E:\\Trip\\a.jpg", to: "\\\\?\\E:\\Best\\a (2).jpg" }];
const now = renamer(moved);
assert.equal(now("E:\\trip\\A.jpg"), "E:\\Best\\a (2).jpg");
assert.equal(now("E:\\Trip\\b.jpg"), "E:\\Trip\\b.jpg");
assert.equal(renamer([]), null);
const star = { kind: "marks", label: "x", before: [{ path: "E:\\Trip\\a.jpg", rating: 0 }], after: [{ path: "E:\\Trip\\a.jpg", rating: 4 }] };
assert.equal(followed(star, now).before[0].path, "E:\\Best\\a (2).jpg");
assert.equal(followed(star, now).after[0].rating, 4);
const other = { kind: "marks", label: "x", before: [{ path: "E:\\Trip\\b.jpg" }], after: [{ path: "E:\\Trip\\b.jpg" }] };
assert.equal(followed(other, now), other, "untouched steps stay the same object");
assert.deepEqual(followed({ kind: "develop", before: { "E:\\Trip\\a.jpg": 1 }, after: {} }, now).before, { "E:\\Best\\a (2).jpg": 1 });
assert.equal(followed({ kind: "cuts", path: "E:\\Trip\\a.jpg", before: {}, after: {} }, now).path, "E:\\Best\\a (2).jpg");
assert.equal(followed({ kind: "delete", stored: ["a"] }, now).stored[0], "a");
assert.deepEqual(
  wayBack([
    { from: "E:\\Trip\\a.jpg", to: "E:\\Best\\a (2).jpg" },
    { from: "E:\\b.jpg", to: "E:\\Best\\b.jpg" },
    { from: "E:\\Trip\\c.jpg", to: "E:\\Best\\c.jpg" },
  ]),
  [
    { dir: "E:\\Trip", paths: ["E:\\Best\\a (2).jpg", "E:\\Best\\c.jpg"], names: ["a.jpg", "c.jpg"] },
    { dir: "E:\\", paths: ["E:\\Best\\b.jpg"], names: ["b.jpg"] },
  ],
);
assert.equal(wayBack([{ from: "/a.jpg", to: "/b/a.jpg" }])[0].dir, "/");
assert.deepEqual(bareMoves(moved), [{ from: "E:\\Trip\\a.jpg", to: "E:\\Best\\a (2).jpg" }]);
{
  // Moved, moved on, and one by one taken back: a step always knows where its
  // files are now, and still where they came from.
  const first = { kind: "move", files: [{ from: "E:\\A\\x.jpg", to: "E:\\B\\x.jpg" }] };
  const on = followed(first, renamer([{ from: "E:\\B\\x.jpg", to: "E:\\C\\x (2).jpg" }]));
  assert.deepEqual(on.files, [{ from: "E:\\A\\x.jpg", to: "E:\\C\\x (2).jpg" }]);
  const back = followed(on, renamer([{ from: "E:\\C\\x (2).jpg", to: "E:\\B\\x.jpg" }]));
  assert.deepEqual(back.files, first.files);
  assert.deepEqual(filesOf(on), ["E:\\C\\x (2).jpg"]);
}
assert.deepEqual([filesOf(star), filesOf({ kind: "delete" }), filesOf(undefined)], [["E:\\Trip\\a.jpg"], [], []]);

// ── places that have to keep up ────────────────────────────────────────────
const read = (f) => readFileSync(new URL(`../src/${f}`, import.meta.url), "utf8");
{
  // Every filter that is put aside to show a hidden file comes back with it, and
  // "Clear filters" and the number on the button know all of them.
  const page = read("routes/+page.svelte");
  const [, kept] = page.match(/const s = \{ (type: settings\.s\.typeFilter,.*) \};/);
  const [, back] = page.match(/restore: \(\) => \{([\s\S]*?)\n {10}\},/);
  const names = [...kept.matchAll(/(?:^|, )(\w+): /g)].map((m) => m[1]);
  assert.ok(names.length >= 12, names.join());
  for (const n of names) assert.ok(back.includes(`s.${n}`), `"${n}" is put aside but never comes back`);
  const [, clear] = page.match(/function clearAllFilters\(\) \{([\s\S]*?)\n {2}\}/);
  const [, count] = page.match(/let activeFilterCount = \$derived\(([\s\S]*?)\n {2}\);/);
  for (const g of ["moments", "origins", "people"]) {
    assert.ok(clear.includes(`${g}.clear()`), g);
    assert.ok(count.includes(`${g}.active`), g);
    assert.ok(new RegExp(`${g}\\.`).test(kept), g);
  }
}
{
  // A job can be paused by its id, so a new kind of id has to be named there.
  const [, ids] = read("lib/components/ActivityBar.svelte").match(/const canPause = .*? (\/\^.*\$?\/)\.test\(j\.id\)/);
  const [, id] = read("lib/clip-export.svelte.ts").match(/const job = `(\w+-)\$/);
  const can = new RegExp(ids.slice(1, -1));
  for (const j of [`${id}1790000000000-1`, "move-1", "copy-2", "export-photos-3", "merge"]) assert.ok(can.test(j), `${j} can't be paused`);
  assert.ok(!can.test("strip:a.mp4"));
}
console.log("ok: moments, skim, crop and undo after a move");
