// The file a film is kept in, its name, and what an edit becomes when it is
// exported. The rules of the timeline itself: check-edit-tracks.mjs.
//   node scripts/check-edit-model.mjs
import { readFileSync } from "node:fs";
import ts from "typescript";

const compile = (file) => ts.transpileModule(readFileSync(new URL(`../src/lib/edit/${file}`, import.meta.url), "utf8"), { compilerOptions: { module: "ESNext", target: "ES2022" } }).outputText;
const asModule = (js) => `data:text/javascript,${encodeURIComponent(js)}`;
const model = asModule(compile("model.ts"));
const M = await import(model);
const F = await import(asModule(compile("film-file.ts").replaceAll('"./model"', JSON.stringify(model))));
const X = await import(asModule(compile("export.ts").replaceAll('"./model"', JSON.stringify(model))));

const rnd = (a, b) => a + Math.random() * (b - a);
const int = (n) => Math.floor(Math.random() * n);
const pick = (a) => a[int(a.length)];
const near = (a, b, tol = 2e-6) => Math.abs(a - b) <= tol;
const fail = (why, more) => {
  console.error("FAILED:", why, "\n", JSON.stringify(more, null, 1)?.slice(0, 4000));
  process.exit(1);
};

const FILES = [
  ["a.mp4", 30.09, true],
  ["b.mp4", 36.58, true],
  ["drone.mp4", 19, false],
];
const LOOK = { preset: "teal", amount: 0.8, adj: { ...M.NEUTRAL, contrast: 1.1, splitTone: 0.6 } };
const base = (path, inS, outS, duration) => ({ id: M.newId(), path, name: path, start: 0, inS, outS, duration });
const take = (path, inS, outS, more = {}) => {
  const [, duration, loud] = FILES.find((f) => f[0] === path);
  const b = base(path, inS, outS, duration);
  return { clip: { ...b, cropX: 0.5, cropY: 0.5, zoom: 1, look: M.PLAIN, ...more }, sound: loud ? { ...b, id: M.newId(), volume: 1, fadeIn: 0, fadeOut: 0 } : null };
};
const still = (more = {}) => ({ clip: { ...base("p.jpg", M.STILL_FILE / 2, M.STILL_FILE / 2 + M.STILL_S, M.STILL_FILE), cropX: 0.5, cropY: 0.5, zoom: 1, look: M.PLAIN, still: true, ...more }, sound: null });
const song = (at, len = 180) => ({ kind: "audio", track: 1, item: { ...base("s.mp3", 0, len, 180), start: at, volume: 0.8, fadeIn: 0, fadeOut: 1 } });
const anyTake = () => {
  if (Math.random() < 0.15) return still(Math.random() < 0.5 ? { drift: true } : {});
  const [path, duration] = pick(FILES);
  const inS = rnd(0, duration * 0.7);
  return take(path, inS, Math.min(duration, inS + rnd(0.2, 8)), Math.random() < 0.3 ? { cropX: 0.31234, zoom: 1.4321, look: LOOK } : {});
};
/** A film with a bit of everything. */
const anyFilm = () => {
  let e = M.emptyEdit(pick(["original", "portrait", "wide"]));
  for (let k = 1 + int(6); k > 0; k--) e = M.putDown(e, M.inARow([anyTake(), ...(Math.random() < 0.4 ? [anyTake()] : [])], rnd(0, 30), int(e.video.length + 1)), Math.random() < 0.3);
  if (Math.random() < 0.4) e = M.putDown(e, [song(rnd(0, 10), rnd(5, 180))]);
  if (Math.random() < 0.4) e = M.patchTrack(e, pick([...e.video, ...e.audio]).id, pick([{ off: true }, { gain: 0.4 }]));
  if (Math.random() < 0.3) e = M.setMark(M.setMark(e, "in", 1.25), "out", 4.5);
  if (Math.random() < 0.3) {
    const s = pick(M.soundsOf(e).concat(M.clipsOf(e)));
    e = M.move(e, new Set([s.id]), { dt: rnd(0, 0.3), tracks: 0, held: s.id });
  }
  return e;
};

