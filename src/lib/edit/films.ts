// The films this computer keeps (backend: films.rs), and what the library and
// the Edit window say to each other about the open one.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { emitTo, listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import type { ClipRef } from "../types";

/** A film in the list, read without opening it. */
export interface FilmHead {
  id: string;
  name: string;
  clips: number;
  seconds: number;
  /** Milliseconds since 1970. */
  edited: number;
  picture: string | null;
  pictured: number;
  paths: string[];
}

export const films = {
  list: () => invoke<{ films: FilmHead[]; open: string | null }>("films_list"),
  /** The film that is open, or was when Edit last closed. */
  now: () => invoke<FilmHead | null>("film_now").catch(() => null),
  setOpen: (id: string | null) => invoke<void>("film_set_open", { id }).catch(() => {}),
  load: (id: string) => invoke<unknown>("film_load", { id }),
  save: (id: string, json: string) => invoke<void>("film_save", { id, json }),
  /** The version kept from before (at least ten minutes older), and its time. */
  before: (id: string) => invoke<[unknown, number] | null>("film_before", { id }).catch(() => null),
  rename: (id: string, name: string) => invoke<void>("film_rename", { id, name }),
  delete: (id: string) => invoke<void>("film_delete", { id }),
  undelete: (id: string) => invoke<void>("film_undelete", { id }),
  /** Make its picture from this file. */
  picture: (id: string, path: string) => invoke<void>("film_picture", { id, path }).catch(() => {}),
  pictureSrc: (f: FilmHead) => (f.picture ? `${convertFileSrc(f.picture)}?${f.pictured}` : null),
  /** Size and time of each file that is there; also lets the window play them. */
  files: (paths: string[]) => invoke<({ size: number; mtime: number } | null)[]>("film_files", { paths }).catch(() => paths.map(() => null)),
  /** Where these went, if a catalog on a connected drive knows. */
  find: (lost: { path: string; size: number }[], letters: boolean) => invoke<(string | null)[]>("film_find", { lost, letters }).catch(() => lost.map(() => null)),
  /** Where a copy of each cut would really start (null: it can't be read). */
  copyStarts: (cuts: { path: string; in_s: number }[]) => invoke<(number | null)[]>("copy_starts", { cuts }),
  /** How loud it is along the way, 0..100, `wave_rate` times a second. */
  wave: (path: string) => invoke<{ wave: number[]; wave_rate: number }>("clip_wave", { path }),
  /** Files copied in Explorer since the last copy in FoxCull. */
  copied: () => invoke<(Omit<ClipRef, "ranges"> & { kind: ClipRef["kind"] })[]>("copied_files").catch(() => []),
  /** Point at a file that went missing. */
  pickFile: async (name: string): Promise<string | null> => {
    const ext = name.match(/\.([^.]+)$/)?.[1];
    const r = await openDialog({ title: `Where is ${name} now?`, directory: false, multiple: false, filters: ext ? [{ name, extensions: [ext.toLowerCase(), ext.toUpperCase()] }] : undefined });
    return typeof r === "string" ? r : null;
  },
};

// ── between the two windows ────────────────────────────────────────────────

/** The open film, as the library needs it: its chip and the marks on files. */
export interface FilmNow {
  id: string;
  name: string;
  clips: number;
  paths: string[];
}
/** What adding from the library did, said where the owner is looking. */
export interface FilmSaid {
  token: number;
  text: string;
  warn: boolean;
  /** What can still be done about it. */
  can: FilmDo["do"][];
}
/** A button under that message. */
export interface FilmDo {
  token: number;
  do: "undo" | "new" | "again";
}
export const DO_LABEL: Record<FilmDo["do"], string> = { undo: "Undo", new: "New film instead", again: "Add it again" };

interface Events {
  "film-now": FilmNow | null;
  "film-said": FilmSaid;
  "film-do": FilmDo;
  "film-files-moved": [string, string][];
}
export function tellFilm<K extends keyof Events>(to: "main" | "edit", event: K, payload: Events[K]) {
  void emitTo(to, event, payload).catch(() => {});
}
export function hearFilm<K extends keyof Events>(event: K, cb: (payload: Events[K]) => void): Promise<UnlistenFn> {
  return listen<Events[K]>(event, (e) => cb(e.payload));
}

/** Two spellings of one path. */
const norm = (p: string) => (/^[a-z]:/i.test(p) ? p.replace(/\\/g, "/").toLowerCase() : p);
export const samePath = (a: string, b: string) => a === b || norm(a) === norm(b);
export const pathKey = norm;

