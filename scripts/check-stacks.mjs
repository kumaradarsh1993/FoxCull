// Which files are one photo (stacks), what a folded one shows, and which files an
// action means. Rejecting a stack rejects all of it, so these decide what goes.
//   node scripts/check-stacks.mjs
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import ts from "typescript";

const src = readFileSync(new URL("../src/lib/stacks.ts", import.meta.url), "utf8");
const js = ts.transpileModule(src, { compilerOptions: { module: "ESNext", target: "ES2022" } }).outputText;
const { unitsOf, findStacks, isBurst, coverOf, partlyRejected, expandTargets, theRest, twins, ownFiles, withVideos, toMove } = await import(`data:text/javascript,${encodeURIComponent(js)}`);

const kindOf = (e) => ({ nef: "raw", dng: "raw", arw: "raw", mp4: "video", mov: "video" })[e] ?? "image";
const file = (path) => {
  const name = path.split(/[\\/]/).pop();
  const ext = name.split(".").pop().toLowerCase();
  return { path, name, ext, kind: kindOf(ext) };
};
const shot = (ms, model = "S23", exact = true) => ({ make: "samsung", model, taken: Math.floor(ms / 1000), taken_ms: exact ? ms % 1000 : null });
/** files: path → time in ms (or nothing). Answers "a+b|c+d" by file name. */
const stacks = (files, { apart = [], model, exact } = {}) => {
  const list = Object.keys(files).map(file);
  const shots = new Map(Object.entries(files).filter(([, t]) => t != null).map(([p, t]) => [p, typeof t === "number" ? shot(t, model, exact) : t]));
  return findStacks(unitsOf(list, new Set(apart)), shots);
};
const say = (list) => list.map((s) => s.entries.map((e) => e.path.split("/").pop()).join("+")).join(" | ");
const none = (...paths) => Object.fromEntries(paths.map((p) => [p, null]));

// ── names ──────────────────────────────────────────────────────────────────
for (const [files, want, why] of [
  [none("D/a.JPG", "D/a.NEF"), "a.NEF+a.JPG", "RAW and JPEG, the RAW first"],
  [none("D/a.JPG", "E/a.NEF"), "", "not in another folder by name alone"],
  [none("D/a.jpg", "D/a.mp4"), "a.jpg+a.mp4", "a motion photo and its clip"],
  [none("D/DJI_0679.MP4", "D/DJI_0679_IG_reel_nv.mp4", "D/DJI_0680.MP4"), "DJI_0679.MP4+DJI_0679_IG_reel_nv.mp4", "an export with a name of its own"],
  [none("D/a.jpg", "D/a_crop.jpg", "D/a_edited.jpg"), "a.jpg+a_crop.jpg+a_edited.jpg", "crops and edits"],
  [none("D/DSC_1.NEF", "D/DSC_1 (2).jpg"), "DSC_1.NEF+DSC_1 (2).jpg", "an export beside a file of that name"],
  [none("D/v.mp4", "D/v_sub1.mp4", "D/v_sub2.mp4"), "v.mp4+v_sub1.mp4+v_sub2.mp4", "subclips"],
  [none("D/DJI_1.mp4", "D/DJI_1_mix.mp4", "D/DJI_1_mix2.mp4"), "", "a mix belongs to neither"],
  [none("D/IMG_1.jpg", "D/IMG_10.jpg", "D/IMG_100.jpg"), "", "a longer number is another photo"],
  [none("D/x_burst1.jpg", "D/x_burst2.jpg"), "x_burst1.jpg+x_burst2.jpg", "named as a burst"],
  [none("D/a_crop.jpg", "D/a_ig.jpg"), "a_crop.jpg+a_ig.jpg", "edits whose original is gone"],
]) assert.equal(say(stacks(files)), want, why);
assert.equal(stacks(none("D/a_crop.jpg", "D/a_ig.jpg"))[0].orphaned, true);

