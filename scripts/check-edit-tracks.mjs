// What must hold for every edit, however it was made: thousands of random
// sessions of putting down, moving, trimming, slipping, cutting, closing up,
// linking and undoing. What is seen and heard at a moment is worked out here a
// second time, the slow and simple way, and compared.
//   node scripts/check-edit-tracks.mjs [sessions]
import { readFileSync } from "node:fs";
import ts from "typescript";

const compile = (file) => ts.transpileModule(readFileSync(new URL(`../src/lib/edit/${file}`, import.meta.url), "utf8"), { compilerOptions: { module: "ESNext", target: "ES2022" } }).outputText;
const asModule = (js) => `data:text/javascript,${encodeURIComponent(js)}`;
const model = asModule(compile("model.ts"));
const M = await import(model);

const rnd = (a, b) => a + Math.random() * (b - a);
const int = (n) => Math.floor(Math.random() * n);
const pick = (a) => a[int(a.length)];
const near = (a, b, tol = 2e-6) => Math.abs(a - b) <= tol;
let trail = [];
const brief = (e) => ({ v: e.video.map((t) => t.items.map((c) => `${c.id.slice(-4)}${c.link ? "~" + c.link.slice(-4) : ""} ${c.path} @${c.start}-${M.endOf(c)} in ${c.inS}`)), a: e.audio.map((t) => t.items.map((c) => `${c.id.slice(-4)}${c.link ? "~" + c.link.slice(-4) : ""} ${c.path} @${c.start}-${M.endOf(c)} in ${c.inS}`)) });
let base = null;
const fail = (why, e, more) => {
  console.error("FAILED:", why, "\nafter:", trail.slice(-6).join(" > "), "\nmore:", JSON.stringify(more)?.slice(0, 1500), "\nbefore:", base && JSON.stringify(brief(base), null, 1).slice(0, 5000), "\nnow:", JSON.stringify(brief(e), null, 1).slice(0, 5000));
  process.exit(1);
};

const FILES = [
  ["a.mp4", 30.09],
  ["b.mp4", 36.58],
  ["c.mp4", 19],
  ["d.mp4", 4.2],
  ["e.mp4", 0.4],
];
const take = () => {
  if (Math.random() < 0.12) {
    const clip = { id: M.newId(), path: "p.jpg", name: "p.jpg", start: 0, inS: M.STILL_FILE / 2, outS: M.STILL_FILE / 2 + M.STILL_S, duration: M.STILL_FILE, cropX: 0.5, cropY: 0.5, zoom: 1, look: M.PLAIN, still: true, ...(Math.random() < 0.5 ? { drift: true } : {}) };
    return { clip, sound: null };
  }
  const [path, duration] = pick(FILES);
  const r = (n) => Math.round(n * 1e6) / 1e6;
  let inS = Math.random() < 0.4 ? 0 : r(rnd(0, duration * 0.7));
  const outS = Math.random() < 0.4 ? duration : r(Math.min(duration, inS + Math.max(0.12, rnd(0, duration))));
  inS = Math.min(inS, r(outS - 0.1));
  const all = { path, name: path, start: 0, inS, outS, duration };
  return {
    clip: { id: M.newId(), ...all, cropX: 0.5, cropY: 0.5, zoom: 1, look: M.PLAIN },
    // The drone (d.mp4) has no sound.
    sound: path === "d.mp4" ? null : { id: M.newId(), ...all, volume: 1, fadeIn: 0, fadeOut: 0 },
  };
};
const song = (start) => ({ id: M.newId(), path: "s.mp3", name: "s", start, inS: 0, outS: 180, duration: 180, volume: 1, fadeIn: pick([0, 0, 1, 4]), fadeOut: pick([1, 1, 0, 5]) });

/** The slow way: which file, and which moment of it, is on screen at `t`. */
function seen(e, t) {
  for (let i = e.video.length - 1; i >= 0; i--) {
    if (e.video[i].off) continue;
    for (const c of e.video[i].items) if (t >= c.start && t < c.start + (c.outS - c.inS)) return [c.path, c.inS + t - c.start];
  }
  return null;
}
/** And what sounds: file, moment, volume. */
const heardAt = (e, t) => e.audio.flatMap((tr) => (tr.off ? [] : tr.items.filter((s) => t >= s.start && t < s.start + (s.outS - s.inS)).map((s) => [s.path, s.inS + t - s.start, s.volume * (tr.gain ?? 1)]))).filter((h) => h[2] > 0.001);
const sameSeen = (a, b) => (!a && !b) || (a && b && a[0] === b[0] && near(a[1], b[1], 1e-4));
const sameHeard = (a, b) => {
  if (a.length !== b.length) return false;
  const k = (h) => `${h[0]} ${h[1].toFixed(3)} ${h[2].toFixed(3)}`;
  const [x, y] = [a.map(k).sort(), b.map(k).sort()];
  return x.every((v, i) => v === y[i] || (v.split(" ")[0] === y[i].split(" ")[0] && near(+v.split(" ")[1], +y[i].split(" ")[1], 2e-3)));
};
/** Moments worth asking about: between any two edges, never on one. */
function moments(...edits) {
  const all = [...new Set(edits.flatMap((e) => M.everything(e).flatMap((f) => [f.item.start, M.endOf(f.item)])))].sort((a, b) => a - b);
  const out = [];
  for (let i = 0; i + 1 < all.length; i++) if (all[i + 1] - all[i] > 1e-3) out.push(all[i] + (all[i + 1] - all[i]) * rnd(0.05, 0.95));
  return out;
}
const inOrder = (x, y) => (x[0] < y[0] ? -1 : x[0] > y[0] ? 1 : Math.abs(x[1] - y[1]) > 2e-3 ? x[1] - y[1] : x[2] - y[2]);
/** How loud every sound is at `t` with its fades, the slow way: a fade is at most
 *  half of what one hears without a break. */
