<script module lang="ts">
  /** What a drop, a paste or E brought, for the notice about it. */
  export type AddResult = {
    clips: number;
    segments: number;
    songs: number;
    photos: number;
    missing: number;
    other: number;
    paths: string[];
    /** Where they went, in words. */
    where: string;
    /** Take exactly these out again, whatever was done since. */
    undo: () => void;
  };
  export type Note = (text: string, o?: { warn?: boolean; action?: { label: string; run: () => void }; about?: string }) => void;
</script>

<script lang="ts">
  // The Edit window's studio. It holds the edit (every change goes through
  // `change`, so every change can be undone) and what is known about its files;
  // the picture, the timeline, the panel and the export sheet each have their
  // own component. Design: docs/design/edit-from-the-ground-up.md.
  import { onMount, untrack } from "svelte";
  import { api } from "$lib/api";
  import { loadVideoFilmstrip } from "$lib/thumbnail-loader";
  import type { BeatInfo, ClipRef, EditExportRequest, ExportNow, FilmstripInfo, MediaProbe } from "$lib/types";
  import {
    EMPTY,
    History,
    MIN_S,
    PLAIN,
    SHAPES,
    STILL_FILE,
    STILL_S,
    addCovers,
    addSong,
    clipAt,
    copyOf,
    dropIntoFilm,
    duplicate,
    filmLength,
    insertClips,
    lengthOf,
    liftToCover,
    nearestCut,
    newId,
    pasteInto,
    patch,
    patchSong,
    pictures,
    placeClips,
    placeCovers,
    placeSongs,
    remove,
    sameLook,
    setDuration,
    slipSong,
    split,
    trim,
    type Clip,
    type Edit,
    type Look,
    type Pieces,
    type ShapeId,
    type Song,
  } from "$lib/edit/model";
  import { baseName, difference, frameAspect, type Plan } from "$lib/edit/export";
  import { repath, type FileFacts, type Film } from "$lib/edit/film-file";
  import { clipsFromDrop, films, isClipDrag, runtime, samePath } from "$lib/edit/films";
  import { MOD, REVEAL, ZOOM, isMac } from "$lib/platform";
  import ContextMenu, { type MenuEntry } from "./ContextMenu.svelte";
  import EditExport from "./edit/EditExport.svelte";
  import ExportBar from "./edit/ExportBar.svelte";
  import EditFrame from "./edit/EditFrame.svelte";
  import EditPanel from "./edit/EditPanel.svelte";
  import EditTimeline, { type DropPlace } from "./edit/EditTimeline.svelte";

  let {
    start,
    name,
    named,
    exports,
    onexport,
    onstopexport,
    onchange,
    onview,
    onfilms,
    onrename,
    onlibrary,
    onsidebyside,
    onadded,
    onpaste,
    oncopied,
    note,
  }: {
    /** The film to open. Another film is another studio (`{#key}`). */
    start: Film;
    name: string;
    /** The owner chose that name. */
    named: boolean;
    exports: ExportNow[];
    onexport: (req: EditExportRequest, p: Plan, keepHdr: boolean) => void;
    onstopexport: (id: number) => void;
    /** The film changed (keep it: `snapshot`). */
    onchange: () => void;
    /** Only where you are in it did. */
    onview: () => void;
    /** Back to the list of films. */
    onfilms: () => void;
    onrename: (name: string) => void;
    /** Bring the library forward, at this file's folder when given. */
    onlibrary: (path: string | null) => void;
    onsidebyside?: () => void;
    /** Clips were dropped on the timeline (the window says what happened). */
    onadded: (r: AddResult) => void;
    /** "Paste" in a menu (the window knows what was copied). */
    onpaste: () => void;
    /** Clips, covers or songs were copied (or cut). */
    oncopied: (p: Pieces) => void;
    note: Note;
  } = $props();

  // ── the edit ────────────────────────────────────────────────────────────
  // svelte-ignore state_referenced_locally
  const first = start;
  const history = new History(first.edit);
  let edit = $state.raw<Edit>(first.edit);
  let canUndo = $state(false);
  let canRedo = $state(false);
  function change(next: Edit, key = "") {
    history.push(next, key);
    edit = next;
    settled();
  }
  function settled() {
    canUndo = history.canUndo;
    canRedo = history.canRedo;
    const ids = new Set([...edit.clips, ...edit.covers, ...edit.songs].map((c) => c.id));
    if ([...sel].some((id) => !ids.has(id))) sel = new Set([...sel].filter((id) => ids.has(id)));
    if (t > film) seek(film);
  }
  /** Mid-drag: shown, but not a step until `commit`. */
  const preview = (next: Edit) => (edit = next);
  const commit = () => change(edit);
  const revert = () => {
    edit = history.now;
  };
  export function undo() {
    const e = history.undo();
    if (e) {
      edit = e;
      settled();
    }
  }
  export function redo() {
    const e = history.redo();
    if (e) {
      edit = e;
      settled();
    }
  }
  /** Takes the last change back, or, when more was done since, just `ids` out. */
  function undoer(ids: string[]) {
    const after = history.now;
    return () => (history.now === after ? undo() : change(remove(edit, new Set(ids))));
  }

  let film = $derived(filmLength(edit));
  let empty = $derived(!edit.clips.length);
  let sel = $state.raw<Set<string>>(new Set(first.view.sel.filter((id) => [...first.edit.clips, ...first.edit.covers, ...first.edit.songs].some((c) => c.id === id))));
  let t = $state(0);
  let playing = $state(false);
  let snap = $state(true);
  let tab = $state<"look" | "clip" | "sound">("look");
  let whole = $state(true);
  let panelOpen = $state(true);
  let full = $state(false);
  let sheet = $state(false);
  let menu = $state<{ x: number; y: number; entries: MenuEntry[] } | null>(null);
  let frame = $state<ReturnType<typeof EditFrame> | null>(null);
  let line = $state<ReturnType<typeof EditTimeline> | null>(null);

  const stillsOf = (ids: Set<string>) => new Set([...edit.clips, ...edit.covers].filter((c) => c.still && ids.has(c.id)).map((c) => c.id));
  /** The clip the panel talks about: the selected one, else the one playing. */
  let current = $derived.by<Clip | null>(() => {
    const picked = [...edit.clips, ...edit.covers].find((c) => sel.has(c.id));
    if (picked) return picked;
    const cover = placeCovers(edit).find((p) => t >= p.start && t < p.end);
    return cover?.item ?? clipAt(placeClips(edit), t)?.item ?? null;
  });
  let reach = $derived.by(() => {
    const picked = [...edit.clips, ...edit.covers].filter((c) => sel.has(c.id)).map((c) => c.id);
    return new Set(picked.length ? picked : current ? [current.id] : []);
  });

  // ── what is known about the files ───────────────────────────────────────
  let probes = $state<Record<string, MediaProbe>>({});
  let urls = $state<Record<string, string>>({});
  let posters = $state<Record<string, string | null>>({});
  let strips = $state<Record<string, FilmstripInfo | null>>({});
  let waves = $state<Record<string, BeatInfo | null>>({});
  /** Files that aren't where they were, and files that are but can't be used. */
  let gone = $state.raw<Set<string>>(new Set());
  let bad = $state<Record<string, string>>({});
  /** Files known to be there (and this window may open them). */
  let ready = $state.raw<Set<string>>(new Set());
  const facts: Record<string, FileFacts> = { ...first.files };
  let making = $state<string | null>(null);
  let sizes = $derived(Object.fromEntries(Object.entries(probes).map(([p, x]) => [p, { w: x.width, h: x.height }]).filter(([, s]) => (s as { w: number }).w)) as Record<string, { w: number; h: number }>);
  let videoPaths = $derived([...new Set([...edit.clips, ...edit.covers].map((c) => c.path))]);
  let reading = $derived(videoPaths.some((p) => !probes[p] && !gone.has(p)));

  // Every probe is an ffmpeg process: a few at a time, or a big drop pins the
  // computer.
  const asked = new Map<string, Promise<MediaProbe | null>>();
  /** The photos among them. They are shown, and exported, as an upright picture
   *  of up to 3840 pixels that FoxCull makes from the file: RAW and HEIC too. */
  const photos = new Set([...first.edit.clips, ...first.edit.covers].filter((c) => c.still).map((c) => c.path));
  async function photo(path: string): Promise<MediaProbe | null> {
    const src = api.fileSrc(await api.loupeSrc(path, 3840));
    const pic = new Image();
    pic.src = src;
    await pic.decode();
    urls[path] = src;
    return { duration: STILL_FILE, width: pic.naturalWidth, height: pic.naturalHeight, fps: 0, codec: null, camera: null, captured: null, hdr: false, audio: false };
  }
  let busyProbes = 0;
  const waiting: (() => void)[] = [];
  function probe(path: string): Promise<MediaProbe | null> {
    const had = asked.get(path);
    if (had) return had;
    const p = (async () => {
      if (busyProbes >= 4) await new Promise<void>((r) => waiting.push(r));
      busyProbes++;
      try {
        const info = photos.has(path) ? await photo(path) : await api.probeMediaInfo(path);
        if (info) probes[path] = info;
        return info;
      } catch {
        asked.delete(path);
        return null;
      } finally {
        busyProbes--;
        waiting.shift()?.();
      }
    })();
    asked.set(path, p);
    return p;
  }
  /** Where the player loads a file from: its playable copy when it has one. */
  async function locate(path: string) {
    if (urls[path]) return;
    if (photos.has(path)) return void photo(path).catch((e) => note(`${baseName(path)} can't be shown here: ${e}`, { warn: true }));
    const proxy = await api.videoProxyCached(path).catch(() => null);
    urls[path] = api.fileSrc(proxy ?? path);
  }

  // Are they there? Asked once for each file, all of a film's in one go; the
  // answer also says whether what the film remembers about a file still holds.
  const asking = new Set<string>();
  let alive = true;
  $effect(() => {
    const paths = [...new Set([...edit.clips, ...edit.covers, ...edit.songs].map((c) => c.path))].filter((p) => !asking.has(p));
    if (!paths.length) return;
    paths.forEach((p) => asking.add(p));
    untrack(() => void look(paths));
  });
  async function look(paths: string[], again = false): Promise<string[]> {
    const got = await films.files(paths);
    if (!alive) return [];
    const there: string[] = [];
    const lost: string[] = [];
    paths.forEach((p, i) => {
      const f = got[i];
      if (!f) return void lost.push(p);
      there.push(p);
      const had = facts[p];
      const same = had?.size === f.size && had.mtime === f.mtime;
      if (same && had.probe && !probes[p]) {
        probes[p] = had.probe;
        asked.set(p, Promise.resolve(had.probe));
      }
      facts[p] = { ...f, probe: same ? had.probe : null };
    });
    if (there.length) {
      ready = new Set([...ready, ...there]);
      if (there.some((p) => gone.has(p))) gone = new Set([...gone].filter((p) => !there.includes(p)));
    }
    if (lost.length && !again) {
      gone = new Set([...gone, ...lost]);
      void hunt(lost);
    }
    return there;
  }
  /** A catalog may know where they went; else say so, once. */
  async function hunt(lost: string[]) {
    const found = await films.find(lost.map((path) => ({ path, size: facts[path]?.size ?? 0 })));
    if (!alive) return;
    const pairs = lost.flatMap((p, i): [string, string][] => (found[i] ? [[p, found[i]]] : []));
    if (pairs.length) {
      follow(pairs);
      note(`${pairs.length === 1 ? `${baseName(pairs[0][0])} had moved` : `${pairs.length} files had moved`}: found ${pairs.length === 1 ? "it" : "them"} again.`);
    }
    const left = lost.filter((p) => gone.has(p));
    if (left.length)
      note(`${left.length === 1 ? `${baseName(left[0])} isn't` : `${left.length} files aren't`} where ${left.length === 1 ? "it was" : "they were"}. If ${left.length === 1 ? "its" : "their"} drive is unplugged, plug it in and ${left.length === 1 ? "it comes" : "they come"} back by ${left.length === 1 ? "itself" : "themselves"}.`, {
        warn: true,
        action: { label: "Find it…", run: () => void findFile(left[0]) },
      });
  }
  /** Files moved: every step of the undo list follows. */
  export function follow(pairs: [string, string][]) {
    const before = edit;
    history.rewrite((e) => repath(e, pairs, samePath));
    edit = history.now;
    if (edit === before) return;
    for (const [from, to] of pairs)
      for (const p of Object.keys(facts))
        if (samePath(p, from)) {
          facts[to] = facts[p];
          asking.delete(to);
        }
    gone = new Set([...gone].filter((p) => !pairs.some(([a]) => samePath(a, p))));
  }
  /** Point at one; the others may be in the same folder. */
  async function findFile(path: string) {
    const to = await films.pickFile(baseName(path));
    if (!to) return;
    const dir = to.replace(/[^\\/]*$/, "");
    const others = [...gone].filter((p) => p !== path);
    const maybe = others.map((p) => dir + baseName(p));
    const got = await films.files(maybe);
    const pairs: [string, string][] = [[path, to], ...others.flatMap((p, i): [string, string][] => (got[i] && (!facts[p]?.size || got[i]!.size === facts[p].size) ? [[p, maybe[i]]] : []))];
    follow(pairs);
    note(pairs.length === 1 ? `${baseName(to)} is back in the film.` : `${pairs.length} files are back: the others were in the same folder.`);
  }
  /** A drive was plugged in, perhaps: look again for what is missing. */
  export async function recheck() {
    if (!gone.size) return;
    const back = await look([...gone], true);
    if (back.length) note(`${back.length === 1 ? `${baseName(back[0])} is` : `${back.length} files are`} back.`);
  }
  onMount(() => {
    const every = setInterval(() => void recheck(), 5000);
    return () => {
      alive = false;
      clearInterval(every);
    };
  });

  // Pictures for the timeline: a still first (usually there from the library),
  // then the clip's filmstrip, one clip at a time and never while playing.
  const stripQueue: string[] = [];
  let stripping = false;
  $effect(() => {
    const paths = videoPaths;
    const there = ready;
    for (const c of [...edit.clips, ...edit.covers]) if (c.still) photos.add(c.path);
    untrack(() => {
      for (const p of paths) {
        if (!there.has(p)) continue;
        void probe(p);
        void locate(p);
        if (!(p in posters)) {
          posters[p] = null;
          (photos.has(p) ? api.loupeSrc(p) : api.videoPoster(p)).then((f) => (posters[p] = api.fileSrc(f))).catch(() => {});
        }
        if (!photos.has(p) && !(p in strips) && !stripQueue.includes(p)) stripQueue.push(p);
      }
    });
    void pumpStrips();
  });
  async function pumpStrips() {
    if (stripping) return;
    stripping = true;
    while (stripQueue.length && alive) {
      while (playing && alive) await new Promise((r) => setTimeout(r, 600));
      const p = stripQueue.shift()!;
      if (p in strips) continue;
      strips[p] = null;
      try {
        // One made just now comes with its address, one from the cache doesn't.
        const had = await api.videoFilmstripCached(p);
        strips[p] = had ? { ...had, src: api.fileSrc(had.src) } : await loadVideoFilmstrip(p);
      } catch {
        /* it keeps its still */
      }
    }
    stripping = false;
  }
  // A song's outline and beats. Asking for them also lets the window play it.
  $effect(() => {
    const paths = [...new Set(edit.songs.map((s) => s.path))].filter((p) => ready.has(p));
    untrack(() => {
      for (const p of paths) {
        if (p in waves) continue;
        waves[p] = null;
        api
          .analyzeBeats(p)
          .then((b) => {
            waves[p] = b;
            urls[p] = api.fileSrc(p);
          })
          .catch((e) => {
            bad[p] = `${e}`;
            note(`${baseName(p)}: ${e}`, { warn: true });
          });
      }
    });
  });
  /** A file the window can't play as it is gets a playable copy, once. */
  async function makePlayable(path: string) {
    if (making || photos.has(path) || gone.has(path) || bad[path] || urls[path] !== api.fileSrc(path)) return;
    making = `Making a copy of ${baseName(path)} this window can play…`;
    try {
      urls[path] = api.fileSrc(await api.videoProxy(path));
    } catch (e) {
      bad[path] = `${baseName(path)} can't be shown here`;
      note(`${baseName(path)} can't be shown here: ${e}`, { warn: true });
    } finally {
      making = null;
    }
  }

  let ref = $derived(edit.clips.filter((c) => !c.still).map((c) => probes[c.path]).find((p) => p?.width));
  const differs = (path: string) => (!photos.has(path) && edit.clips.length > 1 || edit.covers.length ? difference(probes[path], ref) : null);

  // ── bringing clips in ───────────────────────────────────────────────────
  /** Library clips as clips of the film: each in/out range marked there is a
   *  piece of its own, a photo shows for a few seconds. Missing files are
   *  counted, not lost quietly. */
  async function toClips(refs: ClipRef[]): Promise<{ made: Clip[]; res: AddResult }> {
    const res: AddResult = { clips: 0, segments: 0, songs: 0, photos: 0, missing: 0, other: 0, paths: [], where: "", undo: () => {} };
    // New clips join the look the film has, when it has one look.
    const all = [...edit.clips, ...edit.covers];
    const look = all.length && all.every((c) => sameLook(c.look, all[0].look)) ? all[0].look : PLAIN;
    const usable = refs.filter((r) => {
      if (r.kind === "audio") return false; // addClips takes those
      if (r.missing) res.missing++;
      else if (r.kind !== "video" && !isPhoto(r)) res.other++;
      else return true;
      return false;
    });
    for (const r of usable) if (isPhoto(r)) photos.add(r.path);
    const infos = await Promise.all(usable.map((r) => probe(r.path)));
    const made: Clip[] = [];
    usable.forEach((r, i) => {
      if (isPhoto(r)) {
        const from = STILL_FILE / 2;
        made.push({ id: newId(), path: r.path, name: r.name, inS: from, outS: from + STILL_S, duration: STILL_FILE, cropX: 0.5, cropY: 0.5, zoom: 1, look, volume: 1, still: true });
        res.photos++;
        res.paths.push(r.path);
        return;
      }
      const whole = Math.max(MIN_S, infos[i]?.duration || 1);
      let cuts = (r.ranges ?? [])
        .map((x) => ({ inS: Math.max(0, Math.min(x.in_s, whole - MIN_S)), outS: Math.min(whole, Math.max(x.out_s, 0)) }))
        .filter((x) => x.outS - x.inS >= MIN_S);
      if (!cuts.length) cuts = [{ inS: 0, outS: whole }];
      for (const cut of cuts) made.push({ id: newId(), path: r.path, name: r.name, ...cut, duration: whole, cropX: 0.5, cropY: 0.5, zoom: 1, look, volume: 1 });
      res.clips++;
      res.segments += cuts.length;
      res.paths.push(r.path);
    });
    return { made, res };
  }
  const isPhoto = (r: ClipRef) => r.kind === "image" || r.kind === "raw";
  export async function addClips(refs: ClipRef[], at: DropPlace | null = null): Promise<AddResult> {
    const { made, res } = await toClips(refs);
    const ids = made.map((c) => c.id);
    let next = edit;
    if (made.length) {
      if (at?.lane === "cover" && edit.clips.length) {
        next = addCovers(edit, made.map((c) => ({ ...c, volume: 0 })), at.t);
        res.where = "over the film";
      } else {
        const i = at?.lane === "film" ? at.index : edit.clips.length;
        res.where = beside(i);
        next = insertClips(edit, made, i);
      }
    }
    for (const r of refs.filter((r) => r.kind === "audio")) {
      const s = await songFrom(r.path);
      next = withSong(next, s);
      ids.push(s.id);
      res.songs++;
    }
    if (ids.length) {
      change(next);
      res.undo = undoer(ids);
      show(ids);
      if (!made.length) tab = "sound";
    }
    return res;
  }
  /** Those of `refs` the film doesn't have yet. A clip whose marked parts are
   *  new comes back with only those. */
  export function unused(refs: ClipRef[]): ClipRef[] {
    const have = [...edit.clips, ...edit.covers, ...edit.songs];
    return refs.flatMap((r) => {
      const mine = have.filter((c) => samePath(c.path, r.path));
      if (!mine.length) return [r];
      if (isPhoto(r)) return [];
      const ranges = (r.ranges ?? []).filter((x) => !mine.some((c) => Math.min(c.outS, x.out_s) - Math.max(c.inS, x.in_s) > 0.5 * Math.min(x.out_s - x.in_s, c.outS - c.inS)));
      return ranges.length ? [{ ...r, ranges }] : [];
    });
  }
  /** A cut in words, before anything goes in there. */
  const beside = (i: number) => (!edit.clips.length ? "" : i <= 0 ? "at the start" : i >= edit.clips.length ? "at the end" : `after ${edit.clips[i - 1].name}`);
  /** What just came in is selected, on screen, and the next paste goes after it. */
  function show(ids: string[]) {
    sel = new Set(ids);
    const now = [...placeClips(edit), ...placeCovers(edit), ...placeSongs(edit)].filter((x) => sel.has(x.item.id));
    if (!now.length) return;
    if (!playing) seek(now[0].start);
    const clips = placeClips(edit).filter((x) => sel.has(x.item.id));
    if (clips.length) spot = { lane: "film", t: clips[clips.length - 1].end - 1e-3, head: t };
  }

  // ── copy and paste ──────────────────────────────────────────────────────
  /** Where the timeline was clicked last, for as long as the playhead stays. */
  let spot: { lane: "film" | "cover"; t: number; head: number } | null = null;
  /** Where a paste goes: the last click, else the playhead. */
  export function pastePlace(): DropPlace {
    const at = spot && Math.abs(spot.head - t) < 0.02 ? spot : { lane: "film" as const, t };
    return at.lane === "cover" ? { lane: "cover", t: at.t } : { lane: "film", index: nearestCut(edit, at.t) };
  }
  /** "DJI_0012.MP4", or "3 pieces". */
  const called = (ids: Set<string>) => (ids.size === 1 ? ([...edit.clips, ...edit.covers, ...edit.songs].find((c) => ids.has(c.id))?.name ?? "it") : `${ids.size} pieces`);
  export function copySelected(cut = false) {
    const p = copyOf(edit, sel);
    if (!p) return note("Click a clip first, then copy it.");
    oncopied(p);
    const them = sel.size === 1 ? "it" : "them";
    note(`${cut ? "Cut" : "Copied"} ${called(sel)}. Click where ${them === "it" ? "it goes" : "they go"} on the timeline and press ${MOD}V.`, { about: "clips" });
    if (cut) change(remove(edit, sel));
  }
  export function pastePieces(p: Pieces) {
    const at = pastePlace();
    const i = at.lane === "film" ? at.index : nearestCut(edit, at.t);
    const where = p.clips.length ? beside(i) : "at the playhead";
    const got = pasteInto(edit, p, i, at.lane === "cover" ? at.t : t);
    change(got.edit);
    const back = undoer(got.ids);
    show(got.ids);
    note(`Pasted ${called(sel)}${where && ` ${where}`}.`, { about: "clips", action: { label: "Undo", run: back } });
  }
  export function duplicateSelected() {
    if (!sel.size) return note("Click a clip first, then duplicate it.");
    const r = duplicate(edit, sel);
    change(r.edit);
    show(r.ids);
  }
  export const isEmpty = () => !edit.clips.length && !edit.songs.length;

  /** What just arrived and doesn't match, and what the export does about it. */
  export async function compatNotes(paths: string[]): Promise<string[]> {
    const distinct = [...new Set(paths)];
    await Promise.all([...distinct, ...edit.clips.map((c) => c.path)].map(probe));
    const out: string[] = [];
    const unread = distinct.filter((p) => !probes[p]?.width);
    if (unread.length) out.push(`Couldn't read ${unread.map(baseName).join(", ")}. ${unread.length === 1 ? "It" : "They"} may not play or export.`);
    const off = distinct.map((p) => ({ p, why: differs(p) })).filter((x) => x.why);
    if (off.length)
      out.push(
        `${off.length === 1 ? `${baseName(off[0].p)} differs from the rest (${off[0].why})` : `${off.length} clips differ from the rest (marked ≠)`}. The export fits ${off.length === 1 ? "it" : "them"} in${edit.shape === "original" ? ", which means re-encoding" : ""}.`,
      );
    return out;
  }

  // ── keeping it ──────────────────────────────────────────────────────────
  /** The film as it stands, for its file. A drag in progress isn't in it. */
  export function snapshot(): Pick<Film, "edit" | "view" | "files"> {
    const e = history.now;
    const used = new Set([...e.clips, ...e.covers, ...e.songs].map((c) => c.path));
    const files = Object.fromEntries([...used].map((p) => [p, { size: facts[p]?.size ?? 0, mtime: facts[p]?.mtime ?? 0, probe: probes[p] ? $state.snapshot(probes[p]) : (facts[p]?.probe ?? null) }]));
    return { edit: e, view: { t, sel: [...sel], ...(line?.sight() ?? { zoom: null, scroll: 0 }) }, files };
  }
  /** When a file was filmed, for the film's name (seconds since 1970). */
  export const filmedAt = (path: string) => probes[path]?.captured ?? facts[path]?.mtime ?? null;
  let fresh = true;
  $effect(() => {
    void edit;
    if (fresh) fresh = false;
    else untrack(onchange);
  });
  $effect(() => {
    void sel;
    void t;
    if (!playing) untrack(onview);
  });
  onMount(() => {
    // Back to where you were.
    seek(first.view.t);
    void line?.lookAt(first.view);
  });

  // ── playing ─────────────────────────────────────────────────────────────
  export const togglePlay = () => frame?.toggle();
  export const seek = (s: number) => frame?.seek(s);
  export const seekBy = (d: number) => seek(t + d);
  export function stepFrame(dir: -1 | 1) {
    frame?.pause();
    const c = clipAt(placeClips(edit), t)?.item;
    seek(t + dir / ((c && probes[c.path]?.fps) || 30));
  }
  /** To the cut before or after the playhead. */
  export function toCut(dir: -1 | 1) {
    const cuts = [0, ...placeClips(edit).map((p) => p.end)];
    seek(dir > 0 ? (cuts.find((c) => c > t + 0.02) ?? film) : (cuts.filter((c) => c < t - 0.02).pop() ?? 0));
  }
  export const goToEdge = (end: boolean) => seek(end ? film : 0);

  // ── changes from the keyboard, the bar and the menus ────────────────────
  export function cutHere() {
    const next = split(edit, t, sel);
    if (next === edit) return note("There's nothing to split here: the playhead is on a cut.");
    change(next);
  }
  export function deleteSelected() {
    if (sel.size) change(remove(edit, sel));
  }
  export const selectAll = () => (sel = new Set(edit.clips.map((c) => c.id)));
  /** Esc: a drag, then full screen, then the selection. False = nothing to do. */
  export function escape(): boolean {
    if (line?.abort()) return true;
    if (full) return ((full = false), true);
    if (sel.size) return ((sel = new Set()), true);
    return false;
  }
  export function trimHere(edge: "in" | "out") {
    const all = [...placeCovers(edit).filter((p) => sel.has(p.item.id)), ...placeSongs(edit).filter((p) => sel.has(p.item.id)), ...placeClips(edit)];
    const p = all.find((x) => t > x.start + 0.01 && t < x.end - 0.01);
    if (!p) return note("Put the playhead inside a clip first.");
    const at = p.item.inS + (t - p.start);
    change(trim(edit, p.item.id, edge, at));
    // The film closed up: stay on the frame that was showing.
    if (edge === "in" && edit.clips.some((c) => c.id === p.item.id)) seek(p.start);
  }
  export function clear() {
    if (empty && !edit.songs.length) return;
    change({ ...EMPTY, shape: edit.shape });
    note("Cleared.", { action: { label: "Undo", run: undo } });
  }
  export const isFull = () => full;
  export const setFull = (on: boolean) => (full = on && !empty);

  function setLook(l: Look, key: string) {
    change(patch(edit, whole ? "all" : reach, { look: l }), key && `${key}-${whole}`);
  }
  async function songFrom(path: string): Promise<Song> {
    const info = await probe(path);
    const duration = Math.max(1, info?.duration || 180);
    return { id: newId(), path, name: baseName(path), start: 0, inS: 0, outS: duration, duration, volume: 1, fadeOut: 1 };
  }
  /** The first song takes over from the clips' own sound; the slider in Sound
   *  brings them back under it. */
  function withSong(e: Edit, s: Song): Edit {
    const quiet = !e.songs.length && e.clipSound === 1 && e.clips.some((c) => probes[c.path]?.audio !== false);
    if (quiet) note("The clips are silent under the song. Raise “The clips” in Sound to hear both.");
    return { ...addSong(e, s), clipSound: quiet ? 0 : e.clipSound };
  }
  async function pickSong() {
    const path = await api.pickAudio();
    if (!path) return;
    change(withSong(edit, await songFrom(path)));
    tab = "sound";
  }
  function reframe(id: string, p: { cropX?: number; cropY?: number; zoom?: number }, done: boolean) {
    if (p.zoom != null) return change(patch(edit, new Set([id]), p), `zoom-${id}`);
    if (Object.keys(p).length) preview(patch(edit, new Set([id]), p));
    if (done) commit();
  }

  function openMenu(e: MouseEvent, id: string | null) {
    e.preventDefault();
    e.stopPropagation();
    if (!id) {
      menu = {
        x: e.clientX,
        y: e.clientY,
        entries: [
          { label: "Paste here", icon: "⧉", keys: `${MOD}V`, action: onpaste },
          { separator: true },
          { label: "Add a song…", icon: "♫", disabled: empty, action: () => void pickSong() },
          { label: "Select every clip", icon: "▦", keys: `${MOD}A`, disabled: empty, action: selectAll },
        ],
      };
      return;
    }
    if (!sel.has(id)) sel = new Set([id]);
    const clip = edit.clips.find((c) => c.id === id);
    const cover = edit.covers.find((c) => c.id === id);
    const item = clip ?? cover ?? edit.songs.find((s) => s.id === id)!;
    const many = sel.size > 1;
    const entries: MenuEntry[] = [
      { label: "Split at the playhead", icon: "✂", keys: "C", action: cutHere },
      { separator: true },
      { label: "Copy", icon: "⧉", keys: `${MOD}C`, action: () => copySelected() },
      { label: "Cut", icon: "✂", keys: `${MOD}X`, action: () => copySelected(true) },
      { label: "Paste here", icon: "⇥", keys: `${MOD}V`, action: onpaste },
      { label: "Duplicate", icon: "+", keys: `${MOD}D`, action: duplicateSelected },
      { separator: true },
    ];
    if (clip && edit.clips.length > sel.size) {
      const at = placeClips(edit).find((p) => p.item.id === id)!.start;
      entries.push({ label: "Show over the film (cover)", icon: "↑", action: () => change(liftToCover(edit, sel, at)) });
    }
    if (cover) {
      const start = placeCovers(edit).find((p) => p.item.id === id)!.start;
      const after = placeClips(edit).filter((p) => p.start < start + 1e-3).length;
      entries.push({ label: "Put into the film", icon: "↓", action: () => change(dropIntoFilm(edit, id, after)) });
    }
    if ((clip || cover) && edit.clips.length + edit.covers.length > 1) {
      const c = (clip ?? cover)!;
      entries.push({ separator: true }, { label: "Use its look everywhere", icon: "◐", action: () => change(patch(edit, "all", { look: c.look })) });
      if (edit.shape !== "original") entries.push({ label: "Use its framing everywhere", icon: "⌗", action: () => change(patch(edit, "all", { cropX: c.cropX, cropY: c.cropY, zoom: c.zoom })) });
      if (!c.still) entries.push({ label: c.volume < 0.001 ? "Sound on" : "Sound off", icon: "♪", action: () => change(patch(edit, sel, { volume: c.volume < 0.001 ? 1 : 0 })) });
    }
    if (gone.has(item.path)) entries.unshift({ label: "Find this file…", icon: "🔎", action: () => void findFile(item.path) }, { separator: true });
    entries.push(
      { separator: true },
      { label: "Show in the library", icon: "▦", disabled: gone.has(item.path) || edit.songs.some((x) => x.id === id), action: () => onlibrary(item.path) },
      { label: REVEAL, icon: "↗", disabled: gone.has(item.path), action: () => void api.reveal(item.path) },
      { separator: true },
      { label: many ? `Remove ${sel.size}` : "Remove", icon: "×", keys: "Del", danger: true, action: deleteSelected },
    );
    menu = { x: e.clientX, y: e.clientY, entries };
  }

  // ── drops ───────────────────────────────────────────────────────────────
  async function dropped(e: DragEvent, at: DropPlace) {
    onadded(await addClips(await clipsFromDrop(e), at));
  }

  // ── exporting ───────────────────────────────────────────────────────────
  export const openExport = () => {
    if (empty) return;
    frame?.pause();
    const away = [...new Set([...edit.clips, ...edit.covers, ...edit.songs].filter((c) => gone.has(c.path)).map((c) => c.path))];
    if (away.length)
      return note(`${away.length === 1 ? `${baseName(away[0])} can't be found` : `${away.length} files can't be found`}, so this film can't be exported yet. Plug the drive in, find ${away.length === 1 ? "it" : "them"}, or remove ${away.length === 1 ? "it" : "them"} from the film.`, {
        warn: true,
        action: { label: "Find it…", run: () => void findFile(away[0]) },
      });
    sheet = true;
  };
  /** The frame on screen, as a picture beside the clip it's from. */
  async function saveFrame() {
    const p = pictures(edit).find((x) => t < x.end - 1e-4) ?? pictures(edit).at(-1);
    if (!p) return;
    const s = SHAPES[edit.shape];
    const short = 1080;
    try {
      const out = await api.editSnapshot({
        path: p.clip.path,
        time_s: Math.min(p.inS + (t - p.start), p.outS - 0.02),
        output_w: s.w ? (s.w >= s.h ? Math.round((short * s.w) / s.h) : short) : 0,
        output_h: s.w ? (s.w >= s.h ? short : Math.round((short * s.h) / s.w)) : 0,
        fit: s.w ? "crop" : "original",
        crop_x: p.clip.cropX,
        crop_y: p.clip.cropY,
        zoom: p.clip.zoom,
        adjustments: p.clip.look.adj,
        basename: `${p.clip.name.replace(/\.[^.]+$/, "")}_frame`,
      });
      note(`Saved ${baseName(out)}.`, { action: { label: "Show in folder", run: () => void api.reveal(out) } });
    } catch (e) {
      note(`Couldn't save the frame: ${e}`, { warn: true });
    }
  }

  // ── layout ──────────────────────────────────────────────────────────────
  let w = $state(0);
  let h = $state(0);
  let panelW = $state(300);
  let lineH = $state(236);
  // The picture never gets less than 360 px beside the panel, nor 180 above
  // the timeline.
  let panelShown = $derived(panelOpen && w >= 640);
  let pw = $derived(Math.max(240, Math.min(panelW, w - 366)));
  let lh = $derived(Math.max(168, Math.min(lineH, h - 52 - 44 - 180)));
  function size(e: PointerEvent, axis: "x" | "y") {
    e.preventDefault();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const from = axis === "x" ? pw + e.clientX : lh + e.clientY;
    const mv = (ev: PointerEvent) => {
      if (axis === "x") panelW = Math.max(240, Math.min(460, from - ev.clientX));
      else lineH = Math.max(168, Math.min(340, from - ev.clientY));
    };
    const end = () => el.removeEventListener("pointermove", mv);
    el.addEventListener("pointermove", mv);
    el.addEventListener("pointerup", end, { once: true });
    el.addEventListener("pointercancel", end, { once: true });
  }

  let aspect = $derived(frameAspect(edit, probes));
  // ── its name ────────────────────────────────────────────────────────────
  let naming = $state<string | null>(null);
  const take = (el: HTMLInputElement) => el.focus();
  function nameDone(keep: boolean) {
    const n = naming?.trim();
    naming = null;
    if (keep && n && n !== name) onrename(n);
  }
  /** The library, at the folder of the clip you picked. With none picked it
   *  comes back as you left it. */
  export function toLibrary(plain = false) {
    frame?.pause();
    const picked = plain ? null : [...edit.clips, ...edit.covers].find((c) => sel.has(c.id) && !gone.has(c.path));
    onlibrary(picked?.path ?? null);
  }

  let goneNow = $derived.by(() => {
    const p = pictures(edit).find((x) => t < x.end - 1e-4) ?? pictures(edit).at(-1);
    return !p ? null : gone.has(p.clip.path) ? `${p.clip.name} can't be found` : (bad[p.clip.path] ?? null);
  });
  const clock = (s: number) => {
    const c = Math.floor(s * 100 + 1e-6);
    return `${Math.floor(c / 6000)}:${String(Math.floor((c % 6000) / 100)).padStart(2, "0")}.${String(c % 100).padStart(2, "0")}`;
  };
  const glyph = (id: ShapeId) => {
    const s = SHAPES[id];
    if (!s.w) return "width:14px;height:10px;border-style:dashed";
    const r = s.w / s.h;
    return r >= 1 ? `width:14px;height:${Math.round(14 / r)}px` : `width:${Math.round(14 * r)}px;height:14px`;
  };
