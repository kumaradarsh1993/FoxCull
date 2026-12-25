// Ctrl+Z after files were moved: the list of steps goes by path, so it has to
// follow a file to its new place. (It didn't: undoing a star after a move wrote
// the old mark to the old path, and the file in its new place kept the star.)

/** From → to. Windows doesn't tell upper from lower case, nor `\` from `/`. */
export interface Moved {
  from: string;
  to: string;
}
const bare = (p: string) => p.replace(/^\\\\\?\\/, "");
export const plainPath = (p: string) => bare(p).replace(/\\/g, "/").toLowerCase();
/** As the library writes paths: without the `\\?\` the backend answers with. */
export const bareMoves = (files: readonly Moved[]): Moved[] => files.map((f) => ({ from: bare(f.from), to: bare(f.to) }));

/** The place each path has now. `null` when none of them moved. */
export function renamer(files: readonly Moved[]): ((path: string) => string) | null {
  if (!files.length) return null;
  const to = new Map(files.map((f) => [plainPath(f.from), bare(f.to)]));
  return (p) => to.get(plainPath(p)) ?? p;
}

interface Step {
  kind: string;
  path?: string;
  before?: unknown;
  after?: unknown;
  files?: Moved[];
}

/** The files a step is about, where they are now. */
export function filesOf(step: Step | undefined): string[] {
  if (!step) return [];
  if (step.kind === "marks") return (step.before as { path: string }[]).map((s) => s.path);
  if (step.kind === "develop") return Object.keys(step.before as object);
  if (step.kind === "cuts") return [step.path!];
  return step.files?.map((f) => f.to) ?? [];
}

/** A step with its paths brought up to date. The same object when it is about
 *  none of the files. */
export function followed<T extends Step>(step: T, now: (path: string) => string): T {
  let touched = false;
  const at = (p: string) => {
    const q = now(p);
    if (q !== p) touched = true;
    return q;
  };
  const list = (l: unknown) => (l as { path: string }[]).map((s) => ({ ...s, path: at(s.path) }));
  const byPath = (o: unknown) => Object.fromEntries(Object.entries(o as object).map(([p, v]) => [at(p), v]));
  let next: T = step;
  if (step.kind === "marks") next = { ...step, before: list(step.before), after: list(step.after) };
  else if (step.kind === "develop") next = { ...step, before: byPath(step.before), after: byPath(step.after) };
  else if (step.kind === "cuts") next = { ...step, path: at(step.path!) };
  else if (step.kind === "move") next = { ...step, files: step.files!.map((f) => ({ from: f.from, to: at(f.to) })) };
  return touched ? next : step;
}

/** Files that go back, by the folder each came from, with the name each had. */
export function wayBack(files: readonly Moved[]): { dir: string; paths: string[]; names: string[] }[] {
  const out = new Map<string, { dir: string; paths: string[]; names: string[] }>();
  for (const f of files) {
    const cut = Math.max(f.from.lastIndexOf("/"), f.from.lastIndexOf("\\"));
    // `E:\a.jpg` lies in `E:\`, not in `E:`.
    const dir = bare(f.from.slice(0, cut)).replace(/^([a-z]:)$/i, "$1\\") || "/";
    const key = plainPath(dir);
    const to = out.get(key) ?? { dir, paths: [], names: [] };
    to.paths.push(f.to);
    to.names.push(f.from.slice(cut + 1));
    out.set(key, to);
  }
  return [...out.values()];
}