function loudAt(e, t, until = M.filmLength(e)) {
  const out = [];
  for (const tr of e.audio) {
    if (tr.off) continue;
    const runs = [];
    for (const s of tr.items) {
      const volume = s.volume * (tr.gain ?? 1);
      const end = Math.min(until, M.endOf(s));
      if (volume < 0.001 || end - s.start < 0.01) { runs.push(null); continue; }
      const r = runs.at(-1);
      if (r && r.path === s.path && r.volume === volume && !r.fo && !s.fadeIn && near(r.b, s.start, 1e-5) && near(r.off, s.start - s.inS, 1e-5)) Object.assign(r, { b: end, fo: s.fadeOut });
      else runs.push({ path: s.path, volume, a: s.start, b: end, off: s.start - s.inS, fi: s.fadeIn, fo: s.fadeOut });
    }
    for (const r of runs.filter(Boolean)) {
      if (t < r.a || t >= r.b) continue;
      const half = (r.b - r.a) / 2;
      const ramp = (d, left) => (Math.min(d, half) > 0.01 ? Math.min(1, left / Math.min(d, half)) : 1);
      out.push([r.path, t - r.off, r.volume * ramp(r.fi, t - r.a) * ramp(r.fo, r.b - t)]);
    }
  }
  return out.sort(inOrder);
}
/** The same from `voices()`, as the window plays it and as the export's filter
 *  does (build_sound_filter in commands.rs, in the same words). */
const played = (e, t) => M.voices(e).filter((v) => t >= v.at && t < v.at + v.outS - v.inS).map((v) => [v.path, v.inS + t - v.at, M.gainOf(v, t)]).sort(inOrder);
function exported(e, t) {
  return M.voices(e)
    .filter((v) => t >= v.at && t < v.at + v.outS - v.inS)
    .map((v) => {
      const len = v.outS - v.inS;
      const x = t - v.at;
      const [done, d] = v.fadeIn - v.faded > 0.006 ? [v.faded / v.fadeIn, v.fadeIn - v.faded] : [0, 0.006];
      const [from, o] = v.fadeOut > len ? [len / v.fadeOut, len] : [1, Math.max(0.006, v.fadeOut)];
      return [v.path, v.inS + x, v.volume * Math.min(1, done + ((1 - done) * x) / d) * (x < len - o ? from : (from * (len - x)) / o)];
    })
    .sort(inOrder);
}
const sameLoud = (a, b) => a.length === b.length && a.every((x, i) => x[0] === b[i][0] && near(x[1], b[i][1], 2e-3) && near(x[2], b[i][2], 4e-3));
/** The film's footage without the black, a cut nobody used not counted. */
function footage(e) {
  const out = [];
  for (const p of M.pictures(e)) {
    if (!p.clip) continue;
    const last = out.at(-1);
    if (last && last[0] === p.clip.path && near(last[2], p.inS, 1e-4)) last[2] = p.outS;
    else out.push([p.clip.path, p.inS, p.outS]);
  }
  return out;
}
const items = (e) => new Map(M.everything(e).map((f) => [f.item.id, f]));
/** File time against film time: the same as long as a piece only got cut. */
const place = (c) => c.start - c.inS;

