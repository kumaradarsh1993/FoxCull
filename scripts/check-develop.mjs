// Develop and the photo export, as far as they decide which settings go where:
// "As previous" from another folder, undo of "Auto for many", an export that starts
// before the last edit is saved, and two exports at once.
//   node scripts/check-develop.mjs
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import assert from "node:assert/strict";
import ts from "typescript";
import { compileModule } from "svelte/compiler";

// The real modules, compiled as the app does, with an `api` made here.
const out = new URL("../node_modules/.check-develop/", import.meta.url);
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
for (const name of ["develop-session.svelte", "photo-export.svelte", "saves.svelte", "frame"]) {
  const src = readFileSync(new URL(`../src/lib/${name}.ts`, import.meta.url), "utf8");
  let js = ts.transpileModule(src, { compilerOptions: { module: "ESNext", target: "ESNext", verbatimModuleSyntax: false } }).outputText;
  if (name.endsWith(".svelte")) js = compileModule(js, { generate: "client", filename: name }).js.code;
  js = js.replace(/from "(?:\.|\$lib)\/([a-z-]+(?:\.svelte)?)"/g, 'from "./$1.mjs"');
  writeFileSync(new URL(`${name}.mjs`, out), js);
}
writeFileSync(new URL("api.mjs", out), "export const api = globalThis.api;");
writeFileSync(new URL("activity.svelte.mjs", out), "export const activity = globalThis.activity;");

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const db = new Map(); // the catalog
let down = false;
let hear = () => {};
globalThis.activity = { list: [], dismiss: (j) => activity.list.push(["gone", j]), setActions: (j, a) => activity.list.push(["done", j, a[0].run]), error: (j) => activity.list.push(["error", j]) };
globalThis.api = {
  developSet: async (paths, d) => {
    await wait(20);
    if (down) throw "locked";
    for (const p of paths) d ? db.set(p, d) : db.delete(p);
    hear({ paths, develop: d });
  },
  developGet: async (paths) => Object.fromEntries(paths.filter((p) => db.has(p)).map((p) => [p, db.get(p)])),
  onDevelopChanged: async (cb) => void (hear = cb),
  looksList: async () => [],
  catalogTrouble: async () => "it is in use",
  cancelJob: async () => {},
};
const { develop } = await import(new URL("develop-session.svelte.mjs", out));
const { saves } = await import(new URL("saves.svelte.mjs", out));
const { photoExport, choice } = await import(new URL("photo-export.svelte.mjs", out));
saves.root = () => "E:\\";
const undone = [];
develop.onundo = (e) => undone.push(e);
const photo = (path, kind = "image") => ({ path, kind, name: path, ext: kind === "raw" ? "nef" : "jpg", size: 1, mtime: 1, flag: null });
const exposure = (p) => db.get(p)?.exposure ?? 0;
const EXP = { key: "exposure", label: "Exposure", min: -5, max: 5, step: 0.05 };

{ // As previous, from a folder that isn't open any more
  const [a, b] = [photo("E:\\one\\a.jpg"), photo("E:\\two\\b.jpg")];
  await develop.learn([a.path]);
  develop.show(a);
  develop.slide(EXP, 1);
  db.set(b.path, { contrast: 7 });
  develop.show(null);
  await saves.settled();
  await develop.learn([b.path]);
  develop.show(b);
  assert.equal(develop.previous.path, a.path);
  develop.asPrevious([b.path]);
  await saves.settled();
  assert.deepEqual(db.get(b.path), { exposure: 1 }, "the settings of the photo before, not none");
}
{ // Auto for many: a photo worked on meanwhile keeps that, and undo leaves it alone
  const all = ["c", "d", "e"].map((n) => photo(`E:\\two\\${n}.jpg`));
  db.set(all[1].path, { contrast: 3 });
  await develop.learn(all.map((p) => p.path));
  api.developAuto = async (paths) => {
    const changed = paths.map((p) => ({ path: p, before: db.get(p) ?? null, after: { ...db.get(p), exposure: 0.5, auto: true } }));
    for (const c of changed) (db.set(c.path, c.after), hear({ paths: [c.path], develop: c.after }));
    await develop.write({ [all[0].path]: { exposure: 2 } }); // by hand, while it works on the others
    return { done: 3, changed, failed: [], cancelled: false };
  };
  undone.length = 0;
  await develop.autoMany(all.map((p) => p.path));
  assert.deepEqual(undone.map((u) => Object.keys(u.after)), [[all[1].path, all[2].path]], "only what still is as Auto left it");
  assert.deepEqual(undone[0].before[all[1].path], { contrast: 3 });
  assert.equal(develop.saved.get(all[0].path).exposure, 2);
}
{ // the photo on screen is being changed when the news of an older save comes
  const f = photo("E:\\two\\f.jpg");
  develop.show(f);
  develop.slide(EXP, 3);
  hear({ paths: [f.path], develop: { contrast: 1 } });
  assert.equal(develop.d.exposure, 3, "what is on screen stays");
  develop.save();
  await saves.settled();
  assert.equal(exposure(f.path), 3);
}
{ // an export waits for the last edit, and says so when it can't be saved
  const g = photo("E:\\two\\g.NEF", "raw");
  const seen = [];
  const finish = [];
  api.exportPhotos = (paths, options, job) => {
    seen.push([exposure(paths[0]), options.rejectOriginals]);
    return new Promise((r) => finish.push(() => r({ made: paths.map((p) => ({ from: p, to: `${p}.jpg` })), copied: 0, fromPreview: [], rejected: [], failed: [], skipped: 0, cancelled: false, bytes: 1, originalBytes: 1, job })));
  };
  develop.show(g);
  develop.slide(EXP, 1.5);
  photoExport.open([g]);
  choice.reject = true;
  const run = photoExport.run(() => {});
  assert.equal(photoExport.stage, "running");
  await saves.settled();
  await wait(5);
  assert.deepEqual(seen, [[1.5, true]], "with the edit made a moment ago");

  // A second one while that goes on in the background: each has its own result.
  const first = photoExport.job;
  photoExport.close();
  assert.equal(photoExport.running, 1);
  const two = [photo("E:\\two\\h.NEF", "raw"), photo("E:\\two\\i.NEF", "raw")];
  photoExport.open(two);
  assert.deepEqual([photoExport.stage, choice.reject], ["ask", false]);
  const run2 = photoExport.run(() => {});
  await wait(5);
  finish[0]();
  await run;
  assert.equal(photoExport.stage, "running", "the window still shows the second");
  assert.equal(photoExport.chosen.length, 2);
  photoExport.stop();
  finish[1]();
  await run2;
  assert.deepEqual([photoExport.stage, photoExport.outcome.asked, photoExport.running], ["done", 2, 0]);
  const see = activity.list.find((l) => l[0] === "done" && l[1] === first);
  see[2]();
  assert.deepEqual([photoExport.outcome.asked, photoExport.outcome.reject], [1, true], "See the result shows the first");

  down = true;
  develop.slide(EXP, 2.5);
  photoExport.open([g]);
  await photoExport.run(() => {});
  assert.equal(seen.length, 2, "nothing is exported without the edit");
  assert.match(photoExport.error, /couldn't be saved/);
  assert.equal(develop.dirty, false);
}
rmSync(out, { recursive: true, force: true });
console.log("ok: Develop and the export");
process.exit(0);
