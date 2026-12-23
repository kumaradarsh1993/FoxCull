// Where every photo and every heading goes in the grid. Pure arithmetic, so it
// can be checked without a browser (scripts/check-grid-layout.mjs).
//
// Photos keep their own shape and fill each line edge to edge, the lines coming
// out close to one height. Short sections (a day with three photos, a month with
// two such days) share a line with their neighbours, each under its own heading,
// so a sparse folder doesn't become a column of headings beside empty space.

export interface GridSection {
  label: string;
  /** Small print after the label: "212 photos · 14 videos". */
  note?: string;
  count: number;
  level?: 1 | 2;
  /** Photos placed directly under this heading; 0 for a parent whose
   *  subsections hold them. Absent = `count`. */
  cellCount?: number;
  /** A large heading (month, folder…) or a quiet one (a day). */
  size?: "title" | "day";
  /** Shown on the timeline at the right edge, when there is room. */
  tick?: string;
}

/** One line of photos: items `from` up to, not including, `to`. */
export interface Line { y: number; h: number; from: number; to: number }
export interface Heading { key: string; section: number; x: number; y: number; w: number; h: number; start: number; n: number }
export interface GridLayout {
  x: Float64Array;
  y: Float64Array;
  w: Float64Array;
  h: Float64Array;
  lines: Line[];
  heads: Heading[];
  height: number;
}

export interface GridOptions {
  count: number;
  /** Width over height per item; null = every tile a square. */
  aspects: ArrayLike<number> | null;
  sections: GridSection[] | null;
  width: number;
  /** Wanted line height (natural shapes) or smallest tile side (squares). */
  row: number;
  gap: number;
  lineGap: number;
  /** Added under every photo, outside its shape (a file name). */
  caption?: number;
}

const HEAD = { title: 62, day: 42 };
/** Room for "Fri, 26 Dec 2026" over a single narrow photo. */
const MIN_CLUSTER = { title: 230, day: 150 };
const CLUSTER_GAP = 26;
const BLOCK_GAP = 48;