function check(e, least = M.MIN_S) {
  const all = M.everything(e);
  if (new Set(all.map((f) => f.item.id)).size !== all.length) fail("two things share an id", e);
  for (const { item: c } of all) {
    if (c.start < 0) fail("starts before the film", e, c);
    if (c.inS < -1e-9 || c.outS > c.duration + 1e-9) fail("outside its file", e, c);
    if (c.outS - c.inS < least - 1e-6) fail("shorter than the minimum", e, c);
    for (const n of [c.start, c.inS, c.outS]) if (Math.abs(n * 1e6 - Math.round(n * 1e6)) > 1e-3) fail("a time finer than a millionth", e, c);
  }
  for (const t of [...e.video, ...e.audio])
    t.items.forEach((c, i) => {
      if (i && c.start < M.endOf(t.items[i - 1]) - 1e-6) fail("two things on one spot of a track", e, [t.items[i - 1], c]);
    });
  const links = new Map();
  for (const f of all) if (f.item.link) links.set(f.item.link, [...(links.get(f.item.link) ?? []), f]);
  for (const [, l] of links) if (l.length < 2) fail("a link that joins nothing", e, l);
  // The film: no hole, no overlap, and what the slow way sees.
  const film = M.filmLength(e);
  let t = 0;
  const pics = M.pictures(e);
  for (const p of pics) {
    if (!near(p.start, t)) fail("a hole or an overlap in the picture", e, { p, t });
    if (p.clip && !near(p.outS - p.inS, p.end - p.start)) fail("picture runs at the wrong speed", e, p);
    t = p.end;
  }
  if (M.clipsOf(e).length && !near(t, film)) fail("the picture isn't as long as the film", e, { t, film });
  const vs = M.voices(e, Infinity);
  for (const m of moments(e)) {
    const want = seen(e, m);
    const p = pics.find((x) => m >= x.start && m < x.end);
    const got = p?.clip ? [p.clip.path, p.inS + m - p.start] : null;
    if (m < film && !sameSeen(want, got)) fail("pictures() shows something else", e, { m, want, got });
    const c = M.seenAt(e, m);
    if (!sameSeen(want, c && [c.path, c.inS + m - c.start])) fail("seenAt() sees something else", e, { m, want, c });
    const h = vs.filter((v) => m >= v.at && m < v.at + v.outS - v.inS).map((v) => [v.path, v.inS + m - v.at, v.volume]);
    if (least === M.MIN_S && !sameHeard(h, heardAt(e, m))) fail("voices() plays something else", e, { m, want: heardAt(e, m), h });
  }
  for (const v of M.voices(e)) if (v.at + v.outS - v.inS > film + 1e-5) fail("sound past the end of the film", e, v);
  // The window plays the film's own sounds, and behind it what is left of them.
  const window_ = [...M.voices(e), ...M.afterwards(e)];
  for (const v of M.afterwards(e)) if (v.at < film - 1e-5) fail("a sound of the film is taken for one after it", e, v);
  if (least === M.MIN_S)
    for (const m of moments(e)) {
      const h = window_.filter((v) => m >= v.at && m < v.at + v.outS - v.inS).map((v) => [v.path, v.inS + m - v.at, v.volume]);
      if (Math.abs(m - film) > 0.02 && !sameHeard(h, heardAt(e, m))) fail("the window plays something else", e, { m, film, want: heardAt(e, m), h });
      // Fades: the slow way, the window and the export agree (not within a few ms of an end).
      if (m > film - 0.02 || M.voices(e).some((v) => Math.min(Math.abs(m - v.at), Math.abs(m - v.at - v.outS + v.inS)) < 0.012)) continue;
      const loud = loudAt(e, m);
      if (!sameLoud(loud, played(e, m))) fail("the window fades differently", e, { m, want: loud, got: played(e, m) });
      if (!sameLoud(loud, exported(e, m))) fail("the export fades differently", e, { m, want: loud, got: exported(e, m) });
    }
  const end = M.atTheEnd(e);
  if (end.t && M.seenAt({ ...e, video: e.video.map((t, i) => (i === end.track ? { ...t, items: [...t.items, { ...t.items.at(-1), id: "new", start: end.t, inS: 0, outS: 1 }] } : t)) }, end.t + 0.5)?.id !== "new") fail("clips added at the end can't be seen", e, end);
}
/** Every sound that belongs to a picture lies against it as before. */
function sameStep(was, now, why, except = new Set()) {
  const [a, b] = [M.slips(was), M.slips(now)];
  const old = items(was);
  for (const [id, s] of b) {
    if (id !== s.sound || !old.has(id) || except.has(id)) continue;
    // One sound under two clips that don't agree: which one it follows can change.
    const l = old.get(id).item.link;
    const own = M.clipsOf(was).filter((c) => c.link === l);
    if (new Set(own.map((c) => place(c).toFixed(3))).size > 1) continue;
    // Nor one that was out of step already: it's counted from the nearer of the two.
    if (own.length > 1 && a.get(id)?.by) continue;
    if (!near(a.get(id)?.by ?? 0, s.by, 1e-3)) fail(why, now, { id, was: a.get(id), now: s });
  }
}
/** On picture track `i`, what is there between a and b (as film -> file time). */
const trackAt = (e, kind, i, t) => {
  const c = e[kind][i]?.items.find((x) => t >= x.start && t < M.endOf(x));
  return c ? [c.path, c.inS + t - c.start] : null;
};

/** Is one sound under two clips? Closing up between them parts it. */
const shared = (e) => { const n = new Map(); for (const c of M.clipsOf(e)) if (c.link) n.set(c.link, (n.get(c.link) ?? 0) + 1); return [...n.values()].some((x) => x > 1); };
/** Did a sound that comes before its picture lose what fell before the film? */
const early = (e, r) => M.soundsOf(e).some((s) => { const now = items(r.edit).get(s.id)?.item; return s.link && (!now || (now.start === 0 && now.inS > s.inS)); });

/** What is exported from `a` to `b` is as loud as the window plays it there. A song
 *  that goes on past `b` fades out at it, as it does at the end of a film. */
function sameAsWindow(e, part, a, b) {
  if (b - a < M.MIN_S) return;
  const edges = M.voices(e).flatMap((v) => [v.at, v.at + v.outS - v.inS]);
  const tail = Math.max(0.02, ...M.voices(e).filter((v) => v.at < b && v.at + v.outS - v.inS > b + 1e-6).map((v) => v.fadeOut + 0.01));
  for (const m of moments(part).flatMap((m) => [m, m * 0.3, Math.min(0.3, m)])) {
    if (m > b - a - tail || m < 0.007 || edges.some((x) => Math.abs(x - m - a) < 0.012)) continue;
    const [want, got] = [played(e, m + a), exported(part, m)];
    if (!sameLoud(want, got)) fail("the export is louder or quieter than the window", part, { m, a, b, want, got, voices: M.voices(part), whole: M.voices(e) });
  }
}