/** "2 days ago". */
export function ago(ms: number, now = Date.now()): string {
  const s = Math.max(0, (now - ms) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  const day = (t: number) => new Date(t).setHours(0, 0, 0, 0);
  const days = Math.round((day(now) - day(ms)) / 86_400_000);
  if (days === 0) return `${Math.floor(s / 3600)} h ago`;
  if (days === 1) return "yesterday";
  if (days < 14) return `${days} days ago`;
  const d = new Date(ms);
  return `${d.getDate()} ${d.toLocaleString("en", { month: "short" })}${d.getFullYear() === new Date(now).getFullYear() ? "" : ` ${d.getFullYear()}`}`;
}
export const runtime = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;

// ── a drag from the library, or from Explorer ──────────────────────────────

const fromOutside = (dt: DataTransfer | null) => !!dt && Array.from(dt.types).includes("Files") && !Array.from(dt.types).some((t) => t.startsWith("application/x-foxcull"));
/** Is this a drag of clips? Only the types can be read before the drop. */
export function isClipDrag(e: DragEvent): boolean {
  const types = Array.from(e.dataTransfer?.types ?? []);
  return types.includes("application/x-foxcull-clips") || types.includes("application/x-foxcull-paths") || types.includes("text/plain") || types.includes("Files");
}
/** What a drag over the window carries, while it's still in the air: what the
 *  library parked when it began. null = from Explorer, which doesn't say. */
export async function clipsDragged(e: DragEvent): Promise<ClipRef[] | null> {
  return fromOutside(e.dataTransfer) ? null : await api.stashGet<ClipRef[]>("drag").catch(() => null);
}

// A page isn't told where a dropped file is. WebView2 tells the program, given
// the file objects (backend: film_drops.rs).
type Webview = { postMessageWithAdditionalObjects?: (message: unknown, objects: ArrayLike<unknown>) => void };
let drops = 0;
const waiting = new Map<number, (files: ClipRef[]) => void>();
let hearing: Promise<UnlistenFn> | null = null;
async function fromExplorer(files: File[]): Promise<ClipRef[]> {
  const webview = (window as unknown as { chrome?: { webview?: Webview } }).chrome?.webview;
  if (!webview?.postMessageWithAdditionalObjects) throw new Error("Files can't be dropped here on this computer. Copy them there and paste them here.");
  hearing ??= listen<{ n: number; files: Omit<ClipRef, "ranges">[] }>("explorer-drop", (e) => waiting.get(e.payload.n)?.(e.payload.files.map((f) => ({ ...f, ranges: [] }))));
  await hearing;
  const n = ++drops;
  const got = await new Promise<ClipRef[]>((done, fail) => {
    const late = setTimeout(() => fail(new Error("Those files didn't arrive. Copy them in Explorer and paste them here.")), 8000);
    waiting.set(n, (list) => (clearTimeout(late), done(list)));
    webview.postMessageWithAdditionalObjects!(`foxcull-drop ${n}`, files);
  }).finally(() => waiting.delete(n));
  if (!got.length) throw new Error("Folders can't be dropped here. Open the folder and drag the clips in it.");
  const ranges = await api.videoRanges(got.filter((c) => c.kind === "video").map((c) => c.path)).catch(() => ({}) as Record<string, ClipRef["ranges"]>);
  return got.map((c) => ({ ...c, ranges: ranges[c.path] ?? [] }));
}

/** The clips a drop carries: the library's own list, else its paths, else the
 *  drag it parked in the backend (another window's drag can arrive with only
 *  plain text, depending on the webview). */
export async function clipsFromDrop(e: DragEvent): Promise<ClipRef[]> {
  const dt = e.dataTransfer;
  if (fromOutside(dt)) return fromExplorer(Array.from(dt!.files));
  const raw = dt?.getData("application/x-foxcull-clips");
  if (raw) {
    try {
      return JSON.parse(raw) as ClipRef[];
    } catch {
      /* fall through */
    }
  }
  const text = dt?.getData("application/x-foxcull-paths") || dt?.getData("text/plain") || "";
  const parked = await api.stashGet<ClipRef[]>("drag");
  let paths: string[] = [];
  try {
    paths = text.trim().startsWith("[") ? (JSON.parse(text) as string[]) : text.split(/\r?\n/).filter(Boolean);
  } catch {
    paths = [];
  }
  if (parked?.length && (!paths.length || paths.every((p) => parked.some((c) => c.path === p)))) return parked;
  return paths.map((path) => ({ path, name: path.split(/[\\/]/).pop() ?? path, kind: "video", ext: (path.match(/\.([^.]+)$/)?.[1] ?? "").toLowerCase(), mtime: 0, size: 0, ranges: [] }));
}