// ── the file ───────────────────────────────────────────────────────────────
// A film written and read again is the same film, to the millionth, and stays
// small.
const flat = (e) => {
  const groups = new Map();
  const g = (l) => l && (groups.has(l) || groups.set(l, groups.size), groups.get(l));
  const one = (c) => [c.id, c.path, c.name, c.start, c.inS, c.outS, g(c.link), c.cropX, c.zoom, c.volume, c.fadeIn, c.fadeOut, c.apart, !!c.still, !!c.drift, c.look && !M.isPlain(c.look) ? c.look : 0].map((x) => (typeof x === "number" ? x.toFixed(6) : x));
  return JSON.stringify([e.video, e.audio].map((ts) => ts.map((t) => [!!t.off, t.gain ?? 1, t.items.map(one)])).concat([[e.shape, e.markIn, e.markOut]]));
};
const probed = { duration: 30.09, width: 3840, height: 2160, fps: 59.94, codec: "hevc", camera: null, captured: null, hdr: true, audio: true };
let biggest = 0;
const films = 1500;
for (let n = 0; n < films; n++) {
  const e = anyFilm();
  const doc = { ...F.newFilm(e), name: "x", view: { t: 1.25, sel: M.clipsOf(e).slice(0, 2).map((c) => c.id), zoom: 40, scroll: 12 }, files: { "a.mp4": { size: 5e9, mtime: 1.7e9, probe: probed } } };
  const text = F.pack(doc);
  const back = F.unpack(JSON.parse(text));
  if (!back) fail("a film can't be opened again", text);
  if (flat(back.edit) !== flat(e)) fail("the file holds another film", { was: flat(e), now: flat(back.edit) });
  if (JSON.stringify(back.view) !== JSON.stringify(doc.view)) fail("the file lost where you were", back.view);
  if (M.clipsOf(e).some((c) => c.path === "a.mp4") && back.files["a.mp4"].probe?.fps !== 59.94) fail("the file lost what is known about a clip", back.files);
  if (JSON.parse(text).head.clips !== M.clipsOf(e).length) fail("the list would count other clips", text);
  if (F.pack({ ...back, edit: back.edit }) !== F.pack(F.unpack(JSON.parse(F.pack(back))))) fail("writing twice isn't the same", text);
  biggest = Math.max(biggest, text.length);
  const moved = F.repath(e, [["a.mp4", "Y:\\new\\a2.mp4"]], (a, b) => a === b);
  if (JSON.stringify(moved).includes('"a.mp4"')) fail("a moved file is still asked for where it was", moved);
}
// Sixty clips from thirty files, half of them reframed, with real-life paths.
{
  const takes = Array.from({ length: 60 }, (_, i) => {
    const t = take("a.mp4", 1.23456, 7.98765, i % 2 ? { cropX: 0.31234, zoom: 1.4321, look: LOOK } : {});
    const path = `P:\\Photos and videos\\2025\\Pocket\\Trip to the hills\\DJI_20250412101${i >> 1}_0001_D.MP4`;
    for (const x of [t.clip, t.sound]) Object.assign(x, { path, name: path.split("\\").pop(), duration: 45.678 });
    return t;
  });
  const size = F.pack(F.newFilm(M.putDown(M.emptyEdit(), M.inARow(takes, 0, 0)))).length;
  if (size > 22_000) fail(`sixty clips take ${size} bytes`);
  console.log(`sixty clips: ${(size / 1024).toFixed(1)} KB`);
}
// A film from before tracks: the clips on V1 with their sounds on A1, covers on
// V2, songs on A2; one known to have no sound gets none.
{
  const old = {
    v: 3, id: "abc", name: "Hills", named: true, created: 1, edited: 2, shape: "portrait", sound: 0.5, looks: [LOOK],
    files: [{ p: "Y:\\a.mp4", n: "a.mp4", d: 30, i: { width: 1920, height: 1080, fps: 30, audio: true } }, { p: "Y:\\drone.mp4", n: "drone.mp4", d: 19, i: { width: 1920, height: 1080, fps: 30, audio: false } }, { p: "Y:\\s.mp3", n: "s", d: 180 }],
    clips: [{ i: "c1", f: 0, a: 1, b: 5 }, { i: "c2", f: 1, a: 0, b: 6, l: 0, x: 0.2 }],
    covers: [{ i: "k1", f: 0, a: 10, b: 12, v: 0, on: "c2", at: 1 }],
    songs: [{ i: "s1", f: 2, at: 0.5, a: 20, b: 60, v: 0.7 }],
    view: { t: 3, sel: ["c2"], zoom: null, scroll: 0 },
  };
  const f = F.unpack(old);
  const [v1, v2] = f.edit.video.map((t) => t.items);
  const [a1, a2] = f.edit.audio.map((t) => t.items);
  const ok = f.name === "Hills" && f.named && v1.length === 2 && v1[1].start === 4 && v1[1].cropX === 0.2 && v1[1].look.preset === "teal" && v2.length === 1 && v2[0].start === 5 && !("anchor" in v2[0]) && a1.length === 1 && a1[0].link === v1[0].link && !v1[1].link && a2.length === 1 && a2[0].start === 0.5 && a2[0].inS === 20 && f.edit.audio[0].gain === 0.5 && f.view.sel[0] === "c2" && M.filmLength(f.edit) === 10;
  if (!ok) fail("a film from before tracks opens as another one", f);
}
// Names come from a folder that says something, else from the day.
for (const [path, when, taken, want] of [
  ["Y:\\DCIM\\Goa 2025\\a.mp4", null, [], "Goa 2025"],
  ["Y:/Goa 2025/100MEDIA/DJI_0001/a.mp4", null, ["goa 2025"], "Goa 2025 2"],
  ["Y:\\DCIM\\100MEDIA\\a.mp4", new Date(2025, 11, 12, 9).getTime() / 1000, [], "12 December 2025"],
  ["/Volumes/SSD/a.mp4", null, [], "SSD"],
  ["a.mp4", null, ["New film"], "New film 2"],
]) if (F.filmName(path, when, taken) !== want) fail(`the film of ${path} is called ${F.filmName(path, when, taken)}, not ${want}`);
if (F.unpack({ v: 5, files: [], video: [] }) || F.unpack(null) || F.unpack({ v: 4 }) || F.unpack({ v: 3 })) fail("something that isn't a film opened as one");

