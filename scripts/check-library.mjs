// What the library says about where a file came from: camera names, and which
// Google Photos copies have their original here. Deleting is decided on these.
//   node scripts/check-library.mjs
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import ts from "typescript";

const load = async (f) => {
  const src = readFileSync(new URL(`../src/lib/${f}`, import.meta.url), "utf8");
  const js = ts.transpileModule(src, { compilerOptions: { module: "ESNext", target: "ES2022" } }).outputText;
  return import(`data:text/javascript,${encodeURIComponent(js)}`);
};
const { cameraName } = await load("camera-names.ts");
const { googleFolder, googleSign, stemOf, stampOf, matchCopies, hasOriginal } = await load("google-copies.ts");

// ── names ──────────────────────────────────────────────────────────────────
for (const [make, model, want] of [
  ["samsung", "SM-S918B", "Galaxy S23 Ultra"],
  ["samsung", "Galaxy S23 Ultra", "Galaxy S23 Ultra"],
  ["samsung", "SM-S911B", "Galaxy S23"],
  ["samsung", "SM-G950F", "Galaxy S8"],
  ["samsung", "SM-Z999X", "Samsung SM-Z999X"],
  ["DJI", "FC7203", "DJI Mavic Mini"],
  ["DJI", "PP-101", "DJI Osmo Pocket 3"],
  ["DJI", "OsmoPocket3", "DJI Osmo Pocket 3"],
  ["DJI", "Osmo Pocket 3", "DJI Osmo Pocket 3"],
  ["DJI", "DJI Pocket 2", "DJI Pocket 2"],
  ["DJI", "FC9999", "DJI FC9999"],
  ["DJI", "", "DJI"],
  ["NIKON CORPORATION", "NIKON D5200", "Nikon D5200"],
  ["NIKON", "COOLPIX S3100", "Nikon Coolpix S3100"],
  ["Canon", "Canon EOS 700D", "Canon EOS 700D"],
  ["Apple", "iPhone 7", "iPhone 7"],
  ["OnePlus", "ONEPLUS A3003", "OnePlus 3"],
  ["EASTMAN KODAK COMPANY", "KODAK C663 ZOOM DIGITAL CAMERA", "Kodak C663 Zoom"],
  ["GoPro", "HERO8 Black", "GoPro Hero8 Black"],
  ["Sony Ericsson", "U1i", "Sony Ericsson Satio"],
  ["Sony Ericsson", "W810i", "Sony Ericsson W810i"],
  ["", "Pixel 8", "Pixel 8"],
  ["", "", ""],
]) assert.equal(cameraName(make, model), want, `${make} / ${model}`);

// ── what counts as a Google copy ───────────────────────────────────────────
assert.equal(googleFolder("P:\\Pics\\2020\\Takeout\\Shared by others\\a.jpg"), "Takeout");
assert.equal(googleFolder("/v/x/Google Photos/a.jpg"), "Google Photos");
assert.equal(googleFolder("P:\\Pics\\Takeout pizza\\a.jpg"), "");
assert.equal(googleFolder("P:\\Pics\\2020\\takeout"), "", "a file's own name is not a folder");
assert.equal(googleSign("P:\\a.jpg", new Set()), null);
assert.deepEqual(googleSign("P:\\a.jpg", new Set(["P:\\a.jpg"])), { note: true });

assert.deepEqual(stemOf("20210619_144556-01.jpeg"), { base: "20210619_144556", edited: true });
assert.deepEqual(stemOf("DSC02451-edited.JPG"), { base: "dsc02451", edited: true });
assert.deepEqual(stemOf("IMG_1(2).jpg"), { base: "img_1", edited: false });
assert.equal(stampOf("img_20161101_120241"), "20161101120241");
assert.equal(stampOf("20221013_210859_06"), "20221013210859");
assert.equal(stampOf("dsc_0022"), null);
assert.equal(stampOf("99992013991299"), null);