export function layoutGrid(o: GridOptions): GridLayout {
  const { count, aspects, width, gap, lineGap, caption = 0 } = o;
  const x = new Float64Array(count);
  const y = new Float64Array(count);
  const w = new Float64Array(count);
  const h = new Float64Array(count);
  const lines: Line[] = [];
  const heads: Heading[] = [];
  const W = Math.max(1, width);
  let row = o.row;
  if (!aspects) {
    const cols = Math.max(1, Math.floor((W + gap) / (row + gap)));
    row = (W - gap * (cols - 1)) / cols;
  }
  const shape = (i: number) => (aspects ? aspects[i] : 1);
  let top = 0;

  /** Photos [a, b) on one line of height `lh`, starting at `left`. */
  const place = (a: number, b: number, left: number, lh: number) => {
    for (let i = a; i < b; i++) {
      x[i] = left;
      y[i] = top;
      h[i] = lh + caption;
      w[i] = shape(i) * lh;
      left += w[i] + gap;
    }
  };

  /** A section with lines of its own. */
  const fill = (a: number, b: number) => {
    let i = a;
    let last = row;
    while (i < b) {
      let sum = 0;
      let k = i;
      let lh = Infinity;
      while (k < b) {
        sum += shape(k);
        k++;
        lh = (W - gap * (k - i - 1)) / sum;
        if (lh <= row + 0.01) break;
      }
      if (lh > row + 0.01) {
        // The last line: as tall as the one above it, and only stretched to the
        // edge when that is no visible change.
        lh = aspects && lh <= last * 1.12 ? lh : last;
      } else if (k - i > 1) {
        // Is the line closer to the wanted height without its last photo?
        const less = sum - shape(k - 1);
        const taller = (W - gap * (k - i - 2)) / less;
        if (taller / row < row / lh) {
          k--;
          lh = taller;
        }
        last = lh;
      } else {
        last = Math.min(row, lh);
      }
      place(i, k, 0, lh);
      lines.push({ y: top, h: lh + caption, from: i, to: k });
      top += lh + caption + lineGap;
      i = k;
    }
  };

  // A block is what can share a line with others: a section, or a parent with
  // all its subsections when those fit side by side (a month with three days).
  type Part = { section: number; a: number; b: number; sum: number };
  type Block = { parent: number; parts: Part[] };
  const size = (n: number) => o.sections![n].size ?? (o.sections![n].level === 2 ? "day" : "title");
  const partWidth = (p: Part, lh: number) =>
    Math.max(MIN_CLUSTER[size(p.section)], p.sum * lh + gap * (p.b - p.a - 1));
  const blockWidth = (b: Block, lh: number) =>
    Math.max(
      b.parent >= 0 ? MIN_CLUSTER.title : 0,
      b.parts.reduce((t, p) => t + partWidth(p, lh), CLUSTER_GAP * (b.parts.length - 1)),
    );
  const between = (b: Block) => (b.parent >= 0 || size(b.parts[0].section) === "title" ? BLOCK_GAP : CLUSTER_GAP);
  const bandWidth = (blocks: Block[], lh: number) =>
    blocks.reduce((t, b, i) => t + blockWidth(b, lh) + (i ? between(b) : 0), 0);
  const alike = (a: Block, b: Block) => a.parent >= 0 === b.parent >= 0 && size(a.parts[0].section) === size(b.parts[0].section);

  /** Blocks waiting to go side by side on one line. */
  let band: Block[] = [];
  const flush = () => {
    if (!band.length) return;
    let lh = row;
    // Nearly full: grow it to the edge. Squares keep the size they have.
    if (aspects && band.length > 1 && bandWidth(band, row) > W * 0.8) {
      while (lh < row * 1.25 && bandWidth(band, lh * 1.01) <= W) lh *= 1.01;
    }
    const parentH = band[0].parent >= 0 ? HEAD.title - 8 : 0;
    const headH = HEAD[size(band[0].parts[0].section)];
    const photosAt = top + parentH + headH;
    const start = top;
    let left = 0;
    for (const [n, b] of band.entries()) {
      if (n) left += between(b);
      const end = n === band.length - 1 ? W : left + blockWidth(b, lh);
      if (b.parent >= 0) {
        const a = b.parts[0].a;
        heads.push({ key: `h${b.parent}`, section: b.parent, x: left, y: start, w: end - left, h: HEAD.title, start: a, n: b.parts[b.parts.length - 1].b - a });
      }
      let at = left;
      for (const [k, p] of b.parts.entries()) {
        const pw = partWidth(p, lh);
        heads.push({ key: `h${p.section}`, section: p.section, x: at, y: start + parentH, w: k === b.parts.length - 1 ? end - at : pw, h: headH, start: p.a, n: p.b - p.a });
        top = photosAt;
        place(p.a, p.b, at, lh);
        at += pw + CLUSTER_GAP;
      }
      left += blockWidth(b, lh);
    }
    const last = band[band.length - 1].parts;
    lines.push({ y: photosAt, h: lh + caption, from: band[0].parts[0].a, to: last[last.length - 1].b });
    top = photosAt + lh + caption + lineGap;
    band = [];
  };
  /** Put a block on the current line if it belongs there; false = it needs its own. */
  const joins = (b: Block): boolean => {
    if (blockWidth(b, row) > W * 0.75) return false;
    if (band.length && (!alike(band[0], b) || bandWidth([...band, b], row) > W)) flush();
    band.push(b);
    return true;
  };

  if (!o.sections) {
    fill(0, count);
  } else {
    let i = 0;
    const part = (n: number): Part => {
      const cells = Math.max(0, Math.min(o.sections![n].cellCount ?? o.sections![n].count, count - i));
      let sum = 0;
      for (let k = i; k < i + cells; k++) sum += shape(k);
      i += cells;
      return { section: n, a: i - cells, b: i, sum };
    };
    const place1 = (p: Part) => {
      if (joins({ parent: -1, parts: [p] })) return;
      flush();
      heads.push({ key: `h${p.section}`, section: p.section, x: 0, y: top, w: W, h: HEAD[size(p.section)], start: p.a, n: p.b - p.a });
      top += HEAD[size(p.section)];
      fill(p.a, p.b);
    };
    for (let n = 0; n < o.sections.length; n++) {
      if (o.sections[n].cellCount !== 0) {
        place1(part(n));
        continue;
      }
      const parent = n;
      const parts: Part[] = [];
      while (n + 1 < o.sections.length && o.sections[n + 1].level === 2) parts.push(part(++n));
      if (!parts.length || joins({ parent, parts })) continue;
      flush();
      heads.push({ key: `h${parent}`, section: parent, x: 0, y: top, w: W, h: HEAD.title, start: parts[0].a, n: parts[parts.length - 1].b - parts[0].a });
      top += HEAD.title - 8; // its first subsection sits close under it
      for (const p of parts) place1(p);
      flush(); // the next month starts on a line of its own
    }
    flush();
  }
  return { x, y, w, h, lines, heads, height: Math.max(0, top - lineGap) };
}

/** First line whose bottom edge is at or below `y`. */
export function lineAt(lines: Line[], y: number): number {
  let lo = 0;
  let hi = lines.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].y + lines[mid].h < y) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

/** The line holding item `i`. */
export function lineOf(lines: Line[], i: number): number {
  let lo = 0;
  let hi = lines.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].to <= i) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

/** The item above (-1) or below (+1) item `i`, nearest to `goalX`. */
export function itemBeside(l: GridLayout, i: number, dir: 1 | -1, goalX: number): number {
  const line = l.lines[lineOf(l.lines, i) + dir];
  if (!line) return i;
  let best = line.from;
  for (let k = line.from; k < line.to; k++) {
    if (Math.abs(l.x[k] + l.w[k] / 2 - goalX) < Math.abs(l.x[best] + l.w[best] / 2 - goalX)) best = k;
  }
  return best;
}
