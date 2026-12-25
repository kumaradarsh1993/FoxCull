/** Copies that came back from Google Photos, and the original of each when it is
 *  among the files being viewed. Pure, no imports: `scripts/check-library.mjs`
 *  runs it in CI.
 *
 *  Deleting is decided on this, so it never guesses. Two files are "the same
 *  shot" only on evidence that a burst, a counter that started again at
 *  DSC_0001, or an edited version can't fake; anything weaker is said as what it
 *  is ("a file with the same name") and never counts as an original. */

export interface CopyFile {
  path: string;
  name: string;
  kind: string;
  ext: string;
  size: number;
}

/** What the file itself says (`cameras.rs`). */
export interface ShotInfo {
  make: string;
  model: string;
  taken: number | null;
  taken_ms: number | null;
}

/** Why a file counts as a Google copy: a folder it sits in, or the note
 *  (JSON) that Google's Takeout wrote beside it. */
export type GoogleSign = { folder: string } | { note: true };

/** The folder that says "Google Photos", from a path; "" when none does. */
export function googleFolder(path: string): string {
  const parts = path.split(/[\\/]/);
  parts.pop();
  return parts.find((p) => /^(takeout|google photos|google takeout)$/i.test(p)) ?? "";
}

export function googleSign(path: string, noted: ReadonlySet<string>): GoogleSign | null {
  const folder = googleFolder(path);
  if (folder) return { folder };
  return noted.has(path) ? { note: true } : null;
}

/** A name taken apart: the shot's own name, and what editing or copying added.
 *  "20210619_144556-01", "IMG_1-edited", "x~2" are versions; "(1)" is a copy. */
export function stemOf(name: string): { base: string; edited: boolean } {
  let s = name.replace(/\.[^.]*$/, "").toLowerCase();
  s = s.replace(/ ?\(\d+\)$/, "");
  const cut = s.replace(/(-edited|-bearbeitet|-effects|-collage|-animation|-motion|-pano|~\d+|-0\d|_edited)+$/, "");
  return cut && cut !== s ? { base: cut, edited: true } : { base: s, edited: false };
}

/** Phones name a photo by its date and second: such a name is itself a
 *  capture time ("20231107_101926", "IMG_20161101_120241"). */
export function stampOf(base: string): string | null {
  const m = /(?:^|[^0-9])((?:19|20)\d{2}[01]\d[0-3]\d)[_-]?([0-2]\d[0-5]\d[0-5]\d)(?![0-9])/.exec(base);
  return m ? m[1] + m[2] : null;
}

export type MatchReason =
  /** Another name, but the same instant to the millisecond and the same camera
   *  (or the same second, and a name that only gained a prefix). */
  | "time"
  /** Same name, and the same second recorded in both files. */
  | "name-time"
  /** Same name, which itself holds the date and second. */
  | "name-stamp";

export interface Original<F extends CopyFile> {
  file: F;
  reason: MatchReason;
  /** The other file is no bigger than the Google copy: it may be the worse one,
   *  so the copy is not safe to delete. */
  smaller: boolean;
}

export type CopyMatch<F extends CopyFile> =
  | { state: "original"; original: Original<F> }
  /** The Google file is an edited version of a shot that is here. */
  | { state: "edited"; file: F }
  /** Only the name matches; nothing says it is the same shot. */
  | { state: "same-name"; file: F }
  /** Same camera, same second, another name: may be the next shot of a burst. */
  | { state: "same-second"; file: F }
  | { state: "none" };

const isVideo = (f: CopyFile) => f.kind === "video";
const cameraOf = (s: ShotInfo | undefined) => (s ? `${s.make}|${s.model}`.toLowerCase() : "|");

/** Every Google copy among `files`, with what is known about its original.
 *  One pass to index, one to match: about 30 ms for 20,000 files. */
