// What must hold for every edit, however it was made: thousands of random
// sessions of adding, moving, trimming, splitting, covering and undoing.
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
const near = (a, b, tol = 1e-3) => Math.abs(a - b) <= tol;
let trail = [];
const fail = (why, e, more) => {
  console.error("FAILED:", why, "\nafter:", trail.slice(-6).join(" > "), "\n", JSON.stringify({ more, e }).slice(0, 2500));
  process.exit(1);
};

const FILES = [
  ["a.mp4", 30.09],
  ["b.mp4", 36.58],
  ["c.mp4", 19],
  ["d.mp4", 4.2],
  ["e.mp4", 0.4],
];
const photo = () => ({ id: M.newId(), path: "p.jpg", name: "p.jpg", inS: M.STILL_FILE / 2, outS: M.STILL_FILE / 2 + M.STILL_S, duration: M.STILL_FILE, cropX: 0.5, cropY: 0.5, zoom: 1, look: M.PLAIN, volume: 1, still: true, ...(Math.random() < 0.5 ? { drift: true } : {}) });
const clip = () => {
  if (Math.random() < 0.15) return photo();
  const [path, duration] = pick(FILES);
  const inS = Math.random() < 0.4 ? 0 : rnd(0, duration * 0.7);
  const outS = Math.random() < 0.4 ? duration : Math.min(duration, inS + Math.max(0.12, rnd(0, duration)));
  return { id: M.newId(), path, name: path, inS: Math.min(inS, outS - 0.1), outS, duration, cropX: 0.5, cropY: 0.5, zoom: 1, look: M.PLAIN, volume: 1 };
};
const song = () => ({ id: M.newId(), path: "s.mp3", name: "s", start: rnd(0, 20), inS: 0, outS: 180, duration: 180, volume: 1, fadeOut: 1 });

function check(e) {
  const film = M.filmLength(e);
  const ids = new Set(e.clips.map((c) => c.id));
  const all = [...e.clips, ...e.covers, ...e.songs];
  if (new Set(all.map((c) => c.id)).size !== all.length) fail("two things share an id", e);
  for (const c of all) {
    if (c.inS < -1e-6 || c.outS > c.duration + 1e-6) fail("outside its file", e, c);
    if (c.outS - c.inS < 0.0999) fail("shorter than the minimum", e, c);
  }
  // The film: no hole, no overlap, exactly as long as its clips.
  let t = 0;
  for (const p of M.pictures(e)) {
    if (!near(p.start, t)) fail("a hole or an overlap in the picture", e, { p, t });
    if (!near(p.outS - p.inS, p.end - p.start)) fail("picture runs at the wrong speed", e, p);
    if (p.inS < -1e-3 || p.outS > p.clip.duration + 1e-3) fail("picture outside its file", e, p);
    t = p.end;
  }
  if (!near(t, film)) fail("the picture isn't as long as the film", e, { t, film });
  const covers = M.placeCovers(e);
  for (let i = 0; i < covers.length; i++) {
    if (!ids.has(covers[i].item.anchor) || covers[i].item.at < -1e-6) fail("a cover hangs on nothing", e, covers[i]);
    if (i && covers[i].start < covers[i - 1].end - 1e-3) fail("covers overlap", e, [covers[i - 1], covers[i]]);
  }
  const songs = M.placeSongs(e);
  for (let i = 0; i < songs.length; i++) {
    if (songs[i].start < -1e-6) fail("a song starts before the film", e, songs[i]);
    if (i && songs[i].start < songs[i - 1].end - 1e-3) fail("songs overlap", e, songs);
  }
  for (const s of M.sounds(e)) {
    if (s.at < -1e-6 || s.at + s.outS - s.inS > film + 1e-3) fail("sound past the end of the film", e, s);
    if (s.inS < -1e-3) fail("sound outside its file", e, s);
    if (s.path === "p.jpg") fail("a photo makes a sound", e, s);
  }
}
const film = (e) => JSON.stringify(M.pictures(e).map((p) => [p.clip.path, p.start.toFixed(3), p.end.toFixed(3), p.inS.toFixed(3), M.driftAt(p.clip, p.inS).toFixed(4)]));
const heard = (e) => JSON.stringify(M.sounds(e).map((s) => [s.path, s.at.toFixed(3), s.inS.toFixed(3), s.outS.toFixed(3)]));
/** Which moment of the film each cover sits on. */
const moments = (e) => {
  const placed = M.placeClips(e);
  return new Map(M.placeCovers(e).map((c) => { const u = M.clipAt(placed, c.start); return [c.item.id, u && [u.item.path, (u.item.inS + c.start - u.start).toFixed(2)].join("@")]; }));
};

/** A film written and read again is the same film, to a hundredth of a
 *  millisecond, with the same ids, and stays small. */
