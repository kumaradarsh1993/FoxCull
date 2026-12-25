// Who is in the photos being viewed. One store, so the sidebar, the filters, the
// info panel and the People page all say the same thing. (Same shape as
// `origins.svelte.ts`.)
//
// Opening a folder never waits for it: names arrive just after the grid. Nothing
// happens at all on a drive Faces isn't turned on for.
import { listen } from "@tauri-apps/api/event";
import { facesApi, type FacesStatus, type Person } from "$lib/faces";
import type { MediaItem } from "$lib/types";

/** With several people picked. "with" and "together" are one for a single one. */
export type PeopleHow = "any" | "together" | "only" | "without";
/** "known" = somebody with a name is in it; "unknown" = nobody with a name is. */
export type PeopleKnown = "all" | "known" | "unknown";
export type PeopleTab = "ask" | "new" | "everyone";

/** Who is in one file: people and groups, and how many faces have no name. */
type Entry = readonly [readonly number[], number];

const key = (rel: string) => rel.toLowerCase();
/** While faces are being found, who's in the open folder is read again this often. */
const AGAIN_MS = 20_000;

class People {
  status = $state.raw<FacesStatus | null>(null);
  /** Everyone on the drive, people with a name first. */
  everyone = $state.raw<Person[]>([]);
  /** The People page, and which part of it. */
  page = $state<PeopleTab | null>(null);
  /** Someone to show in the "Everyone" part. */
  focus = $state<number | null>(null);
  /** Rises with every change of names, for parts that ask the backend themselves. */
  version = $state(0);

  private files = $state.raw<MediaItem[]>([]);
  private dirs: string[] = [];
  private seen = $state.raw<ReadonlyMap<string, Entry>>(new Map());

  picked = $state.raw<ReadonlySet<number>>(new Set());
  how = $state<PeopleHow>("any");
  known = $state<PeopleKnown>("all");

  on = $derived(!!this.status?.on);
  private byId = $derived(new Map(this.everyone.map((p) => [p.id, p])));
  named = $derived(this.everyone.filter((p) => p.name));
  groups = $derived(this.everyone.filter((p) => !p.name));
  names = $derived(this.named.map((p) => p.name as string));

  nameOf(id: number): string {
    return this.byId.get(id)?.name ?? "Somebody";
  }
  person(id: number): Person | undefined {
    return this.byId.get(id);
  }

  // ── the open files ────────────────────────────────────────────────────────

  private entry(f: { rel: string }): Entry | undefined {
    return this.seen.get(key(f.rel));
  }

  /** People with a name among the open files, most photos first. */
  list = $derived.by(() => {
    const n = new Map<number, number>();
    for (const f of this.files) for (const id of this.entry(f)?.[0] ?? []) n.set(id, (n.get(id) ?? 0) + 1);
    // Somebody filtered on stays listed, or they couldn't be switched off here.
    for (const id of this.picked) if (!n.has(id)) n.set(id, 0);
    return [...n]
      .flatMap(([id, count]) => {
        const p = this.byId.get(id);
        return p?.name || (p && this.picked.has(id)) ? [{ ...p, count }] : [];
      })
      .sort((a, b) => b.count - a.count || (a.name ?? "").localeCompare(b.name ?? ""));
  });

  /** Open files whose faces haven't been looked for yet. */
  waiting = $derived.by(() => (this.on ? this.files.reduce((n, f) => n + (f.missing || this.entry(f) ? 0 : 1), 0) : 0));

  // ── filters ───────────────────────────────────────────────────────────────

  active = $derived((this.picked.size ? 1 : 0) + (this.known !== "all" ? 1 : 0));

  /** A click picks one person, or nobody again; with Ctrl or Cmd, one more. */
  pick(id: number, more = false) {
    const only = this.picked.size === 1 && this.picked.has(id);
    if (!more) {
      this.picked = only ? new Set() : new Set([id]);
    } else {
      const next = new Set(this.picked);
      if (!next.delete(id)) next.add(id);
      this.picked = next;
    }
    if (!this.picked.size) this.how = "any";
  }

  /** The files that pass, or the same array when nothing is filtered. A file not
   *  looked at yet never passes: nothing is known about it. */
  apply<T extends MediaItem>(items: T[]): T[] {
    if (!this.on || !this.active) return items;
    const { picked, how, known, byId } = this;
    const hasName = (id: number) => !!byId.get(id)?.name;
    return items.filter((i) => {
      const e = this.entry(i);
      if (!e) return false;
      const [who, others] = e;
      if (known === "known" && !who.some(hasName)) return false;
      if (known === "unknown" && who.some(hasName)) return false;
      if (!picked.size) return true;
      if (how === "any") return who.some((id) => picked.has(id));
      if (how === "without") return !who.some((id) => picked.has(id));
      if (![...picked].every((id) => who.includes(id))) return false;
      return how === "together" || (!others && who.every((id) => picked.has(id) || !hasName(id)));
    });
  }

  chips(): { key: string; label: string; clear: () => void }[] {
    const out = [];
    if (this.on && this.picked.size) {
      const names = [...this.picked].map((id) => this.nameOf(id));
      const list = names.length > 3 ? `${names.length} people` : names.join(this.how === "together" || this.how === "only" ? " + " : " or ");
      const label = this.how === "only" ? `Only ${list}` : this.how === "without" ? `Without ${list}` : list;
      out.push({ key: "people", label, clear: () => this.clearPicked() });
    }
    if (this.on && this.known !== "all") {
      out.push({ key: "known", label: this.known === "known" ? "People I know" : "Nobody I know", clear: () => (this.known = "all") });
    }
    return out;
  }

