// The rules the photo grid's layout must never break, over random folders.
//   node scripts/check-grid-layout.mjs
import { readFileSync } from "node:fs";
import ts from "typescript";

const src = readFileSync(new URL("../src/lib/grid-layout.ts", import.meta.url), "utf8");
const js = ts.transpileModule(src, { compilerOptions: { module: "ESNext", target: "ES2022" } }).outputText;
const { layoutGrid, lineOf, itemBeside } = await import(`data:text/javascript,${encodeURIComponent(js)}`);

const SHAPES = [1.5, 1.5, 1.5, 4 / 3, 16 / 9, 16 / 9, 2 / 3, 3 / 4, 9 / 16, 1, 2.8, 0.5];
const pick = (a) => a[Math.floor(Math.random() * a.length)];
let runs = 0;
let tall = 0;
let lines = 0;
const fail = (why, o) => {
  console.error("FAILED:", why, JSON.stringify({ ...o, aspects: o.aspects && [...o.aspects].slice(0, 40) }).slice(0, 900));
  process.exit(1);
};
for (; runs < 4000; runs++) {
  const sections = Math.random() < 0.2 ? null : [];
  let count = 0;
  if (sections) {
    const nested = Math.random() < 0.5;
    for (let m = 0; m < 1 + Math.random() * 6; m++) {
      const days = Array.from({ length: nested ? 1 + Math.floor(Math.random() * 7) : 1 }, () => 1 + Math.floor(Math.random() ** 3 * 60));
      const total = days.reduce((a, b) => a + b, 0);
      sections.push({ label: `m${m}`, count: total, level: 1, cellCount: nested ? 0 : total, size: nested || Math.random() < 0.5 ? "title" : "day" });
      if (nested) for (const d of days) sections.push({ label: `d${d}`, count: d, level: 2, cellCount: d, size: "day" });
      count += total;
    }
  } else count = Math.floor(Math.random() * 200);
  const o = {
    count,
    aspects: Math.random() < 0.3 ? null : Float64Array.from({ length: count }, () => pick(SHAPES)),
    sections,
    width: 300 + Math.random() * 3400,
    row: 90 + Math.random() * 420,
    gap: 6,
    lineGap: 14,
    caption: Math.random() < 0.3 ? 19 : 0,
  };
  const l = layoutGrid(o);
  let next = 0;
  let bottom = -Infinity;
  for (const line of l.lines) {
    if (line.from !== next || line.to <= line.from) fail("every item once, in order", o);
    next = line.to;
    if (line.y < bottom + o.lineGap - 0.01) fail("lines overlap", o);
    bottom = line.y + line.h;
    let right = -Infinity;
    for (let i = line.from; i < line.to; i++) {
      if (l.x[i] < right + o.gap - 0.01) fail("tiles overlap", o);
      right = l.x[i] + l.w[i];
      if (Math.abs(l.y[i] - line.y) > 0.01 || Math.abs(l.h[i] - line.h) > 0.01) fail("tile leaves its line", o);
      if (Math.abs(l.w[i] / (l.h[i] - o.caption) - (o.aspects ? o.aspects[i] : 1)) > 1e-6) fail("a photo is out of shape", o);
      if (lineOf(l.lines, i) !== l.lines.indexOf(line)) fail("lineOf", o);
    }
    if (right > o.width + 0.5) fail("wider than the window", o);
    if (l.x[line.from] < 0) fail("starts outside", o);
    lines++;
    if (line.h > o.row * 1.6) tall++;
  }
  if (next !== count) fail("items missing", o);
  if (sections && l.heads.length !== sections.length) fail("a heading is missing", o);
  for (const a of l.heads) {
    if (a.w < 60 || a.x + a.w > o.width + 0.5) fail("a heading doesn't fit", { ...o, a });
    for (const line of l.lines) if (line.y < a.y + a.h - 8.01 && line.y + line.h > a.y + 0.01) fail("a heading covers photos", o);
    for (const b of l.heads) if (a !== b && a.y === b.y && a.x < b.x && a.x + a.w > b.x) fail("headings overlap", o);
  }
  if (!o.aspects && new Set(l.lines.map((q) => q.h.toFixed(2))).size > 1) fail("squares of different sizes", o);
  // Down then up again comes back to the same line.
  if (count > 1) {
    const i = Math.floor(Math.random() * count);
    const goal = l.x[i] + l.w[i] / 2;
    const down = itemBeside(l, i, 1, goal);
    if (down !== i && itemBeside(l, down, -1, goal) !== i) fail("down then up moved sideways", o);
  }
}
console.log(`ok: ${runs} folders, ${lines} lines, ${((tall / lines) * 100).toFixed(1)} % more than 1.6x the wanted height`);
