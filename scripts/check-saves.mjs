// Marks that can't be saved: tried again, then taken back to what is saved, and
// never written over a newer mark or into another drive's catalog.
//   node scripts/check-saves.mjs
import { readFileSync } from "node:fs";
import ts from "typescript";

const src = readFileSync(new URL("../src/lib/saves.svelte.ts", import.meta.url), "utf8");
const js = ts.transpileModule(src, { compilerOptions: { module: "ESNext", target: "ES2022" } }).outputText.replace(/import \{ api \} from "\$lib\/api";/, "");
globalThis.$state = (v) => v;
globalThis.api = { catalogTrouble: async () => "the drive is full" };
const db = { down: false, v: {}, tries: 0 };
const { Saves } = await import(`data:text/javascript,${encodeURIComponent(js)}`);

let ok = 0;
const eq = (a, b, what) => { const x = JSON.stringify(a), y = JSON.stringify(b); if (x !== y) { console.log("FAIL", what, x, "wanted", y); process.exitCode = 1; } else ok++; };
const make = () => {
  const s = new Saves();
  const items = { a: { path: "a", rating: 0, tags: [] }, b: { path: "b", rating: 0, tags: [] } };
  s.root = () => "E:\\";
  s.show = (to) => to.forEach((t) => (items[t.path][t.field] = t.value));
  const rate = (p, r) => { const was = items[p].rating; items[p].rating = r; return s.add("rating", [items[p]], [was], async (all) => { db.tries++; if (db.down) throw "database or disk is full"; for (const x of all) db.v[x] = r; }); };
  db.v = {}; db.down = false; db.tries = 0;
  return { s, items, rate };
};
{ // all well: in order
  const { s, items, rate } = make();
  const r = await Promise.all([rate("a", 1), rate("a", 4), rate("b", 2)]);
  eq([r, db.v, items.a.rating, s.trouble], [[true, true, true], { a: 4, b: 2 }, 4, null], "in order");
}
{ // a short hiccup: nobody notices
  const { s, items, rate } = make(); db.down = true; setTimeout(() => (db.down = false), 800);
  eq([await rate("a", 3), db.v.a, items.a.rating, s.trouble], [true, 3, 3, null], "hiccup");
}
{ // down: taken back to what is saved, also for the ones behind it
  const { s, items, rate } = make(); await rate("a", 2); db.down = true; const t0 = Date.now();
  const r = await Promise.all([rate("a", 5), rate("a", 1), rate("b", 3)]);
  eq([r, items.a.rating, items.b.rating, s.trouble.files, s.trouble.why], [[false, false, false], 2, 0, 2, "the drive is full"], "taken back");
  const took = Date.now() - t0; eq(took > 2000 && took < 6500, true, "after a few seconds " + took);
  // still down: Try again fails, and the marks are as saved
  await s.tryAgain(); eq([items.a.rating, items.b.rating, s.trouble.files, s.trouble.trying], [2, 0, 2, false], "still down");
  // back: Try again saves the last wish
  db.down = false; await s.tryAgain(); eq([items.a.rating, items.b.rating, db.v, s.trouble], [1, 3, { a: 1, b: 3 }, null], "again");
}
{ // a newer mark that gets through wins over the older one that failed
  const { s, items, rate } = make(); db.down = true; await Promise.all([rate("a", 5), rate("b", 4)]); db.down = false; await rate("a", 1);
  eq(s.trouble.files, 1, "the line stays, for the other"); await s.tryAgain(); eq([items.a.rating, db.v, s.trouble], [1, { a: 1, b: 4 }, null], "newer wins");
}
{ // a folder read again while marks are on their way: they win over what was read
  const { s, rate } = make(); let first = null; s.leaves = () => (first ??= db.tries); const early = rate("a", 1); eq(first, 0, "said before the first save goes out"); const ear = s.hear(); const late = rate("a", 4);
  eq(s.waiting, true, "something is on its way"); await Promise.all([early, late]); ear.stop(); await rate("b", 2); await s.settled();
  eq(ear.news.map((n) => [n.path, n.value]), [["a", 1], ["a", 4]], "what was marked meanwhile"); eq(s.waiting, false, "nothing is on its way any more");
}
{ // an export asks first whether the last change was saved
  const { s, rate } = make(); db.down = true; await rate("a", 5); eq([s.lost("rating", ["a"]), s.lost("rating", ["b"]), s.lost("develop", ["a"])], [true, false, false], "lost");
}
{ // the newer mark was the only one that failed: the line goes by itself
  const { s, rate } = make(); db.down = true; await rate("a", 5); db.down = false; await rate("a", 1); eq([s.trouble, db.v], [null, { a: 1 }], "over by itself");
}
{ // another drive is open: nothing is written into its catalog
  const { s, items, rate } = make(); db.down = true; await rate("a", 5); db.down = false; s.root = () => "F:\\"; const n = db.tries; await s.tryAgain();
  eq([db.tries, s.trouble.why, items.a.rating], [n, "open a folder on drive E: first", 0], "other drive"); s.forget(); eq(s.trouble, null, "left");
}
{ // other kinds of change: they go back their own way, and Try again brings them
  const { s, rate } = make(); const on = { a: { exposure: 1 } }; const backs = [];
  s.on("develop", (to) => to.forEach((t) => (on[t.path] = t.value))); s.tookBack = (to) => backs.push(to.length);
  const edit = (p, d) => { const was = on[p] ?? null; on[p] = d; return s.put("develop", [p], [d], [was], async (all) => { if (db.down) throw "locked"; for (const x of all) db.v[`edit ${x}`] = d; }); };
  db.down = true;
  eq([await edit("a", { exposure: 2 }), on.a, s.trouble.what, backs], [false, { exposure: 1 }, "edits", [1]], "an edit taken back");
  await rate("b", 4); eq([s.trouble.what, s.trouble.files], ["changes", 2], "an edit and a mark");
  db.down = false; await s.tryAgain();
  eq([on.a, db.v["edit a"], db.v.b, s.trouble, backs.length], [{ exposure: 2 }, { exposure: 2 }, 4, null, 2], "both saved after Try again");
}
{ // a drive that takes nothing: back at once, no waiting, no second line
  const { s } = make(); const on = { a: [1] }; s.blocked = () => true; const t0 = Date.now();
  s.on("segments", (to) => to.forEach((t) => (on[t.path] = t.value))); on.a = [1, 2];
  eq([await s.put("segments", ["a"], [[1, 2]], [[1]], async () => db.tries++), on.a, db.tries, s.trouble, Date.now() - t0 < 100], [false, [1], 0, null, true], "blocked");
}
{ // what is on its way is known, and forgotten once it is there
  const { s } = make(); let go; const first = s.put("segments", ["a"], [[1]], [[]], () => new Promise((r) => (go = r))); const second = s.put("segments", ["a"], [[1, 2]], [[1]], async () => {});
  eq([s.coming("segments", "a"), s.coming("segments", "b"), s.coming("rating", "a")], [[1, 2], undefined, undefined], "on its way");
  go(); await Promise.all([first, second]); await s.settled(); eq(s.coming("segments", "a"), undefined, "arrived");
}
console.log(ok, "checks passed");