// Numbered exports of other programs are an album, not versions of one photo: X
// on such a stack would reject three hundred photos.
const album = (n, name, ...more) => none(...more, ...Array.from({ length: n }, (_, i) => `D/${name(i + 1)}`));
const none1 = (files, why) => assert.equal(say(stacks(files)), "", why);
none1(album(300, (i) => `Wedding-Export-${i}.jpg`), "an album exported by number");
none1(album(2, (i) => `Wedding-Export-${i}.jpg`), "two of them");
none1(album(40, (i) => `Wedding-Export-${i}-final.jpg`), "a word after the number");
none1(album(40, (i) => `Wedding export (${i}).jpg`), "numbers in brackets");
none1(album(5, (i) => `v_sub${i}.mp4`), "parts of a video that is gone: each is another moment");
none1(album(300, (i) => `Goa 2019 ${String(i).padStart(3, "0")}.jpg`, "D/Goa 2019.jpg"), "an album beside a photo with its name");
assert.equal(say(stacks(album(2, (i) => `Wedding-Export-${i}.jpg`, "D/Wedding-Export-1.nef"))), "Wedding-Export-1.nef+Wedding-Export-1.jpg", "each has its own RAW still");
assert.equal(stacks(album(3, (i) => `a_crop${i}.jpg`, "D/a.jpg"))[0].entries.length, 4, "three crops of a photo that is there");
assert.equal(stacks(album(30, (i) => `v_sub${i}.mp4`, "D/v.mp4"))[0].entries.length, 31, "all parts of a video that is there");
assert.equal(say(stacks(none("D/a.JPG", "D/a.NEF", "D/b.JPG", "D/b.NEF"), { apart: ["D/a.JPG", "D/a.NEF"] })), "b.NEF+b.JPG", "taken apart for good");

// ── RAW and JPEG in folders of their own ───────────────────────────────────
assert.equal(say(stacks({ "D/RAW/a.NEF": 5000, "D/a.JPG": 5400 })), "a.NEF+a.JPG", "RAW in a folder inside");
assert.equal(say(stacks({ "D/a.NEF": 5000, "D/Exports/a.jpg": 5000 })), "a.NEF+a.jpg", "exported into a folder inside");
assert.equal(say(stacks({ "D/a.NEF": 5000, "D/Exports/a.jpg": 9000000 })), "", "the counter came round again");
assert.equal(say(stacks({ "D/a.NEF": null, "D/Exports/a.jpg": null })), "", "times not known: wait");

// ── clips exported from a video ─────────────────────────────────────────────
{
  const list = ["T/DJI_1.MP4", "T/DJI_2.MP4"].map(file);
  const clip = (name, of) => ({ ...file(`FoxCull Clips/${name}`), clip_of: of });
  const all = [...list, clip("2026-10-12 DJI_1 1.mp4", "T/DJI_1.MP4"), clip("2026-10-12 DJI_1 2.mp4", "T/DJI_1.MP4"), clip("2026-10-12 DJI_9 1.mp4", "T/DJI_9.MP4")];
  const found = (files, apart = []) => say(findStacks(unitsOf(files, new Set(apart)), new Map()));
  assert.equal(found(all), "DJI_1.MP4+2026-10-12 DJI_1 1.mp4+2026-10-12 DJI_1 2.mp4", "with their video, in another folder");
  assert.equal(found(all.slice(2)), "", "in their own folder each is on its own");
  assert.equal(found(all, ["FoxCull Clips/2026-10-12 DJI_1 1.mp4"]), "DJI_1.MP4+2026-10-12 DJI_1 2.mp4", "taken out for good");
  assert.deepEqual(ownFiles(all).map((f) => f.name), ["DJI_1.MP4", "DJI_2.MP4", "2026-10-12 DJI_9 1.mp4"], "a video and its clips: the video");
  assert.equal(ownFiles(all.slice(2)).length, 3, "only the clips chosen: the clips");

  // The clips are the good seconds: whatever happens to the folded stack of the
  // video, to the video or to its marks, they stay as they are.
  const [video, second, one, two, lone] = all;
  const reject = (f) => ({ ...f, flag: "reject", rating: 0 });
  const plain = (f) => ({ ...f, flag: null, rating: 0 });
  const pile = { folded: true, items: [video, one, two] };
  const at = (p) => (pile.items.some((f) => f.path === p) ? pile : undefined);
  assert.deepEqual(expandTargets([video, second], at), [video, second], "X on a folded video: the video");
  assert.deepEqual(expandTargets([one], at), [video], "a clip chosen, then folded: what the tile stands for");
  assert.deepEqual(expandTargets([one], () => ({ ...pile, folded: false })), [one], "open: the clip alone");
  assert.equal(coverOf([reject(video), plain(one)], false).path, video.path, "a rejected video isn't stood for by its clip");
  assert.equal(partlyRejected([reject(video), plain(one), plain(two)]), null, "the video is rejected, not one of three");
  assert.equal(partlyRejected([plain(video), reject(one)]), null);
  assert.deepEqual(withVideos([one, two, lone]), [], "a filter hides the video: its clips are no stack");
  assert.deepEqual(withVideos([video, one]), [video, one]);
  const away = (f) => f.path.startsWith("FoxCull Clips/");
  assert.deepEqual(toMove([video, one, two], away), [video], "a move leaves the clips in their folder");
  assert.deepEqual(toMove([one], away), [one], "unless it is the clip that is moved");
  assert.deepEqual(toMove([video, one], () => false), [video, one], "in one folder, both chosen: both");
}