let biggest = 0;
function checkFile(e) {
  const doc = { ...F.newFilm(e), name: "x", view: { t: 1.25, sel: e.clips.slice(0, 2).map((c) => c.id), zoom: 40, scroll: 12 }, files: { "a.mp4": { size: 5e9, mtime: 1.7e9, probe: { duration: 30.09, width: 3840, height: 2160, fps: 59.94, codec: "hevc", camera: null, captured: null, hdr: true, audio: true } } } };
  const text = F.pack(doc);
  const back = F.unpack(JSON.parse(text));
  if (!back) fail("a film can't be opened again", e, text);
  const flat = (x) => JSON.stringify([...x.clips, ...x.covers, ...x.songs].map((c) => [c.id, c.path, c.name, c.anchor ?? "", ...[c.inS, c.outS, c.start ?? 0, c.at ?? 0, c.cropX ?? 0, c.zoom ?? 0, c.volume, c.fadeOut ?? 0].map((n) => n.toFixed(3)), c.look ?? "", !!c.still, !!c.drift]).concat([x.shape, x.clipSound]));
  // A length that rounds the other way at .0005 is the only difference allowed.
  const [was, now] = [flat(e), flat(back.edit)];
  if (was !== now && was.replace(/\d+\.\d+/g, "") !== now.replace(/\d+\.\d+/g, "")) fail("the file holds another film", e, { was, now });
  const nums = (t) => (t.match(/\d+\.\d+/g) ?? []).map(Number);
  nums(was).forEach((n, i) => near(n, nums(now)[i], 0.0011) || fail("the file moved something", e, { n, now: nums(now)[i] }));
  if (!near(M.filmLength(back.edit), M.filmLength(e), 1e-3)) fail("the file changed the length", e);
  if (JSON.stringify(back.view) !== JSON.stringify(doc.view)) fail("the file lost where you were", e, back.view);
  if (e.clips.some((c) => c.path === "a.mp4") && back.files["a.mp4"].probe?.fps !== 59.94) fail("the file lost what is known about a clip", e);
  if (F.pack(back) !== F.pack(F.unpack(JSON.parse(F.pack(back))))) fail("writing twice isn't the same", e);
  biggest = Math.max(biggest, text.length);
}