  private clearPicked() {
    this.picked = new Set();
    this.how = "any";
  }
  clear() {
    this.clearPicked();
    this.known = "all";
  }
  /** For putting a filter back later. */
  keep() {
    const { picked, how, known } = this;
    return () => {
      this.picked = picked;
      this.how = how;
      this.known = known;
    };
  }

  // ── pictures of faces ─────────────────────────────────────────────────────

  /** face -> address, null = the file is gone. */
  private shots = $state.raw<ReadonlyMap<number, string | null>>(new Map());
  private wanted = new Set<number>();
  private asked = new Set<number>();
  private asking = false;

  picture(face: number | null | undefined): string | null | undefined {
    return face == null ? null : this.shots.get(face);
  }
  /** Ask for a face's picture (many at once become one question). */
  want(face: number | null | undefined) {
    if (face == null || this.asked.has(face)) return;
    this.asked.add(face);
    this.wanted.add(face);
    if (!this.asking) {
      this.asking = true;
      setTimeout(() => void this.fetchPictures(), 16);
    }
  }
  private async fetchPictures() {
    while (this.wanted.size) {
      // The latest asked for are the ones on screen now.
      const some = [...this.wanted].slice(-24);
      for (const f of some) this.wanted.delete(f);
      const got = await facesApi.pictures(some).catch(() => some.map(() => null));
      const next = new Map(this.shots);
      some.forEach((f, i) => next.set(f, got[i]));
      this.shots = next;
    }
    this.asking = false;
  }

  // ── reading ───────────────────────────────────────────────────────────────

  private gen = 0;
  private looked = 0;
  private doneThen = -1;

  /** Folders were opened or read again. */
  async open(dirs: string[], files: MediaItem[], same: boolean) {
    this.files = files;
    this.dirs = dirs;
    const drive = this.status?.drive;
    if (!same) this.seen = new Map();
    await this.refresh();
    if (drive !== this.status?.drive) {
      // Another drive has its own people.
      this.clear();
      this.shots = new Map();
      this.asked.clear();
      this.wanted.clear();
    }
    await this.reload();
  }

  /** The status alone. */
  async refresh() {
    try {
      this.status = await facesApi.status();
    } catch {
      this.status = null; // an older backend, or a plain browser
    }
  }

  /** Names, and who is in the open files. */
  async reload() {
    const gen = ++this.gen;
    if (!this.on) {
      this.everyone = [];
      this.seen = new Map();
      return;
    }
    try {
      const nothing: Record<string, Entry> = {};
      const [everyone, view] = await Promise.all([facesApi.people(), this.dirs.length ? facesApi.view(this.dirs) : nothing]);
      if (gen !== this.gen) return;
      this.everyone = everyone;
      this.seen = new Map(Object.entries<Entry>(view).map(([rel, e]) => [key(rel), e] as const));
      // Joined with somebody, or named "not a person": gone from the filter too.
      const left = [...this.picked].filter((id) => this.byId.has(id));
      if (left.length < this.picked.size) this.picked = new Set(left);
      this.looked = performance.now();
      this.doneThen = this.status?.counts.done ?? -1;
      this.version++;
    } catch (e) {
      console.error("people", e);
    }
  }

  /** Listen to the backend. Returns the undo. */
  start(): () => void {
    let state: ReturnType<typeof setTimeout> | undefined;
    let change: ReturnType<typeof setTimeout> | undefined;
    const offs = [
      listen("faces-state", () => {
        state ??= setTimeout(async () => {
          state = undefined;
          await this.refresh();
          const s = this.status;
          if (s?.on && this.waiting && s.counts.done !== this.doneThen && performance.now() - this.looked > AGAIN_MS) void this.reload();
        }, 500);
      }),
      listen("faces-changed", () => {
        clearTimeout(change);
        change = setTimeout(async () => {
          await this.refresh();
          await this.reload();
        }, 250);
      }),
    ];
    return () => {
      clearTimeout(state);
      clearTimeout(change);
      for (const o of offs) void o.then((f) => f());
    };
  }
}

export const people = new People();

/** What Faces is doing, in a few words. "" = nothing. */
export function facesDoing(s: FacesStatus): string {
  const share = s.total ? ` ${Math.floor((s.done / s.total) * 100)} %` : "";
  if (s.paused) return s.counts.photos_left + s.counts.videos_left ? "Paused" : "";
  switch (s.phase) {
    case "download":
      return `Downloading${share}`;
    case "scan":
      return "Looking for new files";
    case "learn":
      return `Learning from Google Photos${share}`;
    case "look":
      return `Finding faces${share}`;
    case "gone":
      return "Waiting for the drive";
    case "error":
      return "Something went wrong";
    case "wait":
      return {
        battery: "Waiting: running on battery",
        "full-screen": "Waiting: a program fills the screen",
        graphics: "Waiting: the graphics card is in use",
        busy: "Goes on when you're away",
        export: "Waiting for an export",
      }[s.why ?? "busy"];
    default:
      return "";
  }
}

/** "about 3 hours", for what's left. */
export function fmtLeft(s: number): string {
  if (s < 90) return "about a minute";
  if (s < 5400) return `about ${Math.round(s / 60)} minutes`;
  if (s < 172_800) return `about ${Math.round(s / 3600)} hours`;
  return `about ${Math.round(s / 86_400)} days`;
}