</script>

<div class="studio" class:full bind:clientWidth={w} bind:clientHeight={h} style="--pw:{panelShown && !full ? pw : 0}px; --lh:{full ? 0 : lh}px">
  <header data-tauri-drag-region>
    <div class="ttl">
      <button class="ib" onclick={onfilms} title="All films (this one is kept as it is)" aria-label="All films"><svg viewBox="0 0 24 24"><path d="M14.5 5.5 8 12l6.5 6.5" /></svg></button>
      {#if naming != null}
        <input class="name" type="text" bind:value={naming} use:take spellcheck="false" aria-label="Name of the film" onfocus={(e) => e.currentTarget.select()} onblur={() => nameDone(true)} onkeydown={(e) => { if (e.key === "Enter") nameDone(true); else if (e.key === "Escape") nameDone(false); }} />
      {:else}
        <button class="name" onclick={() => (naming = name)} title="Rename the film">{name}</button>
        <span>{empty ? "Nothing in it yet" : `${edit.clips.length} clip${edit.clips.length === 1 ? "" : "s"} · ${runtime(film)}`}</span>
      {/if}
    </div>
    <div class="grp">
      <button class="ib" onclick={undo} disabled={!canUndo} title="Undo ({MOD}Z)" aria-label="Undo"><svg viewBox="0 0 24 24"><path d="M9 14 4.5 9.5 9 5" /><path d="M4.5 9.5H15a5 5 0 0 1 0 10h-3" /></svg></button>
      <button class="ib" onclick={redo} disabled={!canRedo} title="Redo ({MOD}Y)" aria-label="Redo"><svg viewBox="0 0 24 24"><path d="m15 14 4.5-4.5L15 5" /><path d="M19.5 9.5H9a5 5 0 0 0 0 10h3" /></svg></button>
    </div>
    <div class="shapes" role="radiogroup" aria-label="Shape of the film">
      {#each Object.entries(SHAPES) as [id, s] (id)}
        <button role="radio" aria-checked={edit.shape === id} class:on={edit.shape === id} onclick={() => change({ ...edit, shape: id as ShapeId })} title={s.hint} aria-label={s.label}><i style={glyph(id as ShapeId)}></i><span>{s.label}</span></button>
      {/each}
    </div>
    <span class="gap" data-tauri-drag-region></span>
    <div class="grp">
      <button class="tb" onclick={() => toLibrary()} title="To the library, at the folder of the selected clip ({isMac ? "⌃" : "Ctrl+"}Tab goes back and forth)"><svg viewBox="0 0 24 24"><rect x="4" y="4" width="7" height="7" rx="1.5" /><rect x="13" y="4" width="7" height="7" rx="1.5" /><rect x="4" y="13" width="7" height="7" rx="1.5" /><rect x="13" y="13" width="7" height="7" rx="1.5" /></svg><span>Library</span></button>
      {#if onsidebyside}<button class="ib" onclick={onsidebyside} title="Library on the left, Edit on the right" aria-label="Put the library beside this window"><svg viewBox="0 0 24 24"><rect x="3" y="4.5" width="18" height="15" rx="2.5" /><path d="M12 4.5v15" /></svg></button>{/if}
      <button class="ib" class:on={panelShown} onclick={() => (panelOpen = !panelOpen)} title={panelShown ? "Hide the panel" : "Show the panel"} aria-pressed={panelShown} aria-label="Panel" disabled={w < 640}><svg viewBox="0 0 24 24"><rect x="3" y="4.5" width="18" height="15" rx="2.5" /><path d="M15 4.5v15M17.5 8.5h1M17.5 11.5h1" /></svg></button>
    </div>
    <ExportBar list={exports} onstop={onstopexport} />
    <button class="go" onclick={openExport} disabled={empty} title="Export ({MOD}E)">Export</button>
  </header>

  <main>
    <EditFrame
      bind:this={frame}
      {edit}
      {aspect}
      crops={edit.shape !== "original"}
      {urls}
      {sizes}
      busy={making}
      gone={goneNow}
      ontime={(s) => (t = s)}
      onplaying={(on) => (playing = on)}
      onreframe={reframe}
      onlength={(path, s) => {
        // What plays is the length; the header can claim a few ms more. Not a
        // step of its own: undo must not bring back frames that don't exist.
        const next = setDuration(edit, path, s);
        if (next !== edit) {
          history.now = next;
          edit = next;
        }
      }}
      onunplayable={makePlayable}
    />
    {#if empty}
      <div class="start">
        <strong>Bring in some clips</strong>
        <p>In the library, select videos or photos and press <kbd>E</kbd>. Or copy them there with <kbd>{MOD}C</kbd> and paste them here with <kbd>{MOD}V</kbd>, or drag them in. Parts you marked with <kbd>[</kbd> and <kbd>]</kbd> come in as pieces of their own.</p>
        <span class="ways">
          <button class="go" onclick={() => toLibrary()}>Go to the library</button>
          {#if onsidebyside}<button class="soft" onclick={onsidebyside}>Put the two side by side</button>{/if}
        </span>
      </div>
    {/if}
  </main>

  {#if panelShown && !full}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="split x" onpointerdown={(e) => size(e, "x")} role="separator" aria-orientation="vertical"></div>
    <div class="side">
      <EditPanel
        {edit}
        bind:tab
        bind:whole
        clip={current}
        isCover={!!current && edit.covers.some((c) => c.id === current!.id)}
        count={reach.size}
        crops={edit.shape !== "original"}
        poster={current ? (posters[current.path] ?? null) : null}
        probe={current ? (probes[current.path] ?? null) : null}
        differs={current ? differs(current.path) : null}
        {waves}
        onlook={setLook}
        onclip={(p, key) => change(patch(edit, "drift" in p ? stillsOf(reach) : reach, p), key && `${key}-${[...reach].join()}`)}
        onlasts={(s) => change([...stillsOf(reach)].reduce((e, id) => trim(e, id, "out", [...e.clips, ...e.covers].find((c) => c.id === id)!.inS + s), edit))}
        ontrim={(edge, v) => current && change(trim(edit, current.id, edge, v))}
        onhere={trimHere}
        onframing={() => current && change(patch(edit, "all", { cropX: current.cropX, cropY: current.cropY, zoom: current.zoom }))}
        onclips={(v) => change({ ...edit, clipSound: v }, "clipsound")}
        onsong={(id, p, key) => change(patchSong(edit, id, p), key && `${key}-${id}`)}
        onslip={(id, s) => change(slipSong(edit, id, s), `slip-${id}`)}
        onremove={(id) => change(remove(edit, new Set([id])))}
        onaddsong={pickSong}
      />
    </div>
  {/if}

  <div class="tools">
    {#if !full}
      <div class="left">
        <button class="tb" onclick={cutHere} disabled={empty} title="Split at the playhead (C)"><svg viewBox="0 0 24 24"><circle cx="6.5" cy="6.5" r="2.5" /><circle cx="6.5" cy="17.5" r="2.5" /><path d="M8.6 8 20 18.5M8.6 16 20 5.5" /></svg><span>Split</span></button>
        <button class="tb" onclick={deleteSelected} disabled={!sel.size} title="Remove what's selected; the film closes up (Delete)"><svg viewBox="0 0 24 24"><path d="M4 7h16M9 7V5h6v2M6.5 7l1 12.5h9l1-12.5" /></svg><span>Remove</span></button>
        <button class="tb" onclick={pickSong} disabled={empty} title="Add a song"><svg viewBox="0 0 24 24"><path d="M9 18V5.5l10-2V16" /><circle cx="6.5" cy="18" r="2.5" /><circle cx="16.5" cy="16" r="2.5" /></svg><span>Song</span></button>
      </div>
    {/if}
    <div class="mid">
      <span class="time now">{clock(t)}</span>
      <button class="ib" onclick={() => toCut(-1)} disabled={empty} title="Cut before (↑)" aria-label="To the cut before"><svg viewBox="0 0 24 24"><path d="M6 5v14" /><path d="M18 6.5v11L9.5 12z" class="solid" /></svg></button>
      <button class="ib play" onclick={togglePlay} disabled={empty} title={playing ? "Pause (Space)" : "Play (Space)"} aria-label={playing ? "Pause" : "Play"}>
        <svg viewBox="0 0 24 24">{#if playing}<path d="M7.5 5.5h3v13h-3zM13.5 5.5h3v13h-3z" class="solid" />{:else}<path d="M8.5 5.5v13l10-6.5z" class="solid" />{/if}</svg>
      </button>
      <button class="ib" onclick={() => toCut(1)} disabled={empty} title="Next cut (↓)" aria-label="To the next cut"><svg viewBox="0 0 24 24"><path d="M18 5v14" /><path d="M6 6.5v11l8.5-5.5z" class="solid" /></svg></button>
      <span class="time">{clock(film)}</span>
    </div>
    {#if full}
      <input class="bar" type="range" min="0" max={Math.max(0.01, film)} step="0.01" value={t} oninput={(e) => seek(Number((e.currentTarget as HTMLInputElement).value))} aria-label="Move through the film" />
    {/if}
    <div class="right">
      {#if !full}
        <button class="tb" class:on={snap} onclick={() => (snap = !snap)} aria-pressed={snap} title={snap ? "Edges you drag catch on cuts, the playhead and beats. Hold Alt to place freely." : "Edges you drag don't catch on anything"}><svg viewBox="0 0 24 24"><path d="M6 4v7a6 6 0 0 0 12 0V4h-3.5v7a2.5 2.5 0 0 1-5 0V4z" /><path d="M6 8h3.5M14.5 8H18" /></svg><span>Snap</span></button>
        <div class="zoom">
          <button class="ib" onclick={() => line?.zoomBy(0.7)} disabled={empty} title="Zoom out ({ZOOM})" aria-label="Zoom out"><svg viewBox="0 0 24 24"><path d="M6 12h12" /></svg></button>
          <button class="ib" onclick={() => line?.zoomBy(1.43)} disabled={empty} title="Zoom in ({ZOOM})" aria-label="Zoom in"><svg viewBox="0 0 24 24"><path d="M6 12h12M12 6v12" /></svg></button>
          <button class="tb" onclick={() => line?.zoomFit()} disabled={empty} title="Show the whole film">Fit</button>
        </div>
        <button class="ib" onclick={saveFrame} disabled={empty} title="Save this frame as a picture (JPEG)" aria-label="Save this frame"><svg viewBox="0 0 24 24"><path d="M4 8h3l1.5-2.5h7L17 8h3v11H4z" /><circle cx="12" cy="13" r="3.4" /></svg></button>
        <button class="ib" onclick={clear} disabled={empty && !edit.songs.length} title="Start over (can be undone)" aria-label="Start over"><svg viewBox="0 0 24 24"><path d="M6 3.5h8l4 4v13H6z" /><path d="M14 3.5v4h4M9.5 14h5" /></svg></button>
      {/if}
      <button class="ib" class:on={full} onclick={() => setFull(!full)} disabled={empty} title={full ? "Back to editing (Esc)" : "Just the film (F for the whole screen)"} aria-label={full ? "Back to editing" : "Just the film"}><svg viewBox="0 0 24 24">{#if full}<path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5" />{:else}<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />{/if}</svg></button>
    </div>
  </div>

  {#if !full}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="split y" onpointerdown={(e) => size(e, "y")} role="separator" aria-orientation="horizontal"></div>
    <div class="line">
      <EditTimeline
        bind:this={line}
        {edit}
        {t}
        {playing}
        {sel}
        {snap}
        {strips}
        {posters}
        {waves}
        {gone}
        {differs}
        onseek={(s) => seek(s)}
        onselect={(ids) => (sel = ids)}
        onpreview={preview}
        oncommit={commit}
        oncancel={revert}
        onpeek={(at) => frame?.peek(at)}
        onmenu={openMenu}
        onspot={(at) => (spot = { ...at, head: t })}
        ondropclips={dropped}
        isclipdrag={isClipDrag}
        onaddsong={pickSong}
      />
    </div>
  {/if}

  {#if sheet}<EditExport {edit} probes={$state.snapshot(probes)} {reading} title={named ? name : null} behind={exports.length} onclose={() => (sheet = false)} onexport={(req, p, hdr) => { sheet = false; onexport(req, p, hdr); }} />{/if}
  {#if menu}<ContextMenu x={menu.x} y={menu.y} entries={menu.entries} onclose={() => (menu = null)} />{/if}
</div>

<style>
  .studio {
    position: relative;
    display: grid;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    grid-template-columns: minmax(0, 1fr) var(--pw);
    grid-template-rows: 52px minmax(0, 1fr) 44px var(--lh);
    grid-template-areas: "top top" "film side" "tools tools" "line line";
    background: var(--bg);
    color: var(--text);
    overflow: hidden;
    container: studio / inline-size;
  }
  .studio.full { grid-template-rows: 0 minmax(0, 1fr) 48px 0; }
  .studio.full header { display: none; }

  header { grid-area: top; display: flex; align-items: center; gap: 12px; min-width: 0; padding: 0 12px 0 8px; border-bottom: 1px solid var(--border-soft); background: var(--bg-panel); }
  .ttl { display: flex; align-items: center; gap: 4px; min-width: 0; white-space: nowrap; }
  .name { height: 30px; min-width: 40px; max-width: 280px; padding: 0 7px; overflow: hidden; text-overflow: ellipsis; border: 1px solid transparent; border-radius: var(--radius-sm); color: var(--text); font-family: var(--font-display); font-size: var(--fs-lg); font-weight: var(--fw-semibold); letter-spacing: -0.01em; }
  button.name:hover { background: var(--bg-hover); }
  input.name { width: 240px; border-color: var(--border-strong); background: var(--bg); }
  .ttl span { padding: 0 4px; color: var(--text-faint); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }
  .gap { flex: 1; align-self: stretch; min-width: 0; }
  .grp, .zoom { display: inline-flex; align-items: center; gap: 1px; flex: none; }

  .shapes { display: inline-flex; flex: none; gap: 2px; padding: 2px; border-radius: var(--radius-md); border: 1px solid var(--border-soft); background: var(--bg); }
  .shapes button { display: inline-flex; align-items: center; gap: 7px; height: 28px; padding: 0 10px; border-radius: var(--radius-sm); color: var(--text-dim); font-size: var(--fs-sm); font-weight: var(--fw-medium); white-space: nowrap; }
  .shapes button:hover:not(.on) { color: var(--text); background: var(--bg-hover); }
  .shapes button.on { color: var(--text); background: var(--bg-elev); box-shadow: 0 0 0 1px var(--border); }
  .shapes i { display: block; flex: none; border: 1.5px solid currentColor; border-radius: 2.5px; opacity: 0.75; }
  .shapes button.on i { border-color: var(--accent); opacity: 1; }

  .ib { display: grid; place-items: center; flex: none; width: 30px; height: 30px; border-radius: var(--radius-sm); color: var(--text-dim); }
  .ib:hover:not(:disabled) { color: var(--text); background: var(--bg-hover); }
  .ib.on { color: var(--accent); }
  .ib:disabled, .tb:disabled { opacity: 0.38; }
  svg { width: 17px; height: 17px; flex: none; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  svg .solid { fill: currentColor; }
  .play { width: 38px; height: 32px; color: var(--text); background: var(--bg-elev); border: 1px solid var(--border); }
  .play svg { width: 19px; height: 19px; stroke-width: 1; }
  .tb { display: inline-flex; align-items: center; gap: 6px; flex: none; height: 30px; padding: 0 9px; border-radius: var(--radius-sm); color: var(--text-dim); font-size: var(--fs-sm); white-space: nowrap; }
  .tb:hover:not(:disabled) { color: var(--text); background: var(--bg-hover); }
  .tb.on { color: var(--accent); }
  .go, .soft { flex: none; height: 32px; padding: 0 16px; border-radius: var(--radius-sm); font-size: var(--fs-md); white-space: nowrap; }
  .go { background: var(--accent); color: var(--accent-on); font-weight: var(--fw-semibold); }
  .go:hover:not(:disabled) { background: var(--accent-hover); }
  .go:disabled { opacity: 0.45; }
  .soft { border: 1px solid var(--border); background: var(--bg-elev); }
  .soft:hover { background: var(--bg-hover); border-color: var(--border-strong); }

  main { grid-area: film; position: relative; min-width: 0; min-height: 0; }
  .side { grid-area: side; min-width: 0; min-height: 0; }
  .start { position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; padding: 24px; background: var(--bg); text-align: center; }
  .start strong { font-family: var(--font-display); font-size: var(--fs-xl); font-weight: var(--fw-semibold); }
  .ways { display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; }
  .start p { max-width: 460px; margin: 0 0 8px; color: var(--text-dim); font-size: var(--fs-md); line-height: 1.6; }
  kbd { padding: 1px 6px; border: 1px solid var(--border-strong); border-radius: 5px; background: var(--bg-elev); font-family: var(--font-mono); font-size: var(--fs-xs); }

  .tools { grid-area: tools; display: grid; grid-template-columns: 1fr auto 1fr; align-items: center; gap: 10px; min-width: 0; padding: 0 10px; border-top: 1px solid var(--border-soft); background: var(--bg-panel); }
  .full .tools { grid-template-columns: auto 1fr auto; gap: 16px; padding: 0 16px; }
  .left, .right { display: flex; align-items: center; gap: 2px; min-width: 0; }
  .right { justify-content: flex-end; }
  .mid { display: flex; align-items: center; gap: 4px; }
  .time { min-width: 58px; color: var(--text-faint); font-size: var(--fs-md); font-variant-numeric: tabular-nums; text-align: left; padding-left: 6px; }
  .time.now { color: var(--text); text-align: right; padding: 0 6px 0 0; }
  .tools .bar { width: 100%; margin: 0; }
  .line { grid-area: line; min-width: 0; min-height: 0; border-top: 1px solid var(--border-soft); }

  .split { position: relative; z-index: 12; touch-action: none; }
  .split.x { grid-area: side; justify-self: start; width: 9px; height: 100%; margin-left: -5px; cursor: col-resize; }
  .split.y { grid-area: line; align-self: start; height: 9px; margin-top: -5px; cursor: row-resize; }
  .split::after { content: ""; position: absolute; background: transparent; transition: background 0.12s; }
  .split.x::after { left: 4px; top: 0; bottom: 0; width: 2px; }
  .split.y::after { top: 4px; left: 0; right: 0; height: 2px; }
  .split:hover::after, .split:active::after { background: var(--accent); }

  /* Beside the library on a laptop: icons keep their place, words go first. */
  @container studio (max-width: 900px) {
    .tb span, .shapes span { display: none; }
    .shapes button { padding: 0 9px; }
    .ttl span { display: none; }
  }
  @container studio (max-width: 640px) {
    header { gap: 7px; padding: 0 8px 0 10px; }
    .time { min-width: 50px; font-size: var(--fs-sm); }
    .zoom { display: none; }
  }
</style>