// ── the original of a copy ─────────────────────────────────────────────────
let n = 0;
const f = (path, size, shot) => {
  const name = path.split("/").pop();
  const ext = name.split(".").pop().toLowerCase();
  const kind = ["mp4", "mov"].includes(ext) ? "video" : ["nef", "dng"].includes(ext) ? "raw" : "image";
  return { path, name, ext, kind, size, shot: shot && { make: "samsung", model: "S23", taken: null, taken_ms: null, ...shot } };
};
const G = "P/2023/Takeout/";
const O = "P/2023/S23/";
/** The state for a Google copy against these other files. */
const see = (g, others) => {
  n++;
  const m = matchCopies([g, ...others], (x) => !!googleFolder(x.path), (x) => x.shot);
  assert.equal(m.size, 1);
  return m.get(g.path);
};
const is = (g, others, state, safe) => {
  const m = see(g, others);
  assert.equal(m.state, state, `${g.name}: ${JSON.stringify(m)}`);
  assert.equal(hasOriginal(m), safe, `${g.name} safe?`);
  return m;
};
const T = { taken: 1000, taken_ms: 120 };
is(f(G + "20231109_120734.heic", 10), [f(O + "20231109_120734.heic", 30)], "original", true);
is(f(G + "DSC_0022.jpg", 10, T), [f(O + "DSC_0022.jpg", 30, T)], "original", true);
is(f(G + "DSC_0022.jpg", 10), [f(O + "DSC_0022.jpg", 30)], "same-name", false);
is(f(G + "DSC_0022.jpg", 10, T), [f(O + "DSC_0022.jpg", 30, { taken: 2000 })], "none", false);
is(f(G + "DSC_0022.jpg", 10, T), [f(O + "DSC_0022.jpg", 30, { ...T, model: "D5200" })], "none", false);
// The other file is the smaller one: the Google copy may be the good one.
is(f(G + "20231109_120734.jpg", 50), [f(O + "20231109_120734.jpg", 30)], "original", false);
// …unless there is also a bigger one.
assert.equal(is(f(G + "20231109_120734.jpg", 50), [f(O + "20231109_120734.jpg", 30), f("P/k/20231109_120734.jpg", 90)], "original", true).original.file.size, 90);
// A photo is not a clip, and another Google copy is not an original.
is(f(G + "20231109_120734.jpg", 10), [f(O + "20231109_120734.mp4", 900)], "none", false);
assert.equal(matchCopies([f(G + "a_20231109_120734.jpg", 1), f("P/2024/Takeout/a_20231109_120734.jpg", 9)], (x) => !!googleFolder(x.path), () => undefined).get(G + "a_20231109_120734.jpg").state, "none");
// Edited versions, either way round, are not the same picture.
is(f(G + "20210619_144556-01.jpeg", 10, T), [f(O + "20210619_144556.jpg", 30, T)], "edited", false);
is(f(G + "20210619_144556.jpg", 10, T), [f(O + "20210619_144556~2.jpg", 30, T)], "edited", false);
is(f(G + "20210619_144556-edited.jpg", 10, T), [f(O + "20210619_144556-edited.jpg", 30, T)], "original", true);
// Bursts: same second, other shot.
is(f(G + "20231109_120734_01.jpg", 10, { taken: 1000 }), [f(O + "20231109_120734_02.jpg", 30, { taken: 1000 })], "same-second", false);
is(f(G + "A1.jpg", 10, T), [f(O + "B1.jpg", 30, { taken: 1000, taken_ms: 480 })], "none", false);
is(f(G + "A1.jpg", 10, T), [f(O + "B1.jpg", 30, T)], "original", true);
is(f(G + "IMG_20150621_182625.jpg", 10, { taken: 5 }), [f(O + "20150621-IMG_20150621_182625.jpg", 30, { taken: 5 })], "original", true);
// RAW + JPEG: the same type is shown first; a RAW alone still counts.
assert.equal(is(f(G + "DSC_1.jpg", 10, T), [f(O + "DSC_1.NEF", 90, T), f(O + "DSC_1.jpg", 30, T)], "original", true).original.file.ext, "jpg");
is(f(G + "DSC_1.jpg", 40, T), [f(O + "DSC_1.NEF", 30, T)], "original", true);
// No camera recorded: the second alone is no evidence for another name.
is(f(G + "x.jpg", 10, { model: "", taken: 7 }), [f(O + "y.jpg", 30, { model: "", taken: 7 })], "none", false);

// ── 20,000 files ───────────────────────────────────────────────────────────
const many = [];
for (let i = 0; i < 20000; i++) {
  const day = 20230101 + (i % 28);
  const name = `${day}_${String(100000 + (i % 40000)).padStart(6, "0")}.jpg`;
  many.push(f((i % 3 ? O : G) + (i % 3 ? "" : "z") + name, 10 + i, { taken: i >> 1, taken_ms: i % 1000 }));
}
const t = performance.now();
matchCopies(many, (x) => !!googleFolder(x.path), (x) => x.shot);
const ms = performance.now() - t;
assert.ok(ms < 1500, `matching 20,000 files took ${ms} ms`);
console.log(`ok: names, ${n} copy cases, 20,000 files matched in ${ms.toFixed(0)} ms`);