// ── bursts ─────────────────────────────────────────────────────────────────
const run = (n, gap, dir = "D", at = 1e6) => Object.fromEntries(Array.from({ length: n }, (_, i) => [`${dir}/p${String(i).padStart(3, "0")}x.jpg`, at + i * gap]));
const size = (files, o) => stacks(files, o).map((s) => s.entries.length).join();
assert.equal(size(run(98, 60)), "98", "a held button");
assert.equal(size(run(5, 200)), "5", "a DSLR at five a second");
assert.equal(size(run(3, 250)), "3", "a bracket");
assert.equal(size(run(9, 700)), "9", "three brackets");
assert.equal(size(run(2, 100)), "", "two quick presses");
assert.equal(size(run(200, 1000)), "", "a time-lapse, one a second");
assert.equal(size(run(200, 500)), "", "a time-lapse, two a second");
assert.equal(size(run(200, 80)), "", "longer than any phone's burst");
assert.equal(size(run(40, 700)), "", "pressing away");
assert.equal(size({ ...run(4, 100), ...run(4, 100, "D", 1e6 + 5000) }), "4", "same names again: only the last four are there");
assert.equal(size({ ...run(4, 100), ...run(4, 100, "E") }), "4,4", "each folder has its own");
assert.equal(size({ ...run(3, 0), "D/z.jpg": 5e6 }), "", "copies of one shot aren't frames");
const two = { "D/a.jpg": shot(1000), "D/b.jpg": shot(1100, "S24"), "D/c.jpg": shot(1200), "D/d.jpg": shot(1300, "S24") };
assert.equal(size(two), "", "two phones side by side");
assert.equal(size({ "D/a.jpg": 1000, "D/b.jpg": 1000, "D/c.jpg": 1000 }, { exact: false }), "3", "no milliseconds: three in one second");
assert.equal(size({ "D/a.jpg": 1000, "D/b.jpg": 2000, "D/c.jpg": 3000 }, { exact: false }), "", "no milliseconds: one a second");
assert.equal(size(none("D/IMG_20230101_120000_001.jpg", "D/IMG_20230101_120000_002.jpg", "D/IMG_20230101_120000_003.jpg")), "3", "by name until the times are read");
const pairs = { "D/a.NEF": 1000, "D/a.JPG": 1000, "D/b.NEF": 1200, "D/b.JPG": 1200, "D/c.NEF": 1400, "D/c.JPG": 1400, "D/c_crop.jpg": 1400 };
const [mixed, ...others] = stacks(pairs);
assert.equal(others.length, 0);
assert.deepEqual(mixed.kinds, ["Burst", "RAW+JPEG"]);
assert.equal(say([mixed]), "a.NEF+a.JPG+b.NEF+b.JPG+c.NEF+c.JPG+c_crop.jpg", "a burst in RAW and JPEG is one stack");
assert.equal(isBurst([0, 1], true), false);
assert.equal(say(stacks({ "D/DSC_0033.JPG": 4710, "D/DSC_0034.JPG": 4990, "D/DSC_0035.JPG": 4260 })), "DSC_0033.JPG+DSC_0034.JPG+DSC_0035.JPG", "a camera whose milliseconds run round");
assert.equal(say(stacks({ "D/x.jpg": 4000, "D/x(1).jpg": 4100, "D/x(2).jpg": 4200 })), "x.jpg+x(1).jpg+x(2).jpg", "in the order they were taken");
assert.equal(say(stacks({ "D/DSC_1.JPG": 100, "D/DSC_2.JPG": 300, "D/DSC_3.JPG": 500, "D/DSC_4.JPG": 700 }, { apart: ["D/DSC_1.JPG", "D/DSC_2.JPG"] })), "", "a burst taken apart");
assert.equal(say(stacks({ "D/RAW/a.NEF": 5000, "D/a.JPG": 5400 }, { apart: ["D/a.JPG", "D/RAW/a.NEF"] })), "", "a pair in two folders taken apart");