export function matchCopies<F extends CopyFile>(
  files: readonly F[],
  isGoogle: (f: F) => boolean,
  shotOf: (f: F) => ShotInfo | undefined,
  cameraName: (s: ShotInfo) => string = (s) => cameraOf(s),
): Map<string, CopyMatch<F>> {
  const copies: F[] = [];
  const byStem = new Map<string, F[]>();
  const byTime = new Map<string, F[]>();
  const push = (m: Map<string, F[]>, k: string, f: F) => {
    const l = m.get(k);
    if (l) l.push(f);
    else m.set(k, [f]);
  };
  /** Two shots of one camera in one second share this key. */
  const timeKey = (f: F) => {
    const s = shotOf(f);
    return s?.taken != null && s.model ? `${isVideo(f) ? "v" : "p"}|${s.taken}|${cameraName(s)}` : null;
  };
  for (const f of files) {
    if (isGoogle(f)) {
      copies.push(f);
      continue;
    }
    push(byStem, stemOf(f.name).base, f);
    const k = timeKey(f);
    if (k) push(byTime, k, f);
  }

  const out = new Map<string, CopyMatch<F>>();
  for (const g of copies) out.set(g.path, match(g));
  return out;

  function match(g: F): CopyMatch<F> {
    const name = stemOf(g.name);
    const shot = shotOf(g);
    const named = (byStem.get(name.base) ?? []).filter((f) => isVideo(f) === isVideo(g));
    const found: Original<F>[] = [];
    let edited: F | null = null;
    let weak: F | null = null;

    for (const f of named) {
      const s = shotOf(f);
      const other = stemOf(f.name);
      const bothTimed = shot?.taken != null && s?.taken != null;
      // The files say different moments or different cameras: the name is a
      // coincidence (a counter that started again), not evidence.
      if (bothTimed && shot!.taken !== s!.taken) continue;
      if (shot?.model && s?.model && cameraName(shot) !== cameraName(s)) continue;
      if (burstDiffers(shot, s)) continue;
      const reason: MatchReason | null = bothTimed ? "name-time" : stampOf(name.base) ? "name-stamp" : null;
      if (!reason) weak ??= f;
      else if (other.edited !== name.edited || (name.edited && stem(f) !== stem(g))) edited ??= f;
      else found.push({ file: f, reason, smaller: smallerThan(f, g) });
    }

    // Another name for the same camera and second. A burst has several of those,
    // so it takes the milliseconds, or a name that was only given a prefix, to
    // call it the same shot.
    let near: F | null = null;
    if (!found.length && !edited) {
      const k = timeKey(g);
      for (const f of k ? (byTime.get(k) ?? []) : []) {
        const s = shotOf(f);
        if (burstDiffers(shot, s)) continue;
        const other = stemOf(f.name);
        const sure = (shot!.taken_ms != null && s!.taken_ms === shot!.taken_ms) || renamed(name.base, other.base);
        if (!sure) near ??= f;
        else if (name.edited || other.edited) edited ??= f;
        else found.push({ file: f, reason: "time", smaller: smallerThan(f, g) });
      }
    }

    if (found.length) {
      // The best one to show: not the smaller, then the same type, then the biggest.
      found.sort((a, b) => Number(a.smaller) - Number(b.smaller) || Number(b.file.ext === g.ext) - Number(a.file.ext === g.ext) || b.file.size - a.file.size);
      return { state: "original", original: found[0] };
    }
    if (edited) return { state: "edited", file: edited };
    if (near) return { state: "same-second", file: near };
    if (weak) return { state: "same-name", file: weak };
    return { state: "none" };
  }
}

const stem = (f: CopyFile) => f.name.replace(/\.[^.]*$/, "").replace(/ ?\(\d+\)$/, "").toLowerCase();

/** One name is the other with something put in front ("20150621-IMG_1826"). */
function renamed(a: string, b: string): boolean {
  const [short, long] = a.length < b.length ? [a, b] : [b, a];
  return short.length >= 8 && long.endsWith(short);
}

function burstDiffers(a: ShotInfo | undefined, b: ShotInfo | undefined): boolean {
  return a?.taken != null && a.taken === b?.taken && a.taken_ms != null && b.taken_ms != null && a.taken_ms !== b.taken_ms;
}

/** A RAW is never the lesser file, whatever it weighs. */
function smallerThan(f: CopyFile, g: CopyFile): boolean {
  return f.kind !== "raw" && f.size < g.size;
}

/** The Google copies that are safe to delete because the original is here. */
export function hasOriginal(m: CopyMatch<CopyFile> | undefined): boolean {
  return m?.state === "original" && !m.original.smaller;
}

/** The evidence, in words, for the info panel. */
export function reasonText(r: MatchReason): string {
  if (r === "time") return "same moment, same camera";
  if (r === "name-time") return "same name, same second";
  return "same name, which holds the date and second";
}
