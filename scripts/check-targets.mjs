// Which photos a mark, an edit or a delete goes to. THE rule: only to what shows as
// selected on screen, or to the photo you are on. Random sessions (select, filter,
// mark, Ctrl+click, fold, open a folder, a job ending) are played against place.ts
// and stacks.ts, and after every step what an action would go to is compared with
// what the grid shows.
//   node scripts/check-targets.mjs [seed]
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import ts from "typescript";

const read = (path) => readFileSync(new URL(`../src/${path}`, import.meta.url), "utf8");
const load = (path) => {
  const js = ts.transpileModule(read(path), { compilerOptions: { module: "ESNext", target: "ES2022" } }).outputText;
  return import(`data:text/javascript,${encodeURIComponent(js)}`);
};
const { aimedAt, isPicked, only, Place, reach, section, these, toggle } = await load("lib/place.ts");
const { coverOf, expandTargets, findStacks, unitsOf } = await load("lib/stacks.ts");

let seed = Number(process.argv[2] ?? 1);
const rnd = () => {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  return seed / 2 ** 32;
};
const upTo = (n) => Math.floor(rnd() * n);
const chance = (p) => rnd() < p;

// ── a disk ──────────────────────────────────────────────────────────────────
let serial = 0;
const KIND = { nef: "raw", mp4: "video" };
const file = (dir, name) => ({ path: `${dir}/${name}`, name, ext: name.split(".").pop().toLowerCase(), kind: KIND[name.split(".").pop().toLowerCase()] ?? "image", flag: null, rating: 0, n: serial++, order: rnd() });
/** Single photos, RAW and JPEG, bursts, edits, videos with parts and exported clips,
 *  an album by number. */
function shoot(dir) {
  const out = [];
  const shots = new Map();
  const add = (name, ms) => {
    const f = file(dir, name);
    out.push(f);
    if (ms) shots.set(f.path, { make: "a", model: "b", taken: Math.floor(ms / 1000), taken_ms: ms % 1000 });
  };
  for (let k = 0, n = 3 + upTo(14); k < n; k++) {
    const id = `${k}x${serial}`;
    const t = 1e9 + serial * 60_000;
    const what = upTo(6);
    if (what === 0) (add(`R${id}.NEF`, t), add(`R${id}.JPG`, t));
    else if (what === 1) for (let i = 0; i < 3 + upTo(4); i++) add(`B${id}_${i}.JPG`, t + i * 200);
    else if (what === 2) (add(`E${id}.jpg`, t), add(`E${id}_crop.jpg`), chance(0.5) && add(`E${id}_ig.jpg`));
    else if (what === 3) {
      add(`V${id}.mp4`), add(`V${id}_sub1.mp4`);
      const video = out.at(-2).path;
      // Clips FoxCull exported from it: with it on screen, but no action on it goes to them.
      for (let i = 0; i < upTo(3); i++) (add(`Fun ${id} ${i}.mp4`), (out.at(-1).clip_of = video));
    }
    else if (what === 4) for (let i = 1; i < 4; i++) add(`Album${id}-${i}.jpg`);
    else add(`S${id}.JPG`, t);
  }
  return { files: out, shots };
}

// ── the library, as +page.svelte and stack-view.svelte.ts put it together ───
function library() {
  const disk = { A: shoot("A"), B: shoot("B") };
  const s = { dir: "A", items: [], loading: false, filter: "all", sort: "name", allFolded: chance(0.7), flipped: new Set(), c: { at: 0, picked: new Set(), anchor: null }, view: [], by: new Map() };
  const folded = (st) => s.allFolded !== s.turned.has(st.stack);
  const filesOf = (t) => {
    const st = s.by.get(t.path);
    return st && folded(st) ? st.items : [t];
  };
  const place = new Place(filesOf);
  const passes = (f) => s.filter === "all" || (s.filter === "undecided" ? !f.flag : s.filter === "stars" ? f.rating > 0 : f.flag === s.filter);
  /** The tiles on screen. */
  const lay = () => {
    const base = s.items.filter(passes).sort((a, b) => (s.sort === "name" ? (a.path < b.path ? -1 : 1) : a.order - b.order));
    const all = findStacks(unitsOf(s.items, new Set()), disk[s.dir].shots);
    s.turned = new Set(all.filter((st) => (s.allFolded ? st.entries.some((e) => s.flipped.has(e.path)) : st.entries.every((e) => s.flipped.has(e.path)))));
    s.by = new Map();
    for (const stack of all) {
      const items = stack.entries.map((e) => base.find((f) => f.path === e.path)).filter(Boolean);
      if (items.length > 1) for (const it of items) s.by.set(it.path, { stack, items });
    }
    s.view = base.flatMap((f) => {
      const st = s.by.get(f.path);
      if (!st) return [f];
      if (st.items[0] !== f) return [];
      return folded(st) ? [coverOf(st.items, st.stack.kinds[0] === "Burst")] : st.items;
    });
  };
  const reviewing = () => s.filter !== "all";
  /** Something changed: the page's $effect.pre. */
  const settle = () => {
    lay();
    s.c = place.changed(s.c, s.view, reviewing()).choice;
  };
  const choose = (c) => {
    s.fresh = false;
    s.c = c;
    place.chose(c, s.view);
  };
  /** What an action goes to: actionTargets. */
  const targets = () => {
    if (s.loading) return [];
    const on = new Set(aimedAt(s.view, s.c, filesOf).map((t) => t.path));
    return expandTargets(s.items.filter((i) => on.has(i.path)), (p) => {
      const st = s.by.get(p);
      return st && { folded: folded(st), items: st.items };
    });
  };
  const land = (again, path) => {
    s.items = [...disk[s.dir].files];
    if (!again) (s.flipped = new Set()), (s.fresh = true); // the top stays the top until something is chosen
    lay();
    s.c = place.opened(s.c, s.view, { again, path, reviewing: reviewing() });
    s.loading = false;
  };
  land(false);
  return { disk, s, filesOf, folded, settle, choose, targets, land };
}