// ── what a folded stack shows ──────────────────────────────────────────────
const m = (path, flag = null, rating = 0) => ({ path, kind: file(path).kind, flag, rating });
assert.equal(coverOf([m("a.NEF"), m("a.JPG")], false).path, "a.NEF");
assert.equal(coverOf([m("a.NEF", "reject"), m("a.JPG")], false).path, "a.JPG", "the kept file");
assert.equal(coverOf([m("a.NEF", "reject"), m("a.JPG", "reject")], false).path, "a.NEF", "all rejected: as before");
assert.equal(coverOf([m("1.jpg"), m("2.jpg", null, 4), m("3.jpg", "pick"), m("4.jpg", "reject", 5)], true).path, "3.jpg");
assert.equal(coverOf([m("1.jpg"), m("2.jpg", null, 4)], true).path, "2.jpg", "the most stars in a burst");
assert.equal(coverOf([m("a.NEF"), m("a_crop.jpg", null, 4)], false).path, "a.NEF", "stars don't move an original down");
assert.equal(partlyRejected([m("a.NEF"), m("a.JPG")]), null);
assert.equal(partlyRejected([m("a.NEF", "reject"), m("a.JPG", "reject")]), null);
assert.equal(partlyRejected([m("a.NEF", "reject"), m("a.JPG")]).short, "RAW");
assert.equal(partlyRejected([m("a.NEF"), m("a.JPG", "reject")]).short, "JPEG");
assert.equal(partlyRejected([m("1.jpg", "reject"), m("2.jpg", "reject"), m("3.jpg")]).short, "2");
assert.equal(partlyRejected([m("a.NEF", "reject"), m("b.NEF"), m("a.JPG")]).short, "1", "one RAW of two");

// ── what an action means ───────────────────────────────────────────────────
const S = { folded: true, items: [m("a.NEF"), m("a.JPG")] };
const T = { folded: false, items: [m("1.jpg"), m("2.jpg")] };
const of = (p) => (p.startsWith("a.") ? S : /^\d/.test(p) ? T : undefined);
const names = (l) => l.map((x) => x.path).join();
assert.equal(names(expandTargets([m("a.NEF")], of)), "a.NEF,a.JPG", "folded: all of it");
assert.equal(names(expandTargets([m("1.jpg")], of)), "1.jpg", "open: this file");
assert.equal(names(expandTargets([m("z.jpg"), m("a.NEF"), m("1.jpg"), m("a.JPG")], of)), "z.jpg,a.NEF,a.JPG,1.jpg", "none twice");
assert.equal(names(expandTargets([], of)), "");
assert.deepEqual(theRest(mixed, "D/b.JPG"), ["D/a.NEF", "D/a.JPG", "D/c.NEF", "D/c.JPG", "D/c_crop.jpg"], "a frame is kept with its RAW");
assert.deepEqual(theRest(stacks(none("D/a.JPG", "D/a.NEF"))[0], "D/a.JPG"), ["D/a.NEF"]);
assert.deepEqual(theRest(mixed, "D/other.jpg"), []);
const pair = stacks(none("D/a.JPG", "D/a.NEF"))[0];
assert.deepEqual(twins(pair, [m("D/a.NEF"), m("D/a.JPG")]), ["D/a.JPG"], "one photo is exported once, from the RAW");
assert.deepEqual(twins(pair, [m("D/a.NEF", "reject"), m("D/a.JPG")]), ["D/a.NEF"], "unless only the JPEG is kept");
assert.deepEqual(twins(pair, [m("D/a.NEF", "reject"), m("D/a.JPG", "reject")]), ["D/a.JPG"]);
assert.deepEqual(twins(pair, [m("D/a.JPG")]), [], "a filter hides the RAW: the JPEG is exported");
assert.deepEqual(twins(pair, [m("D/a.NEF", "reject")]), [], "or the JPEG: the RAW is");
assert.deepEqual(twins(mixed, mixed.entries.map((e) => m(e.path))), ["D/a.JPG", "D/b.JPG", "D/c.JPG"], "each frame of a burst, crops stay");

// ── speed ──────────────────────────────────────────────────────────────────
const big = {};
for (let i = 0; i < 10000; i++) for (const e of ["NEF", "JPG"]) big[`D/${i >> 10}/DSC_${String(i).padStart(5, "0")}.${e}`] = 1e9 + i * (i % 50 < 6 ? 200 : 4000);
const list = Object.keys(big).map(file);
const shots = new Map(Object.entries(big).map(([p, t]) => [p, shot(t)]));
const t0 = performance.now();
const units = unitsOf(list, new Set());
const t1 = performance.now();
const all = findStacks(units, shots);
const t2 = performance.now();
assert.ok(t2 - t0 < 1500, `20,000 files took ${t2 - t0} ms`);
console.log(`ok: stacks; 20,000 files: names ${(t1 - t0).toFixed(0)} ms, times ${(t2 - t1).toFixed(0)} ms, ${all.length} stacks`);
