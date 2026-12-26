/** Several folders open as one list: which ones a click leaves open, and the
 *  folder that holds them all. Pure, no imports: `scripts/check-library.mjs`
 *  runs it in CI. The Rust side of the same rules is `folders.rs`. */

const norm = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();

export const sameFolder = (a: string, b: string) => norm(a) === norm(b);

export function insideFolder(path: string, folder: string): boolean {
  const f = norm(folder);
  const p = norm(path);
  return p.length > f.length && p.startsWith(f) && (p[f.length] === "/" || f === "");
}

/** Is a file or folder at `path` (or right in it) part of what's open? */
export function shownIn(open: readonly string[], folder: string, subfolders: boolean): boolean {
  return open.some((d) => sameFolder(folder, d) || (subfolders && insideFolder(folder, d)));
}

interface Listed {
  readonly path: string;
  readonly kind: string;
  readonly flag: string | null;
  readonly missing?: boolean;
  /** Listed because it was made of this video, wherever it lies. */
  readonly clip_of?: string;
}
/** A clip that is listed with its video but lies in another folder. */
export function liesElsewhere(f: Pick<Listed, "path" | "clip_of">, open: readonly string[], subfolders: boolean): boolean {
  if (!f.clip_of) return false;
  const cut = Math.max(f.path.lastIndexOf("/"), f.path.lastIndexOf("\\"));
  return !shownIn(open, f.path.slice(0, cut), subfolders);
}
/** Which "Delete rejected" button takes this file; null = neither. One rule for
 *  the numbers on the buttons and for what they delete: only rejects that lie in
 *  the open folders, and videos never along with photos. */
export function deletedAs(f: Listed, open: readonly string[], subfolders: boolean): "photos" | "videos" | null {
  if (f.flag !== "reject" || f.missing || liesElsewhere(f, open, subfolders)) return null;
  return f.kind === "video" ? "videos" : "photos";
}

/** Without the folders that sit inside another one of them. */
export function topmost(dirs: readonly string[]): string[] {
  return dirs.filter((d, i) => !dirs.some((o, j) => (i !== j && insideFolder(d, o)) || (j < i && sameFolder(d, o))));
}

/** Ctrl+click: in if it was out, out if it was in. The last one stays. */
export function toggleFolder(open: readonly string[], path: string): string[] {
  const rest = open.filter((d) => !sameFolder(d, path));
  if (rest.length === open.length) return [...open, path];
  return rest.length ? rest : [...open];
}

/** Shift+click: every row the sidebar shows from the last one clicked to this
 *  one. `rows` is what's visible, top to bottom. With subfolders shown, a
 *  folder inside another picked one adds nothing, so it isn't counted. */
export function folderRange(rows: readonly string[], from: string, to: string, subfolders: boolean): string[] {
  const a = rows.findIndex((r) => sameFolder(r, from));
  const b = rows.findIndex((r) => sameFolder(r, to));
  if (a < 0 || b < 0) return [to];
  const picked = rows.slice(Math.min(a, b), Math.max(a, b) + 1);
  return subfolders ? topmost(picked) : picked;
}

/** The deepest folder that holds all of `dirs`, spelled as the first one is. */
export function commonFolder(dirs: readonly string[]): string {
  if (dirs.length < 2) return dirs[0] ?? "";
  const first = dirs[0];
  let end = first.length;
  for (const d of dirs.slice(1)) {
    let i = 0;
    let slash = 0;
    const a = first.toLowerCase();
    const b = d.toLowerCase();
    const isSep = (c: string | undefined) => c === "/" || c === "\\";
    while (i < a.length && i < b.length && (a[i] === b[i] || (isSep(a[i]) && isSep(b[i])))) {
      if (isSep(a[i])) slash = i;
      i++;
    }
    // Stopped in the middle of a name, or at the end of one of the two.
    const whole = (i === a.length && (i === b.length || isSep(b[i]))) || (i === b.length && isSep(a[i]));
    end = Math.min(end, whole ? i : slash);
  }
  const out = first.slice(0, end);
  // A drive's own folder keeps its slash: "P:\", "/".
  return /^[A-Za-z]:$/.test(out) || out === "" ? first.slice(0, end + 1) : out;
}