// ── several folders at once ────────────────────────────────────────────────
const { topmost, toggleFolder, folderRange, commonFolder, shownIn, liesElsewhere, deletedAs } = await load("folder-set.ts");
{
  // What "Delete rejected" takes: rejects in the open folders, videos apart.
  const f = (path, kind = "video", more = {}) => ({ path, kind, flag: "reject", ...more });
  const as = (x, open = ["E:\\Trip"], sub = false) => deletedAs(x, open, sub);
  assert.equal(as(f("E:\\Trip\\a.MP4")), "videos");
  assert.equal(as(f("E:\\Trip\\a.jpg", "image")), "photos");
  assert.equal(as(f("E:\\Trip\\a.NEF", "raw")), "photos");
  assert.equal(as(f("E:\\Trip\\a.MP4", "video", { flag: null })), null);
  assert.equal(as(f("E:\\Trip\\a.MP4", "video", { missing: true })), null, "gone already");
  const clip = f("E:\\FoxCull Clips\\2026-10-12 a 1.mp4", "video", { clip_of: "E:\\Trip\\a.MP4" });
  assert.equal(as(clip), null, "a clip that is only listed with its video is never deleted from there");
  assert.equal(as(clip, ["E:\\Trip"], true), null);
  assert.equal(as(clip, ["E:\\Trip", "e:/foxcull clips"]), "videos", "its own folder is open too");
  assert.equal(as(clip, ["E:\\"], true), "videos");
  assert.equal(as(clip, ["E:\\"], false), null);
  assert.equal(liesElsewhere({ path: "/v/x/Trip/a 1.mp4", clip_of: "/v/x/Trip/a.mp4" }, ["/v/x/Trip"], false), false, "moved beside its video");
}
const W = (s) => `P:\\Pics\\${s}`;
assert.deepEqual(toggleFolder([W("a")], W("b")), [W("a"), W("b")]);
assert.deepEqual(toggleFolder([W("a"), W("b")], W("A") + "\\"), [W("b")], "capitals and a last slash don't matter");
assert.deepEqual(toggleFolder([W("a")], W("a")), [W("a")], "the last folder stays open");
assert.deepEqual(topmost([W("2023\\S23"), W("2023"), W("2023 trip"), W("2023")]), [W("2023"), W("2023 trip")]);
const rows = [W("2022"), W("2023"), W("2023\\S23"), W("2023\\Takeout"), W("2024")];
assert.deepEqual(folderRange(rows, W("2023\\S23"), W("2023\\Takeout"), true), rows.slice(2, 4));
assert.deepEqual(folderRange(rows, W("2024"), W("2022"), true), [rows[0], rows[1], rows[4]], "upwards, children folded into their parent");
assert.deepEqual(folderRange(rows, W("2024"), W("2022"), false), rows, "without subfolders each one counts");
assert.deepEqual(folderRange(rows, W("gone"), W("2022"), true), [W("2022")]);
for (const [dirs, want] of [
  [[W("2023\\S23"), W("2023\\S24")], W("2023")],
  [[W("2023"), W("2023\\S24")], W("2023")],
  [[W("2023\\x"), W("2023 trip")], "P:\\Pics"],
  [["P:\\a", "P:\\b"], "P:\\"],
  [["P:\\", "P:\\b"], "P:\\"],
  [["P:/Pics/a", "P:\\Pics\\b"], "P:/Pics"],
  [["/Volumes/SD/a", "/Volumes/SD/b/c"], "/Volumes/SD"],
  [["/a", "/b"], "/"],
  [[W("a")], W("a")],
]) assert.equal(commonFolder(dirs), want, dirs.join(" + "));
assert.equal(shownIn([W("2023")], W("2023\\S23"), true), true);
assert.equal(shownIn([W("2023")], W("2023\\S23"), false), false);
assert.equal(shownIn([W("2023")], W("2023 trip"), true), false);
assert.equal(shownIn(["P:\\"], "P:\\x", true), true);
console.log("ok: several folders");

// ── your place when the list changes ───────────────────────────────────────
const { follow } = await load("place.ts");
const L = (s) => [...s].map((path) => ({ path }));
for (const [was, at, now, want, why] of [
  ["abcdef", 3, "abcdef", 3, "nothing changed"],
  ["abcdef", 3, "bdf", 1, "a filter goes on: the same photo"],
  ["bdf", 1, "abcdef", 3, "and off again"],
  ["abcdef", 3, "acef", 2, "deleted: the next one left, whatever went before it"],
  ["abcdef", 5, "abc", 2, "nothing after it: the last one"],
  ["abcdef", 3, "fedcba", 2, "another order: the same photo"],
  ["abc", 1, "xyz", -1, "another folder"],
  ["abc", 1, "", -1, "an empty list"],
  ["", 0, "abc", -1, "from an empty list"],
]) assert.equal(follow(L(was), at, (path) => now.indexOf(path)), want, why);
console.log("ok: your place");
