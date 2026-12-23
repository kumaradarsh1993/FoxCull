// What must hold for every edit, however it was made: thousands of random
// sessions of adding, moving, trimming, splitting, covering and undoing.
//   node scripts/check-edit-model.mjs
import { readFileSync } from "node:fs";
import ts from "typescript";

const src = readFileSync(new URL("../src/lib/edit/model.ts", import.meta.url), "utf8");
const js = ts.transpileModule(src, { compilerOptions: { module: "ESNext", target: "ES2022" } }).outputText;
const M = await import(`data:text/javascript,${encodeURIComponent(js)}`);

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
const clip = () => {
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
  }
}
const film = (e) => JSON.stringify(M.pictures(e).map((p) => [p.clip.path, p.start.toFixed(3), p.end.toFixed(3), p.inS.toFixed(3)]));
const heard = (e) => JSON.stringify(M.sounds(e).map((s) => [s.path, s.at.toFixed(3), s.inS.toFixed(3), s.outS.toFixed(3)]));
/** Which moment of the film each cover sits on. */
const moments = (e) => {
  const placed = M.placeClips(e);
  return new Map(M.placeCovers(e).map((c) => { const u = M.clipAt(placed, c.start); return [c.item.id, u && [u.item.path, (u.item.inS + c.start - u.start).toFixed(2)].join("@")]; }));
};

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
    const op = pick(["insert", "insert", "cover", "song", "trim", "trim", "split", "split", "move", "lift", "drop", "remove", "moveCover", "moveSong", "slip", "dup", "patch", "short"]);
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
    } else if (op === "dup" && one) next = M.duplicate(e, one.id);
    else if (op === "patch") next = M.patch(e, Math.random() < 0.5 ? "all" : some, { cropX: Math.random(), volume: pick([0, 0.5, 1]) });
    else if (op === "short" && Math.random() < 0.2) next = M.setDuration(e, "b.mp4", 36.5);
    check(next);
    h.push(next, "", k * 5000);
    if (next !== e) line.push(next);
    e = next;
    const back = M.load(JSON.parse(JSON.stringify({ v: 2, edit: e })));
    if (film(back) !== film(e) || heard(back) !== heard(e)) fail("saving and opening changed the film", e);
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
console.log(`ok: ${sessions} sessions, ${steps} changes`);