let steps = 0;
const sessions = Number(process.argv[2]) || 2000;
const did = {};
for (let s = 0; s < sessions; s++) {
  let e = M.emptyEdit("original");
  const h = new M.History(e);
  const line = [e];
  trail = [];
  for (let k = 0; k < 30; k++, steps++) {
    base = e;
    const film = M.extent(e);
    const all = M.everything(e);
    const one = all.length ? pick(all) : null;
    const some = M.withLinked(e, [...all.filter(() => Math.random() < 0.2).map((f) => f.item.id), ...(one ? [one.item.id] : [])]);
    const group = one ? M.withLinked(e, [one.item.id]) : new Set();
    const op = pick(["put", "put", "put", "song", "move", "move", "move", "moveOne", "aside", "asideIn", "trim", "trim", "trim", "slip", "cut", "cut", "keycut", "qw", "remove", "close", "gap", "gaps", "black", "unlink", "link", "step", "bring", "paste", "dup", "track", "patch", "short", "marks", "share", "mixed"]);
    trail.push(op);
    did[op] = (did[op] ?? 0) + 1;
    let next = e;
    if (op === "put" || op === "asideIn") {
      const takes = Array.from({ length: 1 + int(3) }, take);
      const track = int(e.video.length + 1);
      const t = Math.random() < 0.3 ? M.endOfTrack(e, 0) : Math.round(rnd(0, film * 1.2) * 60) / 60;
      const puts = M.inARow(takes, t, track);
      const len = Math.max(...puts.map((p) => M.endOf(p.item))) - puts[0].item.start;
      const at = puts[0].item.start;
      const gone = M.covered(e, puts);
      next = M.putDown(e, puts, op === "asideIn");
      const ids = items(next);
      for (const p of puts) if (!ids.has(p.item.id) || !near(ids.get(p.item.id).item.start, p.item.start)) fail("what was put down isn't where it was put", next, p);
      if (op === "put") {
        for (const m of moments(e, next)) {
          const mine = m >= at && m < at + len;
          if ([at, at + len, ...gone.flatMap((g) => [g.a, g.b])].some((x) => Math.abs(m - x) < M.MIN_S)) continue; // a sliver goes too
          for (let i = 0; i < next.video.length; i++) if (!(mine && i === track) && !sameSeen(trackAt(e, "video", i, m), trackAt(next, "video", i, m))) fail("putting down changed another place", next, { m, i, track });
          // Sounds: only what `covered` said is gone.
          const lost = gone.filter((g) => g.kind === "audio" && heardAt({ audio: [e.audio[g.track]] }, m).length && m >= g.a && m < g.b).length;
          const mineNow = puts.filter((p) => p.kind === "audio" && !next.audio.find((x) => x.items.some((y) => y.id === p.item.id)).off && m >= p.item.start && m < M.endOf(p.item)).length;
          if (heardAt(next, m).length !== heardAt(e, m).length - lost + mineNow) fail("putting down changed the sound in an unannounced way", next, { m, gone });
        }
        for (const g of gone) if (g.kind === "video" && (g.track !== track || g.a < at - 1e-6 || g.b > at + len + 1e-6)) fail("announced as covered, but it isn't", next, g);
      } else {
        for (const m of moments(e)) {
          for (let i = 0; i < e.video.length; i++) {
            const was = trackAt(e, "video", i, m);
            const c = e.video[i].items.find((x) => m >= x.start && m < M.endOf(x));
            // One sound under it and the clip that is cut there: both are cut, or one would lose it.
            if (c?.link && e.video[track]?.items.some((x) => x !== c && x.link === c.link && x.start < at && M.endOf(x) > at)) continue;
            // Later moves on; what lay across the place on another track stays whole.
            const moved = c && (c.start >= at - 1e-6 || (i === track && m >= at));
            if (c && !sameSeen(was, trackAt(next, "video", i, moved ? m + len : m)) && Math.abs(m - at) > 0.05) fail("making room moved something wrongly", next, { m, i, track, at, len });
          }
        }
        for (const s2 of M.soundsOf(e)) if (s2.path === "s.mp3" && !s2.link && s2.start < at - 1e-6 && !(items(next).get(s2.id)?.item.start === s2.start && items(next).get(s2.id)?.item.outS === s2.outS)) fail("a song that began earlier moved or was cut", next, s2);
      }
      sameStep(e, next, "putting down made a sound slip");
    } else if (op === "mixed") {
      // Clips and songs dropped together, some with Ctrl. What is drawn before and what
      // is done come from the same two functions, so this is both.
      const takes = Array.from({ length: int(3) }, take);
      const songs = Array.from({ length: takes.length ? int(3) : 1 + int(2) }, () => song(0));
      const t = Math.round(rnd(0, film * 1.1) * 60) / 60;
      const [track, on] = [int(e.video.length + 1), 1 + int(e.audio.length)];
      const aside = Math.random() < 0.5;
      const puts = M.broughtIn(takes, songs, { t, track }, { t, track: on });
      const gone = M.covered(e, puts);
      next = M.land(e, puts, aside);
      const ids = items(next);
      for (const p of puts) if (!near(ids.get(p.item.id)?.item.start ?? -1, p.item.start) || !near(M.endOf(ids.get(p.item.id).item), M.endOf(p.item))) fail("something dropped isn't whole, or not where it was drawn", next, p);
      const seenPuts = puts.filter((p) => p.kind === "video");
      const len = seenPuts.length ? Math.max(...seenPuts.map((p) => M.endOf(p.item))) - t : 0;
      if (!seenPuts.length && gone.some((g) => g.kind === "video")) fail("songs cover a picture", next, gone);
      // The clips make the room, however long the songs are.
      const far = M.clipsOf(e).filter((c) => c.start > t + 0.05);
      if (aside && len) for (const c of far) if (!near(ids.get(c.id)?.item.start ?? -1, c.start + len)) fail("the film moved on by something else than the clips' length", next, { c, len, now: ids.get(c.id)?.item.start });
      if (!len) for (const c of M.clipsOf(e)) if (ids.get(c.id)?.item.start !== c.start) fail("a song moved a picture", next, c);
      sameStep(e, next, "a mixed drop made a sound slip");
    } else if (op === "song") {
      const x = song(Math.round(rnd(0, 20) * 60) / 60);
      const track = int(e.audio.length + 1);
      const over = Math.random() < 0.5;
      next = M.putDown(e, [{ kind: "audio", track, item: x, over }]);
      for (const m of moments(e)) if (!sameSeen(seen(e, m), seen(next, m))) fail("a song changed the picture", next, { m });
      if (!over && M.soundsOf(next).length !== M.soundsOf(e).length + 1) fail("a song cut another sound", next);
    } else if ((op === "move" || op === "moveOne" || op === "aside") && one) {
      const ids = op === "moveOne" ? new Set([one.item.id]) : op === "aside" ? group : some;
      const how = { dt: Math.round(rnd(-film, film) * 60) / 60, tracks: pick([0, 0, 0, 1, -1, 2, -2]), held: one.item.id, aside: op === "aside" };
      const m = M.moving(e, ids, how);
      next = M.finishMove(m);
      // Shown again and again during a drag, it is the same edit with the same ids.
      const [kept, again] = [new Map(), () => JSON.stringify(brief(M.steady(kept, () => M.move(e, ids, how))))];
      if (again() !== again()) fail("moving twice differs", next);
      const now = items(next);
      const was = items(e);
      for (const id of ids) {
        const n = now.get(id)?.item;
        const o = was.get(id).item;
        if (!n || n.inS !== o.inS || n.outS !== o.outS) fail("a move changed what it moved", next, { o, n });
        if (op !== "aside" && !near(n.start, o.start + m.dt)) fail("a move put it somewhere else", next, { o, n, dt: m.dt });
      }
      if (op !== "aside") {
        // Nothing but what was announced is cut away.
        const gone = M.covered(m.rest, m.puts);
        const lost = (kind) => gone.filter((g) => g.kind === kind).reduce((x, g) => x + g.b - g.a, 0);
        const sum = (x, kind) => x[kind].reduce((n, tr) => n + tr.items.reduce((y, c) => y + c.outS - c.inS, 0), 0);
        for (const kind of ["video", "audio"]) if (sum(e, kind) - sum(next, kind) > lost(kind) + 0.081 * (gone.length + 1)) fail("a move cut away more than it said", next, { kind, gone });
      } else if (!m.tracks) {
        const sum = (x) => x.video.reduce((n, tr) => n + tr.items.reduce((y, c) => y + c.outS - c.inS, 0), 0);
        if (Math.abs(sum(next) - sum(e)) > 0.081) fail("making room for a move lost footage", next, { was: sum(e), now: sum(next) });
      }
      if (op !== "moveOne") sameStep(e, next, "a move made a sound slip");
    } else if (op === "trim" && one) {
      const edge = pick(["in", "out"]);
      const o = { alone: Math.random() < 0.3, aside: Math.random() < 0.35 };
      const by = Math.random() < 0.5 ? rnd(-2, 2) : rnd(-40, 40);
      const r = M.trim(e, one.item.id, edge, by, o);
      next = r.edit;
      if (r.by !== 0 && Math.sign(r.by) !== Math.sign(by)) fail("an edge went the other way", next, { by, r: r.by });
      if (Math.abs(r.by) > Math.abs(by) + 1e-6) fail("an edge went further than pulled", next, { by, r: r.by });
      if (Math.abs(r.by - by) > 2e-6 && !r.stop) fail("an edge stopped without saying why", next, { by, got: r.by });
      const mates = new Set(M.edgeMates(e, one.item.id, edge, o.alone).map((f) => f.item.id));
      const now = items(next);
      for (const f of all) {
        const n = now.get(f.item.id)?.item;
        if (!n && early(e, r)) continue;
        if (!n) fail("a trim lost something", next, f);
        const c = f.item;
        if (mates.has(c.id)) {
          const d = edge === "in" ? n.inS - c.inS : n.outS - c.outS;
          if (!near(d, r.by, 1e-5)) fail("a trim moved the edge by something else", next, { c, n, by: r.by });
        } else if (f.kind === "audio" && c.link && M.clipsOf(e).filter((x) => x.link === c.link).length > 1) {
          // One sound under two clips may have been parted with them.
        } else if ((n.inS !== c.inS && !(n.start === 0 && early(e, r))) || n.outS !== c.outS) fail("a trim changed another clip", next, { c, n });
        if (!o.aside && !mates.has(c.id) && n.start !== c.start) fail("a trim moved another clip", next, { c, n });
        if (!o.aside && !near(place(n), place(c), 1e-5)) fail("a trim moved the footage", next, { c, n });
        if (o.aside && one.kind === "video" && c.id === one.item.id && !near(n.start, c.start)) fail("a trim with the rest moving along moved the clip itself", next, { c, n });
      }
      if (o.aside && one.kind === "video") {
        // The gap after it on its own track is what it was.
        const gapAfter = (x) => { const t = x.video.find((tr) => tr.items.some((c) => c.id === one.item.id)).items; const i = t.findIndex((c) => c.id === one.item.id); return t[i + 1] ? t[i + 1].start - M.endOf(t[i]) : null; };
        const [g1, g2] = [gapAfter(e), gapAfter(next)];
        if (g1 != null && !near(g1, g2, 1e-5)) fail("the rest didn't move along", next, { g1, g2, by: r.by });
      }
      if (!o.alone) sameStep(e, next, "a trim made a sound slip");
      // Pulled back again, everything is as it was.
      if (!o.aside && r.by && !r.stop) {
        const back = M.trim(next, one.item.id, edge, -r.by, o);
        const b = items(back.edit).get(one.item.id)?.item;
        if (!near(b.start, one.item.start, 1e-5) || !near(b.inS, one.item.inS, 1e-5) || !near(b.outS, one.item.outS, 1e-5)) fail("pulling an edge back doesn't bring the clip back", back.edit, { b, was: one.item });
      }
    } else if (op === "slip" && one) {
      const r = M.slip(e, group, rnd(-20, 20));
      next = r.edit;
      for (const f of all) {
        const n = items(next).get(f.item.id).item;
        if (n.start !== f.item.start || !near(n.outS - n.inS, f.item.outS - f.item.inS, 2e-6)) fail("slipping moved or stretched it", next, { f, n });
      }
      sameStep(e, next, "slipping a clip made its sound slip", new Set([...group].filter((id) => items(e).get(id).item.path !== one.item.path)));
    } else if (op === "cut" || op === "keycut") {
      const t = Math.round(rnd(0, film) * 60) / 60;
      const ids = op === "keycut" ? M.under(e, t, Math.random() < 0.5 ? some : new Set()) : Math.random() < 0.4 ? M.allAt(e, t) : Math.random() < 0.7 ? group : new Set(one ? [one.item.id] : []);
      next = M.cutAt(e, t, ids);
      for (const m of moments(e, next)) {
        if (!sameSeen(seen(e, m), seen(next, m))) fail("cutting changed the picture", next, { m });
        if (!sameHeard(heardAt(e, m), heardAt(next, m))) fail("cutting changed the sound", next, { m });
      }
      if (M.pictures(next).length !== M.pictures(e).length) fail("a cut nobody used is a cut in the film", next);
      sameStep(e, next, "a cut made a sound slip");
    } else if (op === "qw" && one) {
      const t = Math.round(rnd(0, film) * 60) / 60;
      const edge = pick(["in", "out"]);
      const r = M.cutAway(e, t, Math.random() < 0.4 ? some : new Set(), edge);
      if (r) {
        next = r.edit;
        const v = M.seenAt(e, t);
        if (v && edge === "in" && r.t !== t && !sameSeen(seen(e, t + 0.001), seen(next, r.t + 0.001)) && !some.size) fail("Q shows another frame", next, { t, now: r.t });
        sameStep(e, next, "Q or W made a sound slip");
      }
    } else if (op === "remove") next = M.remove(e, some);
    else if (op === "close" && one) {
      const f = one;
      const r = M.removeAndClose(e, group);
      next = r.edit;
      const now = items(next);
      if ([...group].some((id) => now.has(id))) fail("removed and still there", next);
      if (now.size !== all.length - group.size && !early(e, r) && !shared(e)) fail("closing up lost something", next);
      for (const g of all) if (!group.has(g.item.id) && !early(e, r) && !shared(e) && (now.get(g.item.id).item.inS !== g.item.inS || now.get(g.item.id).item.outS !== g.item.outS)) fail("closing up cut something", next, g);
      const pics = all.filter((x) => x.kind === "video" && group.has(x.item.id));
      if (pics.length === 1) {
        const p = pics[0];
        const len = p.item.outS - p.item.inS;
        for (const c of e.video[p.track].items) if (!group.has(c.id) && !near(now.get(c.id).item.start, c.start >= p.item.start ? c.start - len : c.start, 1e-5)) fail("its own track didn't close", next, { c, f });
      }
      for (const x of M.soundsOf(e)) if (x.path === "s.mp3" && !x.link && pics.length && !group.has(x.id) && x.start < Math.min(...pics.map((p) => p.item.start)) && now.get(x.id).item.start !== x.start) fail("a song that began earlier moved", next, x);
      sameStep(e, next, "closing up made a sound slip");
    } else if (op === "gap" || op === "gaps") {
      const kind = pick(["video", "video", "audio"]);
      const i = int(e[kind].length);
      const gs = M.gapsOf(e[kind][i]);
      if (gs.length) {
        const g = pick(gs);
        const r = op === "gap" ? M.closeGap(e, kind, i, g) : M.closeAllGaps(e, kind, i);
        next = r.edit;
        if (kind === "video" && op === "gap" && M.gapsOf(next.video[i]).length !== gs.length - 1) fail("the gap didn't close", next, g);
        if (kind === "video" && op === "gaps" && M.gapsOf(next.video[i]).length) fail("a gap is left", next);
        if (M.everything(next).length !== all.length && !early(e, r) && !shared(e)) fail("closing a gap lost something", next);
        sameStep(e, next, "closing a gap made a sound slip");
      }
    } else if (op === "black") {
      const r = M.closeBlack(e);
      next = r.edit;
      // The part he marked is the same footage as before, only without the black.
      if (!r.stayed.length && !shared(e) && (e.markIn != null || e.markOut != null)) {
        const [was, now] = [footage(M.markedPart(e)), footage(M.markedPart(next))];
        const span = Math.min(e.markOut ?? 1e9, M.filmLength(e)) - (e.markIn ?? M.filmStart(e));
        if (span > 0.2 && was.reduce((n, x) => n + x[2] - x[1], 0) > 0.05 && (was.length !== now.length || was.some((x, i) => x[0] !== now[i][0] || !near(x[1], now[i][1], 0.05) || !near(x[2], now[i][2], 0.05)))) fail("closing the gaps changed which footage the marks are round", next, { was, now, marks: [e.markIn, e.markOut, next.markIn, next.markOut] });
      }
      if (!r.stayed.length && M.blackIn(next).length && !e.video.some((t) => t.off)) fail("black is left", next, M.blackIn(next));
      if (M.everything(next).length !== all.length && !early(e, r) && !shared(e)) fail("closing the black lost something", next);
      sameStep(e, next, "closing the black made a sound slip");
    } else if (op === "unlink" && one) {
      next = M.unlink(e, group);
      if (M.withLinked(next, [one.item.id]).size !== 1) fail("still linked", next);
    } else if (op === "link") {
      next = M.link(e, some);
      if (M.slips(next).size > M.slips(e).size) fail("linked by hand and called slipped", next);
    } else if (op === "step") {
      for (const [id, x] of M.slips(e)) {
        if (id !== x.sound) continue;
        next = M.inStep(e, id);
        if (next !== e && M.slips(next).get(id)) fail("back in step and still slipped", next, x);
        break;
      }
    } else if (op === "bring" && one?.kind === "video") next = M.bringSound(M.remove(e, new Set([...group].filter((id) => id !== one.item.id))), one.item.id);
    else if (op === "paste" || op === "dup") {
      if (one) {
        const p = M.copyOf(pick(line.slice(-5)), some) ?? M.copyOf(e, some);
        const [at, to, aside] = [rnd(0, film), { video: int(3), audio: int(3) }, Math.random() < 0.5];
        const r = op === "dup" ? M.duplicate(e, group) : M.pasteInto(e, p, at, to, aside);
        next = r.edit;
        if (op === "paste" && !aside) {
          // Whatever it cuts away was announced, on every track it lands on.
          const said = M.covered(e, M.pastePuts(e, p, at, to)).reduce((n, g) => n + g.b - g.a, 0);
          const sum = (x, ids) => M.everything(x).reduce((n, f) => n + (ids && ids.has(f.item.id) ? 0 : f.item.outS - f.item.inS), 0);
          const lost = sum(e) - sum(next, new Set(r.ids));
          if (lost > 0.081 * 6 + said) fail("a paste covered more than it said", next, { lost, said });
        }
        const now = items(next);
        if (r.ids.some((id) => !now.has(id))) fail("pasted and not there", next, r.ids);
        if (op === "dup" && r.ids.length !== group.size) fail("not everything was duplicated", next);
        sameStep(e, next, "pasting made a sound slip");
      }
    } else if (op === "share" && M.clipsOf(e).length) {
      // One sound under two pictures: only the picture is cut, and one half goes a track up.
      const c = pick(M.clipsOf(e));
      const two = M.cutAt(e, Math.round((c.start + (c.outS - c.inS) * rnd(0.2, 0.8)) * 60) / 60, new Set([c.id]));
      const half = pick(M.clipsOf(two).filter((x) => x.link && x.link === c.link));
      next = half && Math.random() < 0.7 ? M.move(two, new Set([half.id]), { dt: 0, tracks: 1, held: half.id }) : two;
      if (half) for (const m of moments(e)) if (!sameHeard(heardAt(e, m), heardAt(next, m))) fail("lifting half a picture changed the sound", next, { m });
    } else if (op === "track") {
      const x = pick([...e.video, ...e.audio]);
      next = pick([() => M.addTrack(e, pick(["video", "audio"])), () => M.patchTrack(e, x.id, { off: !x.off }), () => M.patchTrack(e, x.id, { gain: pick([0.5, 1]) }), () => M.dropEmptyTracks(e)])();
      if (Math.random() < 0.4) {
        const v = pick(e.video);
        next = M.dropTrack(e, v.id);
        if (next !== e) {
          // Only what was on it goes, and the sound only it had.
          const now = items(next);
          for (const t of e.video)
            if (t !== v) for (const c of t.items) if (JSON.stringify([c.start, c.inS, c.outS]) !== JSON.stringify([now.get(c.id)?.item.start, now.get(c.id)?.item.inS, now.get(c.id)?.item.outS])) fail("a clip of another track went with it", next, c);
          for (const m of moments(e)) {
            const stays = e.audio.flatMap((t) => (t.off ? [] : t.items.filter((s) => s.volume * (t.gain ?? 1) > 0.001 && m >= s.start && m < M.endOf(s) && (!s.link || !v.items.some((c) => c.link === s.link) || e.video.some((o) => o !== v && o.items.some((c) => c.link === s.link && m >= c.start && m < M.endOf(c))))).map((s) => `${s.path} ${(s.inS + m - s.start).toFixed(2)}`)));
            const got = heardAt(next, m).map((h) => `${h[0]} ${h[1].toFixed(2)}`);
            if (stays.some((x) => !got.some((g) => g.split(" ")[0] === x.split(" ")[0] && near(+g.split(" ")[1], +x.split(" ")[1], 0.011)))) fail("a sound another picture has went with the track", next, { m, stays, got });
          }
        }
      }
      if (!next.video.length || !next.audio.length) fail("no track left", next);
    } else if (op === "patch") next = M.patchSound(M.patch(e, Math.random() < 0.5 ? "all" : some, { cropX: Math.random() }), some, { volume: pick([0, 0.5, 1]), fadeIn: pick([0, 0, 0.5, 3]), fadeOut: pick([0, 0, 1, 6]) });
    else if (op === "short" && Math.random() < 0.4) {
      const [path, d] = pick([["b.mp4", 36.5], ["a.mp4", 30.08], ["c.mp4", 18.99]]);
      next = M.setDuration(e, path, d);
      // The file is a few frames shorter than it said: that must not leave a flash of black.
      if (M.blackIn(next).length > M.blackIn(e).length) fail("a shorter file left black between two clips", next, { was: M.blackIn(e), now: M.blackIn(next) });
      for (let i = 0; i < e.video.length; i++) {
        const joints = (x) => x.video[i].items.filter((c, k, all) => k && near(c.start, M.endOf(all[k - 1]), 1e-5)).length;
        if (joints(next) < joints(e)) fail("two clips that touched don't any more", next, { track: i });
      }
      // And nothing but its own clips changes, not even its place.
      for (const f of all) { const n = items(next).get(f.item.id)?.item; if (f.kind === "video" ? n.start !== f.item.start : n && n.start !== f.item.start) fail("a shorter file moved something", next, f); }
      sameStep(e, next, "a shorter file made a sound slip");
    }
    else if (op === "marks") {
      next = M.setMark(M.setMark(e, "in", rnd(0, film)), "out", rnd(0, film));
      const part = M.markedPart(next);
      check(part, 0.001);
      const a = next.markIn ?? M.filmStart(next);
      if (part.part) sameAsWindow(next, part, part.part.a, part.part.b);
      for (const m of moments(part)) if (m < M.filmLength(part) && !sameSeen(seen(part, m), seen(next, m + a)) && Math.min(next.markOut ?? 1e9, M.filmLength(next)) - a >= M.MIN_S) fail("the marked part is another film", part, { m, a, b: next.markOut });
    }
    if (k % 9 === 4) {
      // The film to export: starts with a picture, and is what is seen from there.
      const film = M.wholeFilm(next);
      const from = M.filmStart(next);
      check(film, 0.001);
      const first = M.pictures(film)[0];
      if (first && !first.clip && next.markIn == null && M.pictures(film).some((p) => p.clip) && M.filmLength(next) - from >= M.MIN_S) fail("the film starts black", film);
      if (Math.abs(M.filmLength(film) - (M.filmLength(next) - from)) > 0.002 && M.filmLength(next) - from >= M.MIN_S) fail("the whole film has another length", film, { from });
      for (const m of moments(film)) if (m < M.filmLength(film) && !sameSeen(seen(film, m), seen(next, m + from))) fail("the whole film is another film", film, { m, from });
      // Heard alike too, its last fade included: the export plays `film`, the window `next`.
      if (M.filmLength(next) - from >= M.MIN_S) {
        for (const m of moments(film)) if (m < M.filmLength(film) - 0.02 && !sameHeard(heardAt(film, m), heardAt(next, m + from))) fail("the whole film sounds different", film, { m, from, want: heardAt(next, m + from), got: heardAt(film, m) });
        sameAsWindow(next, film, film.part?.a ?? 0, film.part?.b ?? M.filmLength(next));
        const ends = (x) => M.voices(x).filter((v) => v.fadeOut && v.at + v.outS - v.inS > M.filmLength(x) - 0.002).map((v) => `${v.path} ${v.fadeOut}`).sort().join();
        if (ends(film) !== ends(next)) fail("the export ends without the fade the window plays", film, { window: ends(next), export: ends(film), from });
      }
    }
    check(next);
    h.push(next, "", k * 5000);
    if (next !== e) line.push(next);
    e = next;
    if (k % 6 === 5) {
      const back = M.mend(JSON.parse(JSON.stringify(e)));
      if (JSON.stringify(brief(back)) !== JSON.stringify(brief(e))) fail("saving and opening changed the film", back);
    }
  }
  // Undo walks back through exactly the same edits, redo forward again.
  for (let i = line.length - 2; i >= 0; i--) if (h.undo() !== line[i]) fail("undo went somewhere else", line[i]);
  if (h.undo()) fail("undo past the beginning", e);
  for (let i = 1; i < line.length; i++) if (h.redo() !== line[i]) fail("redo went somewhere else", line[i]);
  base = null;
  oldFilm();
}