// ── the export ─────────────────────────────────────────────────────────────
const video = (width, height, fps, more = {}) => ({ width, height, fps, duration: 30, codec: "h264", hdr: false, audio: true, ...more });
const probes = { "a.mp4": video(1920, 1080, 29.97), "b.mp4": video(1920, 1080, 29.97), "drone.mp4": video(1920, 1080, 29.97, { audio: false }), "p.jpg": { width: 3840, height: 2880, fps: 0, duration: M.STILL_FILE, codec: null, hdr: false, audio: false } };
const best = { purpose: "best", size: 0, fps: 0, quality: "best", keepHdr: X.PURPOSES.best.hdr, encoder: "auto" };
const film = (takes, shape = "original") => M.putDown(M.emptyEdit(shape), M.inARow(takes, 0, 0));
const asks = (e, c = best, k = probes) => {
  const p = X.plan(e, k, c);
  return { p, r: X.request(e, p, c, "x", null) };
};
const total = (r) => r.clips.reduce((t, c) => t + c.out_s - c.in_s, 0);

// What can still be copied out without re-encoding.
for (const [what, e, k = probes] of [
  ["one trimmed clip", film([take("a.mp4", 2, 9)])],
  ["two that match, end to end", film([take("a.mp4", 2, 9), take("b.mp4", 0, 4)])],
  ["silent ones", film([take("drone.mp4", 2, 9), take("drone.mp4", 0, 1)])],
  ["on different tracks", M.putDown(film([take("a.mp4", 0, 6)]), M.inARow([take("b.mp4", 0, 4)], 6, 1))],
  // Pulling in the start leaves nothing before it: that isn't black in the film.
  ["one clip trimmed at both ends by hand", (() => {
    const e = film([take("a.mp4", 0, 12)]);
    const id = M.clipsOf(e)[0].id;
    return M.wholeFilm(M.trim(M.trim(e, id, "in", 3).edit, id, "out", -4).edit);
  })()],
  ["a clip on V2 only, from the start", M.putDown(M.emptyEdit("original"), M.inARow([take("b.mp4", 0, 4)], 0, 1))],
]) {
  const { p, r } = asks(e, best, k);
  if (p.reasons.length || r.sounds || r.normalize || r.output_w || r.fps) fail(`${what}: should be an exact copy`, { p, r });
  if (!near(total(r), M.filmLength(e))) fail(`${what}: the copy has another length`, r);
}
// A copy starts at a full frame. Far off, the film is cut exactly instead, unless
// the owner wants the copy.
{
  const e = film([take("a.mp4", 2, 9)]);
  const why = (c, early) => X.plan(e, probes, c, early).reasons.length;
  if (why(best, 0.3) || !why(best, 0.6) || !why({ ...best, cuts: "exact" }, 0.3) || why({ ...best, cuts: "copy" }, 4)) fail("cuts: copied or not the wrong way round", X.plan(e, probes, best, 0.6));
  if (X.plan(e, probes, best, 0).choice || !X.plan(e, probes, best, 0.3).choice || X.plan(M.patch(e, "all", { look: LOOK }), probes, best, 3).choice) fail("cuts: a choice where there is none", 0);
  if (X.cutsOf(film([take("a.mp4", 2, 9), take("b.mp4", 0, 4)])).length !== 1) fail("cuts: a clip from its start needs none", 0);
}
// Another codec is nothing to mark on the clip, but it can't be copied.
if (X.difference({ ...probes["a.mp4"], codec: "hevc" }, probes["b.mp4"])) fail("a codec is marked as a difference", 0);
// And what can't, with the reason it gives.
const drag = (e, id, dt) => M.move(e, new Set([id]), { dt, tracks: 0, held: id });
{
  const two = film([take("a.mp4", 2, 9), take("b.mp4", 0, 4)]);
  const c = M.clipsOf(two);
  for (const [why, e, k = probes] of [
    ["the gap", drag(M.unlink(two, new Set([c[1].id])), c[1].id, 2)],
    ["the added sound", M.putDown(two, [song(0, 20)])],
    ["changes to the sound", M.patchTrack(two, two.audio[0].id, { gain: 0.5 })],
    ["changes to the sound", M.remove(two, new Set([M.soundsOf(two)[0].id]))],
    ["the look", M.patch(two, new Set([c[1].id]), { look: LOOK })],
    ["the photos", film([take("a.mp4", 2, 9), still()])],
    ["clips that differ", film([take("a.mp4", 2, 9), take("drone.mp4", 0, 3)])],
    ["clips that differ", two, { ...probes, "b.mp4": video(3840, 2160, 29.97) }],
    ["clips that differ", two, { ...probes, "b.mp4": video(1920, 1080, 59.94) }],
  ]) {
    const { p, r } = asks(e, best, k);
    if (!p.reasons.includes(why) || !r.normalize || !r.sounds) fail(`re-encoded because of "${p.reasons}", not of "${why}"`, { p, r });
  }
}
// A gap is black, as long as it is, at the front too; closing it takes it out.
{
  let e = M.putDown(M.emptyEdit("original"), M.inARow([take("a.mp4", 0, 4)], 2, 0));
  e = M.putDown(e, M.inARow([take("b.mp4", 1, 4)], 9, 1));
  const { p, r } = asks(e);
  if (p.gaps?.n !== 2 || !near(p.gaps.seconds, 5) || !near(p.seconds, 12)) fail("the gaps are counted wrong", p);
  if (r.clips.map((c) => !!c.gap).join() !== "true,false,true,false" || !near(total(r), 12) || r.clips.some((c) => c.gap && c.path)) fail("the gaps don't reach the export", r);
  const shut = asks(M.closeBlack(e).edit);
  if (shut.p.gaps || !near(shut.p.seconds, 7) || shut.p.reasons.length) fail("closed gaps are still there", shut);
}
// HDR: "Full quality" keeps it when it has to be encoded again (a cut between full
// frames is enough for that), and where it can't, the sheet says why beforehand.
{
  const hdr = (more = {}) => video(3840, 2160, 59.94, { hdr: true, pq: false, codec: "hevc", ...more });
  const k = { ...probes, "a.mp4": hdr(), "b.mp4": hdr() };
  const two = film([take("a.mp4", 2, 9), take("b.mp4", 0, 4)]);
  const cut = X.plan(two, k, best, 0.6);
  if (!cut.reasons.length || !cut.keepsHdr || cut.hdrLost || !X.request(two, cut, best, "x", null).keep_hdr) fail("a trimmed HDR film at full quality turns normal", cut);
  if (X.plan(two, k, best, 0).keepsHdr || X.request(two, X.plan(two, k, best, 0), best, "x", null).keep_hdr) fail("a copy is encoded for HDR", 0);
  const small = X.plan(two, k, { ...best, purpose: "instagram", keepHdr: !!X.PURPOSES.instagram.hdr }, 0);
  if (small.keepsHdr || !small.reasons.includes("the HDR colours")) fail("Instagram gets HDR without being asked", small);
  for (const [why, e, m = k] of [
    ["photos", film([take("a.mp4", 2, 9), still()])],
    ["some of the clips", two, { ...k, "b.mp4": video(3840, 2160, 59.94) }],
    ["two kinds", two, { ...k, "b.mp4": hdr({ pq: true }) }],
    ["a look", M.patch(two, "all", { look: LOOK })],
  ]) {
    const p = X.plan(e, m, best, 0.6);
    if (!p.hdrLost?.includes(why) || p.keepsHdr || X.request(e, p, best, "x", null).keep_hdr) fail(`HDR can't be kept because of ${why}, and nobody says so`, p);
  }
}
// An export that starts in the middle of a song's fade goes on from there.
{
  const e = M.setMark(M.patchSound(M.putDown(film([take("a.mp4", 0, 12)]), [song(1, 9)]), new Set(["none"]), {}), "in", 2);
  const id = M.soundsOf(e).find((s) => s.path === "s.mp3").id;
  const { r } = asks(M.markedPart(M.patchSound(e, new Set([id]), { fadeIn: 4, fadeOut: 0 })));
  const s = r.sounds.find((x) => x.path === "s.mp3");
  if (!near(s.fade_in_s, 4) || !near(s.faded_s, 1) || !near(s.at_s, 0)) fail("the fade begins anew in the export", s);
}
// The size and speed most of the film has.
{
  const k = { ...probes, "a.mp4": video(3840, 2160, 59.94), "b.mp4": video(1920, 1080, 29.97) };
  const mostly = asks(film([take("a.mp4", 0, 3), take("b.mp4", 0, 10)]), best, k);
  if (mostly.p.w !== 1920 || mostly.p.h !== 1080 || mostly.p.fps !== 30 || !mostly.p.mixed || mostly.r.output_w !== 1920) fail("not the size most of it has", mostly.p);
  const other = asks(film([take("a.mp4", 0, 12), take("b.mp4", 0, 10)]), best, k);
  if (other.p.w !== 3840 || other.p.fps !== 60) fail("not the size most of it has", other.p);
  // What nobody sees doesn't count.
  const under = asks(M.putDown(film([take("a.mp4", 0, 12)]), M.inARow([take("b.mp4", 0, 12)], 0, 1)), best, k);
  if (under.p.w !== 1920 || under.p.reasons.join() !== "changes to the sound") fail("a clip that is covered decided the size", under.p);
}
// Photos: re-encoded, at the size and rate of the video beside them, silent, and
// a split one zooms on from where it was.
{
  let e = film([take("a.mp4", 1, 5), still({ drift: true })]);
  const { p } = asks(e);
  if (p.w !== 1920 || p.h !== 1080 || p.fps !== 30) fail("a photo changed the film's size or rate", p);
  if (M.voices(e).some((s) => s.path === "p.jpg")) fail("a photo makes a sound", e);
  e = M.cutAt(e, 5.5, M.allAt(e, 5.5));
  // A look on the second half keeps the two apart.
  e = M.patch(e, new Set([M.clipsOf(e)[2].id]), { zoom: 1.5 });
  const { r } = asks(e);
  const c = M.clipsOf(e);
  if (r.clips.length !== 3 || r.clips[0].photo || !r.clips[1].photo || !r.clips[2].photo) fail("the photos don't reach the export", r.clips);
  const zoom = (x, t) => Math.max(1, 1 + x.photo.zoom_per_s * (x.photo.zoom_from_s + t));
  if (!near(zoom(r.clips[1], 1.5), zoom(r.clips[2], 0), 1e-9)) fail("a split photo jumps", r.clips);
  for (const i of [1, 2]) for (const t of [0, 0.7]) if (!near(M.driftAt(c[i], c[i].inS + t), zoom(r.clips[i], t), 1e-9)) fail("the export zooms another way than the window", r.clips[i]);
  const only = asks(film([still()]));
  if (only.p.fps !== 30 || only.p.w !== 3840 || only.p.ext !== "mp4") fail("a film of photos only", only.p);
}
// Any film: on whole frames, as long as the film to half a frame, sounds inside.
for (let n = 0; n < 1500; n++) {
  const e = anyFilm();
  if (!M.pictures(e).some((p) => p.clip)) continue;
  const { p, r } = asks(e);
  if (!p.reasons.length) continue;
  if (!near(total(r), p.seconds, 0.5 / p.fps + 1e-5)) fail("the export has another length", { p, r, t: total(r) });
  let at = 0;
  for (const c of r.clips) {
    const frames = (c.out_s - c.in_s) * p.fps;
    if (!near(frames, Math.round(frames), 1e-4) || frames < 0.9) fail("a piece isn't whole frames", c);
    const seen = M.seenAt(e, at + 0.5 / p.fps);
    if ((seen?.path ?? "") !== c.path) fail("another clip than on the timeline", { at, c, seen });
    at += c.out_s - c.in_s;
  }
  for (const s of r.sounds) if (s.at_s < -1e-6 || s.at_s + s.out_s - s.in_s > p.seconds + 1e-5) fail("a sound past the end", s);
}
for (const [e, purpose, want] of [
  [film([take("a.mp4", 0, 30.09)]), "best", "a_edit"],
  [film([take("a.mp4", 2, 9)]), "best", "a_trim"],
  [film([take("a.mp4", 2, 9)], "portrait"), "instagram", "a_IG_reel"],
  [film([take("a.mp4", 2, 9), take("b.mp4", 2, 9)]), "best", "a_b_mix"],
]) if (X.suggestName(e, purpose) !== want) fail(`called ${X.suggestName(e, purpose)}, not ${want}`);
console.log(`ok: ${films} films kept and opened, largest ${(biggest / 1024).toFixed(1)} KB; exports planned`);