let steps = 0;
const sessions = 3000;
for (let s = 0; s < sessions; s++) {
  let e = M.EMPTY;
  const h = new M.History(e);
  const line = [e];
  trail = [];
  for (let k = 0; k < 25; k++, steps++) {
    const T = M.filmLength(e);
    const any = [...e.clips, ...e.covers, ...e.songs];
    const some = new Set(e.clips.filter(() => Math.random() < 0.3).map((c) => c.id));
    const one = any.length ? pick(any) : null;
    const op = pick(["insert", "insert", "cover", "song", "trim", "trim", "split", "split", "move", "lift", "drop", "remove", "moveCover", "moveSong", "slip", "dup", "paste", "paste", "patch", "short"]);
    trail.push(op);
    let next = e;
    if (op === "insert") {
      const was = moments(e);
      next = M.insertClips(e, Array.from({ length: 1 + int(3) }, clip), int(e.clips.length + 1));
      const now = moments(next);
      for (const [id, m] of was) if (now.get(id) !== m && e.covers.length === 1) fail("a cover left its moment when a clip was added", next, { id, was: m, now: now.get(id) });
    } else if (op === "cover") next = M.addCovers(e, Array.from({ length: 1 + int(2) }, () => ({ ...clip(), volume: 0 })), rnd(0, T * 1.1));
    else if (op === "song") next = M.addSong(e, song());
    else if (op === "trim" && one) next = M.trim(e, one.id, pick(["in", "out"]), rnd(-2, one.duration + 2));
    else if (op === "split") {
      next = M.split(e, rnd(0, T), Math.random() < 0.5 && one ? new Set([one.id]) : new Set());
      if (film(next) !== film(e)) fail("cutting changed the film", next, { was: film(e), now: film(next) });
      if (heard(next) !== heard(e) && next.songs.length === e.songs.length) fail("cutting changed the sound", next, { was: heard(e), now: heard(next) });
    } else if (op === "move") {
      next = M.moveClips(e, some, int(e.clips.length + 1));
      if (!near(M.filmLength(next), T)) fail("moving changed the length", next);
      if (next.clips.length !== e.clips.length) fail("moving lost a clip", next);
    } else if (op === "lift" && one) next = M.liftToCover(e, new Set([one.id]), rnd(0, T));
    else if (op === "drop" && e.covers.length) next = M.dropIntoFilm(e, pick(e.covers).id, int(e.clips.length + 1));
    else if (op === "remove") next = M.remove(e, new Set(any.filter(() => Math.random() < 0.15).map((c) => c.id)));
    else if (op === "moveCover" && e.covers.length) next = M.moveCover(e, pick(e.covers).id, rnd(-3, T + 3));
    else if (op === "moveSong" && e.songs.length) next = M.moveSong(e, pick(e.songs).id, rnd(-3, T + 3));
    else if (op === "slip" && e.songs.length) {
      const s = pick(e.songs);
      next = M.slipSong(e, s.id, rnd(-5, 200));
      if (next.songs.find((x) => x.id === s.id).start !== s.start) fail("choosing another part of a song moved it", next);
    } else if (op === "dup" && one) {
      const d = M.duplicate(e, new Set([one.id]));
      next = d.edit;
      if (d.ids.length !== 1 || !next.clips.concat(next.covers, next.songs).some((x) => x.id === d.ids[0])) fail("duplicating lost the copy", next, d.ids);
      if (e.clips.includes(one) && next.clips[e.clips.indexOf(one) + 1].id !== d.ids[0]) fail("the copy isn't right after the clip", next);
    } else if (op === "paste") {
      // Copied from this film or from another one, pasted at any cut.
      const from = Math.random() < 0.3 && line.length > 3 ? pick(line) : e;
      const ids = new Set([...from.clips, ...from.covers, ...from.songs].filter(() => Math.random() < 0.3).map((c) => c.id));
      const p = M.copyOf(from, ids);
      if (!p !== !ids.size) fail("copying nothing isn't null, or something is", from, [...ids]);
      if (p) {
        const cut = int(e.clips.length + 1);
        const r = M.pasteInto(e, p, cut, rnd(0, T));
        next = r.edit;
        if (r.ids.length !== ids.size) fail("not everything copied was pasted", next, { ids: r.ids, p });
        const got = next.clips.slice(cut, cut + p.clips.length);
        const same = (a, b) => ["path", "inS", "outS", "cropX", "cropY", "zoom", "volume", "look"].every((k) => a[k] === b[k]);
        if (got.some((c, i) => !same(c, p.clips[i]) || c.id !== r.ids[i])) fail("pasted clips aren't at the cut as they were", next, { cut, p });
        if (next.clips.length !== e.clips.length + (e.clips.length || p.clips.length ? p.clips.length : p.covers.length)) fail("pasting changed the clips that were there", next);
        const now = moments(next);
        for (const c of p.covers) if (c.at.on != null && p.covers.length === 1 && !e.covers.length) {
          const u = p.clips[c.at.on];
          if (now.get(r.ids[p.clips.length]) !== [u.path, (u.inS + c.at.after).toFixed(2)].join("@")) fail("a copied cover left its clip", next, c);
        }
      }
    }
    else if (op === "patch") next = M.patch(e, Math.random() < 0.5 ? "all" : some, { cropX: Math.random(), volume: pick([0, 0.5, 1]) });
    else if (op === "short" && Math.random() < 0.2) next = M.setDuration(e, "b.mp4", 36.5);
    check(next);
    h.push(next, "", k * 5000);
    if (next !== e) line.push(next);
    e = next;
    const back = M.load(JSON.parse(JSON.stringify({ v: 2, edit: e })));
    if (film(back) !== film(e) || heard(back) !== heard(e)) fail("saving and opening changed the film", e);
    if (k % 5 === 4) checkFile(e);
  }
  // Undo walks back through exactly the same edits, redo forward again.
  for (let i = line.length - 2; i >= 0; i--) if (h.undo() !== line[i]) fail("undo went somewhere else", line[i]);
  if (h.undo()) fail("undo past the beginning", e);
  for (let i = 1; i < line.length; i++) if (h.redo() !== line[i]) fail("redo went somewhere else", line[i]);

  // A timeline saved before 2026-12-24 opens as the film it would have exported.
  const v1 = { v: 1, clips: Array.from({ length: 1 + int(6) }, () => { const c = clip(); return { ...c, start: rnd(0, 40), lane: int(3) }; }), audio: [], preset: "reels", adjustments: M.NEUTRAL, look: null, lookIntensity: 1, keepSourceAudio: true };
  const opened = M.load(v1);
  const end = Math.max(...v1.clips.map((c) => c.start + c.outS - c.inS));
  let played = 0;
  const seen = M.pictures(opened);
  for (let t = 0.005; t < end; t += 0.01) {
    const top = v1.clips.filter((c) => t >= c.start && t < c.start + c.outS - c.inS).sort((a, b) => a.lane - b.lane)[0];
    if (!top) continue;
    const at = seen.find((p) => played < p.end - 1e-9);
    // Skip samples next to a cut: the 10 ms steps don't land on them.
    if (at && played > at.start + 0.06 && played < at.end - 0.06 && (at.clip.path !== top.path || !near(at.inS + played - at.start, top.inS + t - top.start, 0.05))) {
      trail = ["v1"];
      fail("an old timeline opens as a different film", opened, { v1, t, played });
    }
    played += 0.01;
  }
}
// Sixty clips from thirty files, half of them reframed, with real-life paths.
{
  const clips = Array.from({ length: 60 }, (_, i) => {
    const c = { ...clip(), still: undefined, drift: undefined };
    return { ...c, path: `P:\\All media\\2025\\Osmo Pocket 3\\Trip to the hills\\DJI_20250412101${i >> 1}_0001_D.MP4`, name: `DJI_20250412101${i >> 1}_0001_D.MP4`, inS: 1.23456, outS: 7.98765, duration: 45.678, ...(i % 2 ? { cropX: 0.31234, zoom: 1.4321, look: { preset: "teal", amount: 0.8, adj: { ...M.NEUTRAL, contrast: 1.1, splitTone: 0.6 } } } : {}) };
  });
  const size = F.pack(F.newFilm(M.insertClips(M.EMPTY, clips))).length;
  if (size > 14_000) fail(`sixty clips take ${size} bytes`, M.EMPTY);
  console.log(`sixty clips: ${(size / 1024).toFixed(1)} KB`);
}
// Names come from a folder that says something, else from the day.
for (const [path, when, taken, want] of [
  ["Y:\\DCIM\\Goa 2025\\a.mp4", null, [], "Goa 2025"],
  ["Y:/Goa 2025/100MEDIA/DJI_0001/a.mp4", null, ["goa 2025"], "Goa 2025 2"],
  ["Y:\\DCIM\\100MEDIA\\a.mp4", new Date(2025, 11, 12, 9).getTime() / 1000, [], "12 December 2025"],
  ["/Volumes/SSD/a.mp4", null, [], "SSD"],
  ["a.mp4", null, ["New film"], "New film 2"],
]) if (F.filmName(path, when, taken) !== want) fail(`the film of ${path} is called ${F.filmName(path, when, taken)}, not ${want}`, M.EMPTY);
if (F.unpack({ v: 4 }) || F.unpack(null) || F.unpack({ v: 3 })) fail("something that isn't a film opened as one", M.EMPTY);
// Photos in the export: re-encoded, at the size and rate of the video beside
// them, silent, and a split one zooms on from where it was.
{
  const probes = { "a.mp4": { width: 1920, height: 1080, fps: 29.97, duration: 30.09, codec: "h264", hdr: false }, "p.jpg": { width: 3840, height: 2880, fps: 0, duration: M.STILL_FILE, codec: null, hdr: false } };
  const video = { id: "v", path: "a.mp4", name: "a.mp4", inS: 1, outS: 5, duration: 30.09, cropX: 0.5, cropY: 0.5, zoom: 1, look: M.PLAIN, volume: 1 };
  const pic = { ...photo(), id: "p", drift: true };
  const best = { purpose: "best", size: 0, fps: 0, quality: "best", keepHdr: false, encoder: "auto" };
  let e = M.insertClips({ ...M.EMPTY, shape: "original" }, [video, pic]);
  const p = X.plan(e, probes, best);
  if (p.w !== 1920 || p.h !== 1080 || p.fps !== 30) fail("a photo changed the film's size or rate", e, p);
  if (p.reasons.join() !== "the photos") fail("a film with a photo has to be re-encoded, for that reason", e, p.reasons);
  if (M.sounds(e).some((s) => s.path === "p.jpg")) fail("a photo makes a sound", e);
  e = M.patch(M.split(e, 5.5), "all", { cropX: 0.2 });
  // A look on the second half keeps the two apart.
  e = { ...e, clips: e.clips.map((c, i) => (i === 2 ? { ...c, zoom: 1.5 } : c)) };
  const r = X.request(e, X.plan(e, probes, best), best, "x", null);
  if (r.clips.length !== 3 || r.clips[0].photo || !r.clips[1].photo || !r.clips[2].photo) fail("the photos don't reach the export", e, r.clips);
  const zoom = (c, t) => Math.max(1, 1 + c.photo.zoom_per_s * (c.photo.zoom_from_s + t));
  if (!near(zoom(r.clips[1], 1.5), zoom(r.clips[2], 0), 1e-9) || !near(zoom(r.clips[2], 0), 1.03, 1e-9)) fail("a split photo jumps", e, r.clips);
  for (const i of [1, 2]) for (const t of [0, 0.7]) if (!near(M.driftAt(e.clips[i], e.clips[i].inS + t), zoom(r.clips[i], t), 1e-9)) fail("the export zooms another way than the window", e, r.clips[i]);
  const only = M.insertClips({ ...M.EMPTY, shape: "original" }, [pic]);
  const q = X.plan(only, probes, best);
  if (q.fps !== 30 || q.w !== 3840 || q.ext !== "mp4") fail("a film of photos only", only, q);
}
console.log(`ok: ${sessions} sessions, ${steps} changes`);