// A film from before opens as the same film: what each moment showed and what it
// sounded like is worked out from the old file by the old rules.
function oldFilm() {
  trail = ["an old film"];
  const c = () => { const t = take().clip; const { start: _, ...rest } = t; return { ...rest, volume: pick([0, 0.5, 1, 1]) }; };
  const clips = Array.from({ length: 1 + int(6) }, c);
  const len = clips.reduce((n, x) => n + x.outS - x.inS, 0);
  const at = (t) => { let s = 0; for (const x of clips) { const l = x.outS - x.inS; if (t < s + l) return { x, s }; s += l; } return null; };
  const covers = [];
  for (let t = rnd(0, len / 2); t < len && covers.length < 3; ) {
    const u = at(t);
    const v = { ...c(), volume: pick([0, 0, 0, 0.7]) };
    covers.push({ ...v, anchor: u.x.id, at: t - u.s, from: t });
    t += v.outS - v.inS + rnd(0, 4);
  }
  const songs = Math.random() < 0.6 ? [{ id: M.newId(), path: "s.mp3", name: "s", start: rnd(0, 5), inS: rnd(0, 20), outS: 60, duration: 180, volume: 0.8, fadeOut: 1 }] : [];
  const o = { clips, covers, songs, shape: "wide", clipSound: pick([0, 0.3, 1, 1]) };
  const e = M.loadOld({ v: 2, edit: JSON.parse(JSON.stringify(o)) });
  check(e);
  if (!near(M.filmLength(e), len, 1e-4)) fail("the old film has another length", e, { len, now: M.filmLength(e) });
  for (let k = 0; k < 60; k++) {
    const t = rnd(0, len);
    const u = at(t);
    const edge = [...covers.flatMap((x) => [x.from, x.from + x.outS - x.inS]), u.s, u.s + u.x.outS - u.x.inS];
    if (edge.some((x) => Math.abs(x - t) < 0.05)) continue;
    const cover = covers.find((x) => t >= x.from && t < x.from + x.outS - x.inS);
    const want = cover ? [cover.path, cover.inS + t - cover.from] : [u.x.path, u.x.inS + t - u.s];
    if (!sameSeen(want, seen(e, t))) fail("the old film shows something else", e, { t, want, got: seen(e, t), o });
    const loud = [];
    if (!u.x.still) loud.push([u.x.path, u.x.inS + t - u.s, u.x.volume * o.clipSound]);
    if (cover && !cover.still) loud.push([cover.path, cover.inS + t - cover.from, cover.volume * o.clipSound]);
    for (const x of songs) if (t >= x.start && t < x.start + x.outS - x.inS) loud.push([x.path, x.inS + t - x.start, x.volume]);
    const wantLoud = loud.filter((x) => x[2] > 0.001);
    if (!sameHeard(wantLoud, heardAt(e, t))) fail("the old film sounds different", e, { t, wantLoud, got: heardAt(e, t), o });
  }
}
// The one before that: free positions on three tracks, the lowest on top, holes closed.
for (let s = 0; s < 500; s++) {
  trail = ["v1"];
  const v1 = { v: 1, clips: Array.from({ length: 1 + int(6) }, () => { const c = take().clip; return { ...c, start: rnd(0, 40), lane: int(3) }; }), audio: [], preset: "reels", adjustments: M.NEUTRAL, look: null, lookIntensity: 1, keepSourceAudio: true };
  const e = M.loadOld(v1);
  check(e);
  if (e.video[1].items.length || M.gapsOf(e.video[0]).length) fail("the first old film isn't one line", e);
}
console.log(`ok: ${sessions} sessions, ${steps} changes`, JSON.stringify(did));