// ── a session ───────────────────────────────────────────────────────────────
const paths = (list) => list.map((f) => f.path).sort();
/** The files a tile means to an action. */
const meant = (files) => files.filter((f) => !files.some((v) => v.path === f.clip_of));
let steps = 0;
let marked = 0;
function session() {
  const L = library();
  const { s } = L;
  const log = [];
  /** The rule, read off the screen. */
  const look = () => {
    const to = paths(L.targets());
    if (s.loading) return assert.deepEqual(to, [], `loading: ${log}`);
    if (!s.view.length) return assert.deepEqual(to, [], `nothing on screen: ${log}`);
    const lit = s.view.filter((t) => isPicked(t, s.c.picked, L.filesOf));
    const here = s.view[s.c.at];
    assert(here, `you are on a photo: ${log}`);
    assert(lit.includes(here), `the photo you are on shows as selected: ${log}`);
    const seen = new Set(s.view.flatMap((t) => L.filesOf(t)).map((f) => f.path));
    for (const p of s.c.picked) assert(seen.has(p), `${p} is selected and not on screen: ${log}`);
    assert.deepEqual(to, paths((lit.length > 1 ? lit : [here]).flatMap((t) => meant(L.filesOf(t)))), `an action goes to what is lit: ${log}`);
  };
  /** Every file behind what is lit. */
  const under = () => new Set(s.view.filter((t) => isPicked(t, s.c.picked, L.filesOf)).flatMap((t) => paths(L.filesOf(t))));
  look();
  for (let k = 0; k < 40; k++) {
    steps++;
    const n = s.view.length;
    const i = upTo(n || 1);
    const before = paths(L.targets());
    const wasHere = s.view[s.c.at]?.path;
    const lit = paths(s.view.filter((t) => isPicked(t, s.c.picked, L.filesOf)));
    const what = upTo(17);
    log.push(what);
    if (s.loading || (n && what < 3)) {
      if (!s.loading) L.choose(only(s.view, i));
    } else if (n && what < 6) {
      const tile = s.view[i];
      const mine = paths(meant(L.filesOf(tile)));
      L.choose(toggle(s.view, s.c, i, L.filesOf));
      const to = paths(L.targets());
      if (!lit.includes(tile.path)) assert.deepEqual(to, [...new Set([...before, ...mine])].sort(), `Ctrl+click adds one: ${log}`);
      else if (lit.length > 1) assert.deepEqual(to, before.filter((p) => !mine.includes(p)), `Ctrl+click takes that one out: ${log}`);
      else assert.deepEqual(to, before, `the last one stays: ${log}`);
    } else if (n && what === 6) L.choose(reach(s.view, s.c, i, L.filesOf));
    else if (n && what === 7) {
      L.choose(reach(s.view, s.c, i, L.filesOf, true));
      const to = new Set(paths(L.targets()));
      assert(before.every((p) => to.has(p)), `Ctrl+Shift+click keeps the first range: ${log}`);
    } else if (n && what === 8) L.choose(chance(0.5) ? these(s.view, s.c, s.view.map((t) => t.path), L.filesOf) : section(s.view, s.c, i, 1 + upTo(5), chance(0.6), L.filesOf));
    else if (what === 9 || what === 10) {
      // A mark, held on the key once: what was lit, and nothing else.
      const all = L.disk[s.dir].files;
      const was = new Map(all.map((f) => [f.path, f.flag + f.rating]));
      const flag = [null, "pick", "reject"][upTo(3)];
      for (const f of L.targets()) chance(0.8) ? (f.flag = flag) : (f.rating = upTo(3));
      for (const f of all) if (was.get(f.path) !== f.flag + f.rating) (marked++, assert(before.includes(f.path), `marked unseen: ${log}`));
      L.settle();
    } else if (what === 11) {
      s.filter = ["all", "undecided", "pick", "reject", "stars", "all"][upTo(6)];
      L.settle();
      const seen = new Set(s.view.flatMap((t) => L.filesOf(t)).map((f) => f.path));
      const left = lit.filter((p) => seen.has(p));
      if (left.length && !(s.fresh && lit.length < 2)) assert(left.every((p) => under().has(p)), `what is still there of a selection stays: ${log}`);
    } else if (what === 12) {
      s.sort = s.sort === "name" ? "date" : "name";
      L.settle();
      if (!s.fresh || lit.length > 1) assert.deepEqual(paths(L.targets()), before, `sorting changes nothing: ${log}`);
    } else if (what === 13) {
      // O on a stack, or all of them.
      const st = s.by.get(wasHere);
      if (st && chance(0.8)) for (const e of st.stack.entries) L.folded(st) === s.allFolded ? s.flipped.add(e.path) : s.flipped.delete(e.path);
      else (s.flipped = new Set()), (s.allFolded = !s.allFolded);
      L.settle();
    } else if (what === 14) {
      // Another folder: clicked, then read.
      s.loading = true;
      look();
      s.dir = s.dir === "A" ? "B" : "A";
      const asked = chance(0.5) ? L.disk[s.dir].files[0].path : null;
      L.land(false, asked);
      const found = s.view.findIndex((t) => L.filesOf(t).some((f) => f.path === asked));
      const at = Math.max(0, found);
      s.fresh = found < 0;
      assert.deepEqual([s.c.at, s.c.picked.size], [s.view.length ? at : 0, s.view.length ? 1 : 0], `another folder: on the photo asked for, or the top: ${log}`);
    } else if (what === 15) {
      // A job ends: new files, the same folder again.
      const open = [...s.by.values()].filter((st) => !L.folded(st)).flatMap((st) => paths(st.items));
      const d = L.disk[s.dir];
      const more = shoot(s.dir);
      if (chance(0.6)) (d.files.push(...more.files.slice(0, 3)), more.shots.forEach((v, p) => d.shots.set(p, v)));
      L.land(true);
      if (n) assert.deepEqual(paths(L.targets()), before, `a job that ends leaves the selection: ${log}`);
      if (n) assert.equal(s.view[s.c.at]?.path, wasHere, `and you where you are: ${log}`);
      const now = new Set([...s.by.values()].filter((st) => L.folded(st)).flatMap((st) => paths(st.items)));
      assert(open.every((p) => !now.has(p)), `and an open stack open: ${log}`);
    } else if (what === 16) {
      // Files go: the selected ones, or some others (from outside).
      const gone = new Set(chance(0.6) ? before : paths(s.items.filter(() => chance(0.2))));
      const open = [...s.by.values()].filter((st) => !L.folded(st)).flatMap((st) => paths(st.items)).filter((p) => !gone.has(p));
      L.disk[s.dir].files = L.disk[s.dir].files.filter((f) => !gone.has(f.path));
      if (!L.disk[s.dir].files.length) L.disk[s.dir] = shoot(s.dir);
      L.land(true);
      const to = paths(L.targets());
      const left = lit.filter((p) => !gone.has(p));
      assert(to.every((p) => !gone.has(p)));
      if (left.length) assert(left.every((p) => under().has(p)), `the rest of the selection stays: ${log}`);
      const now = new Set([...s.by.values()].filter((st) => L.folded(st)).flatMap((st) => paths(st.items)));
      assert(open.every((p) => !now.has(p)), `an open burst stays open when its first frame goes: ${log}`);
    }
    look();
  }
}
const SESSIONS = 1000;
for (let k = 0; k < SESSIONS; k++) session();

// ── the page uses it, and only it ───────────────────────────────────────────
const page = read("routes/+page.svelte");
const writes = page.match(/(?<!let )\b(activeIndex|selected|selectionAnchor) = (?!=)/g) ?? [];
assert.equal(writes.length, 3, `only setChoice writes what is selected, found: ${writes}`);
const held = page.indexOf("if (e.repeat) return;", page.indexOf("From here on marks"));
for (const mark of ["rate(Number(e.key))", "label(LABEL_BY_DIGIT", 'flag("reject"); return', 'flag("pick"); return', "unset(); return"]) {
  const at = page.indexOf(mark, page.indexOf("function onKey"));
  assert(held > 0 && at > held, `a key that is held marks once: ${mark}`);
}
console.log(`ok: ${SESSIONS} sessions, ${steps} steps, ${marked} marks, none on a photo that wasn't lit`);
