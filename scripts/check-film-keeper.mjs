// Is a film ever lost when it can't be saved? The rule in src/lib/edit/keeper.ts
// against a disk that fails, is slow, or comes back, in thousands of random
// orders: change, save, open another film, close the window.
//   node scripts/check-film-keeper.mjs [sessions]
import { readFileSync } from "node:fs";
import ts from "typescript";

const js = ts.transpileModule(readFileSync(new URL("../src/lib/edit/keeper.ts", import.meta.url), "utf8"), { compilerOptions: { module: "ESNext", target: "ES2022" } }).outputText;
const { Keeper, PAUSES } = await import(`data:text/javascript,${encodeURIComponent(js)}`);

let trail = [];
const fail = (why, more) => {
  console.error("FAILED:", why, "\nafter:", trail.slice(-12).join(" > "), "\n", more ?? "");
  process.exit(1);
};
// Node ends without a word when everything waits for something that never comes.
let finished = false;
process.on("exit", () => finished || process.exitCode || fail("it waits for ever"));
const tick = () => new Promise((r) => setImmediate(r));

/** A window with one film open, and a disk that does as it's told. */
function world() {
  const w = { disk: new Map(), by: new Map(), works: true, full: false, slow: false, waiting: [], said: [], waits: 0, film: null };
  w.keeper = new Keeper({
    save: async (id, json) => {
      if (w.slow) await new Promise((r) => w.waiting.push(r));
      else await tick();
      if (!w.works) throw new Error("disk");
      w.disk.set(id, json);
    },
    put: (d) => (w.full ? false : (w.by.set(d.id, d.json), true)),
    wait: async () => void (w.waits++, await tick()),
    done: (d, newest) => void (newest && w.by.delete(d.id)),
    failed: (d, why, open) => w.said.push({ id: d.id, open }),
  });
  w.doc = () => (w.film && w.film.clips ? { id: w.film.id, json: JSON.stringify(w.film), core: [w.film.edit, w.film.name] } : null);
  w.open = (id, film) => ((w.film = film ?? { id, clips: 0, name: "", t: 0, edit: {} }), w.keeper.begin(id));
  w.change = () => (w.film = { ...w.film, clips: w.film.clips + 1, edit: {} });
  /** Is what is in the window somewhere it will be found again? */
  w.found = (f) => [w.disk.get(f.id), w.by.get(f.id)].some((j) => j && JSON.parse(j).clips === f.clips && JSON.parse(j).name === f.name);
  return w;
}

// The one that cost everything: the very first save fails, then "All films".
{
  const w = world();
  w.open("a");
  w.change();
  w.works = false;
  await w.keeper.keep(w.doc());
  if (w.keeper.safe(w.doc())) fail("called safe after a first save that failed");
  if (await w.keeper.settle(w.doc)) fail("lets go of a film that was never saved");
  if (w.waits !== 2 * PAUSES.length) fail("not tried again as often as it should", w.waits);
  w.works = true;
  if (!(await w.keeper.settle(w.doc)) || !w.found(w.film)) fail("doesn't save it once the disk is back");
}
// On its way isn't in its file.
{
  const w = world();
  w.open("a");
  w.change();
  w.slow = true;
  void w.keeper.keep(w.doc());
  await tick();
  if (w.keeper.safe(w.doc())) fail("called safe while the save is still running");
  // The window closes now: it is put by.
  if (!w.keeper.leave(w.doc()) || !w.found(w.film)) fail("a close in the middle of a save loses it");
}
// A name is as much his work as a clip.
{
  const w = world();
  w.open("a");
  w.change();
  await w.keeper.keep(w.doc());
  if (!w.keeper.safe(w.doc())) fail("a saved film isn't called safe");
  w.film = { ...w.film, name: "Beach" };
  if (w.keeper.safe(w.doc())) fail("a new name counts for nothing");
  w.film = { ...w.film, name: "" , t: 9 };
  if (!w.keeper.safe(w.doc())) fail("moving the playhead alone keeps a film open");
}

const sessions = Number(process.argv[2]) || 3000;
let left = 0;
let stayed = 0;
for (let s = 0; s < sessions; s++) {
  const w = world();
  const films = new Map();
  w.open("f0");
  let n = 0;
  trail = [];
  for (let k = 0; k < 25; k++) {
    const op = ["change", "change", "change", "move", "name", "save", "wait", "break", "mend", "slow", "answer", "another", "another", "close"][Math.floor(Math.random() * 14)];
    trail.push(op);
    if (op === "change") w.change();
    else if (op === "move") w.film = { ...w.film, t: Math.random() };
    else if (op === "name" && w.film.clips) w.film = { ...w.film, name: `n${k}` };
    else if (op === "save") void w.keeper.keep(w.doc());
    else if (op === "wait") for (let i = 0; i < 30; i++) await tick();
    else if (op === "break") w.works = false;
    else if (op === "mend") w.works = true;
    else if (op === "slow") w.slow = !w.slow;
    if (!w.slow || op === "answer") w.waiting.splice(0).forEach((r) => r());
    if (op === "another") {
      // "All films", then another one: only when it says so.
      w.slow = false;
      w.waiting.splice(0).forEach((r) => r());
      const was = w.film;
      if (await w.keeper.settle(w.doc)) {
        left++;
        if (was.clips && !w.found(was)) fail("a film was let go of and is nowhere", { was, disk: [...w.disk], by: [...w.by] });
        films.set(was.id, was);
        w.open(`f${++n}`);
      } else {
        stayed++;
        if (w.film !== was) fail("the film that has to stay changed");
      }
    } else if (op === "close") {
      const was = w.film;
      if (!w.keeper.leave(w.doc())) fail("couldn't be put by", was);
      // The page may live on for a moment, and die at any point of it.
      void w.keeper.keep(w.doc());
      for (let i = 0; i < 12; i++) {
        if (was.clips && !w.found(was)) fail("a closed window lost its film", { was, i, disk: [...w.disk], by: [...w.by] });
        if (i % 3 === 0) w.waiting.splice(0, 1).forEach((r) => r());
        await tick();
      }
    }
    // What was left before is still what it was.
    for (const f of films.values()) if (f.clips && !w.found(f)) fail("a film left earlier is gone or older", { f, disk: w.disk.get(f.id), by: w.by.get(f.id) });
  }
}
finished = true;
console.log(`ok: ${sessions} sessions; ${left} films left, ${stayed} had to stay because they couldn't be saved`);
