<script module lang="ts">
  /** What a drop, a paste or E brought, for the notice about it. */
  export type AddResult = {
    clips: number;
    segments: number;
    songs: number;
    photos: number;
    missing: number;
    other: number;
    /** Videos with nothing but rejected parts. */
    rejected: number;
    paths: string[];
    /** Where they went, in words. */
    where: string;
    /** Names of videos that couldn't be read, so they were left out. */
    unread?: string[];
    /** What they cut away where they landed: seconds, and of what. */
    covered?: string;
    /** Where the last of them ends. */
    end?: number;
    /** The film was put away while they were being read: they aren't in it. */
    late?: true;
    /** Take exactly these out again. Gives back how to put them back, if it did. */
    undo: () => (() => void) | void;
  };
  export type Note = (text: string, o?: { warn?: boolean; action?: { label: string; run: () => void }; about?: string }) => void;
</script>

<script lang="ts">
  // The Edit window's studio. It holds the edit (every change goes through
  // `change`, so every change can be undone) and what is known about its files;
  // the picture, the timeline, the panel and the export sheet each have their
  // own component. Design: docs/design/edit-tracks.md.
  import { onMount, untrack } from "svelte";
  import { api } from "$lib/api";
  import { allRejected, kept } from "$lib/segments";
  import { loadVideoFilmstrip } from "$lib/thumbnail-loader";
  import type { BeatInfo, ClipRef, EditExportRequest, ExportNow, FilmstripInfo, MediaProbe } from "$lib/types";
  import {
    History,
    MIN_S,
    PLAIN,
    SHAPES,
    STILL_FILE,
    STILL_S,
    addTrack,
    allAt,
    anyLinked,
    bringSound,
    clipById,
    clipsOf,
    closeAllGaps,
    closeBlack,
    closeGap,
    copyOf,
    covered,
    cutAt,
    cutAway,
    cuts,
    dropEmptyTracks,
    dropSilent,
    dropTrack,
    duplicate,
    emptyEdit,
    endOf,
    atTheEnd,
    everything,
    extent,
    filmLength,
    filmStart,
    find,
    broughtIn,
    land,
    inStep,
    isEmpty as nothingIn,
    isLinked,
    lengthOf,
    link,
    move,
    moving,
    newId,
    pastePuts,
    patch,
    patchSound,
    patchTrack,
    pictures,
    piecesLength,
    putDown,
    remove,
    removeAndClose,
    sameLook,
    seenAt,
    setDuration,
    setMark,
    slip,
    slips,
    soundsOf,
    trackNames,
    trim,
    under,
    unlink,
    withLinked,
    type Changed,
    type Clip,
    type Edit,
    type Kind,
    type Look,
    type Pieces,
    type Put,
    type ShapeId,
    type Sound,
    type Stop,
    type Take,
  } from "$lib/edit/model";
  import { keyOf, type KeyId } from "$lib/edit/keys";
  import { baseName, difference, frameAspect, norm, type Plan } from "$lib/edit/export";
  import { repath, type FileFacts, type Film } from "$lib/edit/film-file";
  import { clipsDragged, clipsFromDrop, films, isClipDrag, runtime, samePath } from "$lib/edit/films";
  import { MOD, REVEAL, ZOOM, isMac } from "$lib/platform";
  import ContextMenu, { type MenuEntry } from "./ContextMenu.svelte";
  import EditExport from "./edit/EditExport.svelte";
  import ExportBar from "./edit/ExportBar.svelte";
  import EditFrame from "./edit/EditFrame.svelte";
  import EditPanel from "./edit/EditPanel.svelte";
  import EditTimeline, { type DropPlace, type GapPick, type MenuOn, type Outline } from "./edit/EditTimeline.svelte";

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
    onpaste: (at?: DropPlace) => void;
    /** Clips or sounds were copied (or taken out). */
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
    held = false;
    settled();
    queueMicrotask(free);
  }
  // While something is dragged the film must stay what it was when it was picked
  // up: letting go writes what came of *that* one, and whatever changed meanwhile
  // would be gone. So the keys wait for the mouse, and so does what arrives by
  // itself: clips still being read, a file found to be silent or to have moved.
  let held = false;
  const busy = () => held || !!line?.busy();
  const later: (() => void)[] = [];
  function free() {
    while (later.length && !busy()) later.shift()!();
  }
  const letGo = () => new Promise<void>((r) => (busy() || later.length ? later.push(r) : r()));
  /** Change every step alike, undo's too: a fact about a file, not a change. */
  async function rewrite(fn: (e: Edit) => Edit) {
    await letGo();
    history.rewrite(fn);
    edit = history.now;
  }
  function settled() {
    canUndo = history.canUndo;
    canRedo = history.canRedo;
    if (sel.size) {
      const ids = new Set(everything(edit).map((f) => f.item.id));
      if ([...sel].some((id) => !ids.has(id))) sel = new Set([...sel].filter((id) => ids.has(id)));
    }
    gap = null;
    if (t > extent(edit)) seek(extent(edit));
  }
  /** Mid-drag: shown, but not a step until `commit`. */
  const preview = (next: Edit) => ((edit = next), (held = true));
  const commit = () => change(edit);
  const key = (id: KeyId) => keyOf(id, isMac);
  const revert = () => {
    edit = history.now;
    held = false;
    queueMicrotask(free);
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
  /** For the Undo under a message: takes that change back, never a later one. When
   *  more was done since, just `ids` come out; not when they covered something, that
   *  would stay gone without a word. Gives back how to do it again, if it did. */
  function undoer(ids: string[] = [], covers = false) {
    const after = history.now;
    return (): (() => void) | void => {
      if (history.now !== after && (covers || !ids.length)) return note(`More was changed since. ${key("undo")} goes back step by step.`, { about: "clips" });
      if (history.now === after) undo();
      else change(remove(edit, new Set(ids)));
      const now = history.now;
      return history.now === after ? undefined : () => void (history.now === now && (now === edit) && (canRedo ? redo() : undo()));
    };
  }

  let film = $derived(filmLength(edit));
  let empty = $derived(nothingIn(edit));
  let clips = $derived(clipsOf(edit));
  let sel = $state.raw<Set<string>>(new Set(first.view.sel.filter((id) => find(first.edit, id))));
  /** The gap that is selected, when one is. */
  let gap = $state.raw<GapPick | null>(null);
  let t = $state(0);
  let playing = $state(false);
  let speed = $state(1);
  let snap = $state(true);
  let tool = $state<"select" | "razor">("select");
  let tab = $state<"look" | "clip" | "sound">("look");
  let whole = $state(true);
  let panelOpen = $state(true);
  let full = $state(false);
  let sheet = $state(false);
  let menu = $state<{ x: number; y: number; entries: MenuEntry[] } | null>(null);
  let frame = $state<ReturnType<typeof EditFrame> | null>(null);
  let line = $state<ReturnType<typeof EditTimeline> | null>(null);

  const stillsOf = (ids: Set<string>) => new Set(clips.filter((c) => c.still && ids.has(c.id)).map((c) => c.id));
  /** The clip the panel talks about: the selected one, else the one you see. */
  let current = $derived<Clip | null>(clips.find((c) => sel.has(c.id)) ?? seenAt(edit, t));
  let reach = $derived.by(() => {
    const picked = clips.filter((c) => sel.has(c.id)).map((c) => c.id);
    return new Set(picked.length ? picked : current ? [current.id] : []);
  });
  let slipped = $derived(slips(edit));

  // ── what is known about the files ───────────────────────────────────────
  let probes = $state<Record<string, MediaProbe>>({});
  /** Where each file is loaded from. Not there: not known yet; null: it can't be
   *  had, so the film runs on without it. */
  let urls = $state<Record<string, string | null>>({});
  /** How often a file has come back: a page doesn't ask for an address again that
   *  has failed once. */
  const returns: Record<string, number> = {};
  const address = (path: string, file = path) => api.fileSrc(file) + (returns[path] ? `#${returns[path]}` : "");
  let posters = $state<Record<string, string | null>>({});
  let strips = $state<Record<string, FilmstripInfo | null>>({});
  /** Songs: how loud, and where the beats are. */
  let songs = $state<Record<string, BeatInfo | null>>({});
  /** How loud every file with sound in the film is. (Typed arrays: a plain one
   *  would be watched number by number, and drawing it reads thousands.) */
  let waves = $state<Record<string, Outline | null>>({});
  /** Files that aren't where they were, and files that are but can't be used. */
  let gone = $state.raw<Set<string>>(new Set());
  let bad = $state<Record<string, string>>({});
  /** Files that are there and couldn't be read (another program has them, or they are
   *  damaged). Tried again now and then: how often so far. */
  let unread = $state.raw<ReadonlyMap<string, number>>(new Map());
  function readable(path: string, yes: boolean) {
    if (yes ? !unread.has(path) : gone.has(path)) return;
    const next = new Map(unread);
    if (yes) next.delete(path);
    else next.set(path, (next.get(path) ?? 0) + 1);
    unread = next;
  }
  /** Files known to be there (and this window may open them). */
  let ready = $state.raw<Set<string>>(new Set());
  const facts: Record<string, FileFacts> = { ...first.files };
  let making = $state<string | null>(null);
  let sizes = $derived(Object.fromEntries(Object.entries(probes).map(([p, x]) => [p, { w: x.width, h: x.height }]).filter(([, s]) => (s as { w: number }).w)) as Record<string, { w: number; h: number }>);
  let videoPaths = $derived([...new Set(clips.map((c) => c.path))]);
  let soundPaths = $derived([...new Set(soundsOf(edit).map((s) => s.path))]);
  let reading = $derived(videoPaths.some((p) => !probes[p] && !gone.has(p) && !unread.has(p)));
  /** Those of the film nothing is known about: without them it can't be exported. */
  let cannot = $derived(videoPaths.filter((p) => !probes[p] && !gone.has(p) && unread.has(p)));

  // Every probe is an ffmpeg process: a few at a time, or a big drop pins the
  // computer.
  const asked = new Map<string, Promise<MediaProbe | null>>();
  /** The photos among them. They are shown, and exported, as an upright picture
   *  of up to 3840 pixels that FoxCull makes from the file: RAW and HEIC too. */
  const photos = new Set(clipsOf(first.edit).filter((c) => c.still).map((c) => c.path));
  const making3840 = new Map<string, Promise<MediaProbe>>();
  function photo(path: string): Promise<MediaProbe> {
    const had = making3840.get(path);
    if (had) return had;
    const p = drawPhoto(path)
      .catch((why) => {
        // Without a word about it the player would wait for this picture for ever.
        if (!gone.has(path)) urls[path] = null;
        throw why;
      })
      .finally(() => making3840.delete(path));
    making3840.set(path, p);
    return p;
  }
  async function drawPhoto(path: string): Promise<MediaProbe> {
    const src = address(path, await api.loupeSrc(path, 3840));
    const pic = new Image();
    pic.src = src;
    await pic.decode();
    if (!gone.has(path)) urls[path] = src;
    delete bad[path];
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
        // Nothing in it: ffmpeg couldn't open the file (its drive went away, another
        // program holds it). That isn't "no sound", or its sound would be taken out
        // of the film for good. Asked again the next time.
        if (!info?.width && !info?.duration) {
          asked.delete(path);
          readable(path, false);
          return null;
        }
        readable(path, true);
        probes[path] = info;
        // Filmed without sound, and only known now: it has none on the timeline.
        if (info.audio === false && info.width && !photos.has(path) && soundsOf(edit).some((s) => s.path === path)) void rewrite((e) => dropSilent(e, path));
        return info;
      } catch {
        asked.delete(path);
        readable(path, false);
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
    if (urls[path] || bad[path]) return;
    if (photos.has(path))
      return void photo(path).catch((e) => {
        if (gone.has(path)) return;
        bad[path] = `${baseName(path)} can't be shown here`;
        note(`${bad[path]}: ${e}`, { warn: true, about: path });
      });
    const proxy = await api.videoProxyCached(path).catch(() => null);
    if (!gone.has(path)) urls[path] = address(path, proxy ?? path);
  }

  // Are they there? Asked once for each file, all of a film's in one go; the
  // answer also says whether what the film remembers about a file still holds.
  const asking = new Set<string>();
  let alive = true;
  $effect(() => {
    const paths = [...new Set([...videoPaths, ...soundPaths])].filter((p) => !asking.has(p));
    if (!paths.length) return;
    paths.forEach((p) => asking.add(p));
    untrack(() => void look(paths, true));
  });
  async function look(paths: string[], opening = false): Promise<string[]> {
    const got = await films.files(paths);
    if (!alive) return [];
    const there: string[] = [];
    const lost: string[] = [];
    const other: string[] = [];
    paths.forEach((p, i) => {
      const f = got[i];
      const had = facts[p];
      if (!f) {
        // What the film remembers of it still gives the film its shape.
        if (had?.probe && !probes[p]) probes[p] = had.probe;
        return void lost.push(p);
      }
      there.push(p);
      const same = had?.size === f.size && had.mtime === f.mtime;
      if (had && !same) {
        // What was known about it is about another file.
        delete probes[p];
        asked.delete(p);
        if (had.size && had.size !== f.size) other.push(p);
      }
      // (Which kind of HDR a clip has wasn't asked before.)
      if (same && had.probe && !(had.probe.hdr && had.probe.pq == null) && !probes[p]) {
        probes[p] = had.probe;
        asked.set(p, Promise.resolve(had.probe));
      }
      facts[p] = { ...f, probe: same ? had.probe : null };
    });
    if (there.length) {
      for (const p of there.filter((p) => gone.has(p))) {
        returns[p] = (returns[p] ?? 0) + 1;
        delete bad[p]; // whatever went wrong, its drive was going
        // What was cut short is made after all.
        for (const made of [strips, posters, waves]) if (!made[p]) delete made[p];
        if (AUDIO.test(p) && waves[p]) urls[p] = address(p);
        else delete urls[p];
      }
      gone = new Set([...gone].filter((p) => !there.includes(p)));
      ready = new Set([...ready, ...there]);
    }
    // Cameras start over with the same names: the card may hold another clip now.
    if (other.length) note(`${other.map(baseName).join(", ")} ${other.length === 1 ? "isn't the file it was" : "aren't the files they were"} when this film was made. Have a look at ${other.length === 1 ? "that clip" : "those clips"} before you export.`, { warn: true, about: "other" });
    const news = lost.filter((p) => !gone.has(p));
    if (news.length) {
      gone = new Set([...gone, ...news]);
      for (const p of news) urls[p] = null;
      void hunt(news, opening);
    }
    return there;
  }
  /** A catalog may know where they went; else say so, once. A file whose drive is
   *  away didn't go anywhere: only when a film is opened may its drive have got
   *  another letter since. */
  async function hunt(lost: string[], opening: boolean) {
    const found = await films.find(lost.map((path) => ({ path, size: facts[path]?.size ?? 0 })), opening);
    if (!alive) return;
    const pairs = lost.flatMap((p, i): [string, string][] => (found[i] ? [[p, found[i]]] : []));
    if (pairs.length) {
      await follow(pairs);
      note(`${pairs.length === 1 ? `${baseName(pairs[0][0])} had moved` : `${pairs.length} files had moved`}: found ${pairs.length === 1 ? "it" : "them"} again.`);
    }
    if (lost.some((p) => gone.has(p))) sayAway();
  }
  /** All that are missing by now, not only the last found out. */
  function sayAway() {
    const left = [...gone];
    note(`${left.length === 1 ? `${baseName(left[0])} isn't` : `${left.length} files aren't`} where ${left.length === 1 ? "it was" : "they were"}. If ${left.length === 1 ? "its" : "their"} drive is unplugged, plug it in and ${left.length === 1 ? "it comes" : "they come"} back by ${left.length === 1 ? "itself" : "themselves"}.`, {
        warn: true,
        about: "away",
        action: { label: "Find it…", run: () => void findFile(left[0]) },
      });
  }
  /** Files moved: every step of the undo list follows. */
  export async function follow(pairs: [string, string][]) {
    const before = history.now;
    await rewrite((e) => repath(e, pairs, samePath));
    if (!alive || edit === before) return;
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
    await follow(pairs);
    if (pairs.length > 1) note(`The others were in the same folder: ${pairs.length} files are back.`, { about: "away" });
    else stillAway();
  }
  /** A drive was plugged in, or unplugged: looks for what is missing and at one
   *  file of each drive (`all`: at every file). */
  let checking = false;
  export async function recheck(all = false) {
    if (checking) return;
    checking = true;
    try {
      const here = [...ready].filter((p) => !gone.has(p));
      const drives = new Map(here.map((p) => [driveOf(p), p]));
      const missed = new Set(gone);
      const there = await look([...gone, ...(all ? here : drives.values())]);
      const left = here.filter((p) => !gone.has(p));
      // One is gone: are the others on its drive?
      if (!all && here.some((p) => gone.has(p))) await look(left.filter((p) => gone.has(drives.get(driveOf(p))!)));
      if (there.some((p) => missed.has(p))) stillAway();
      await readAgain(all);
    } finally {
      checking = false;
    }
  }
  /** Those that couldn't be read: a few times by itself, then when he comes back to
   *  the window or asks for it (`all`). */
  async function readAgain(all: boolean) {
    for (const p of cannot) {
      if (!all && (unread.get(p) ?? 0) > 3) continue;
      if (await probe(p)) delete bad[p];
      if (!urls[p]) void locate(p);
    }
  }
  const driveOf = (p: string) => /^([a-z]:|\\\\[^\\]+\\[^\\]+|\/Volumes\/[^/]+)/i.exec(p)?.[0].toLowerCase() ?? "";
  /** Some came back, which the clips show: the notice about them goes, or says
   *  what is still missing. */
  const stillAway = () => (gone.size ? sayAway() : note("", { about: "away" }));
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
    for (const c of clips) if (c.still) photos.add(c.path);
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
  // How loud each sound is, for its outline. A song's beats come with that, and
  // asking for them also lets the window play it.
  const AUDIO = /\.(mp3|m4a|aac|wav|flac|ogg|oga|opus|aiff?|wma)$/i;
  $effect(() => {
    const paths = soundPaths.filter((p) => ready.has(p));
    untrack(() => {
      for (const p of paths) {
        // Also when its outline is known: after its drive came back it has no address,
        // and with its picture gone from the film nobody else asks for one.
        if (!AUDIO.test(p)) void locate(p);
        if (p in waves) continue;
        waves[p] = null;
        if (!AUDIO.test(p)) {
          films
            .wave(p)
            .then((w) => {
              waves[p] = { wave: Uint8Array.from(w.wave), rate: w.wave_rate, top: 100 };
            })
            .catch(() => {}); // it plays without a picture of it
          continue;
        }
        api
          .analyzeBeats(p)
          .then((b) => {
            songs[p] = b;
            waves[p] = { wave: Float32Array.from(b.wave), rate: b.wave_rate, top: 1, beats: b.major };
            urls[p] = address(p);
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
    if (making || photos.has(path) || gone.has(path) || bad[path] || urls[path] !== address(path)) return;
    // Its drive may have been unplugged this moment.
    if (!(await look([path])).length) return void recheck(true);
    making = `Making a copy of ${baseName(path)} this window can play…`;
    try {
      urls[path] = address(path, await api.videoProxy(path));
    } catch (e) {
      if (gone.has(path)) return;
      bad[path] = `${baseName(path)} can't be shown here`;
      urls[path] = null;
      note(`${baseName(path)} can't be shown here: ${e}`, { warn: true });
    } finally {
      making = null;
    }
  }

  /** What most of the film was shot in. */
  let usual = $derived(norm(edit, probes));
  let fps = $derived(Math.min(60, usual?.fps || 30));
  const differs = (path: string) => (!photos.has(path) && videoPaths.length > 1 ? difference(probes[path], usual) : null);

  // ── bringing clips in ───────────────────────────────────────────────────
  /** Library clips as clips of the film: each in/out range marked there is a
   *  piece of its own, a photo shows for a few seconds. In the order they were
   *  filmed. Missing files are counted, not lost quietly. */
  async function toTakes(refs: ClipRef[]): Promise<{ takes: Take[]; res: AddResult }> {
    const res: AddResult = { clips: 0, segments: 0, songs: 0, photos: 0, missing: 0, other: 0, rejected: 0, paths: [], where: "", undo: () => {} };
    // New clips join the look the film has, when it has one look.
    const look = clips.length && clips.every((c) => sameLook(c.look, clips[0].look)) ? clips[0].look : PLAIN;
    const usable = refs.filter((r) => {
      if (r.kind === "audio") return false; // songsFrom takes those
      if (r.missing) res.missing++;
      else if (isPhoto(r)) return true;
      else if (r.kind !== "video") res.other++;
      else if (allRejected(r.ranges)) res.rejected++;
      else return true;
      return false;
    });
    for (const r of usable) if (isPhoto(r)) photos.add(r.path);
    const infos = await Promise.all(usable.map((r) => probe(r.path)));
    const when = usable.map((r, i) => infos[i]?.captured ?? r.mtime ?? 0);
    const takes: Take[] = [];
    for (const i of usable.map((_, i) => i).sort((a, b) => when[a] - when[b] || a - b)) {
      const r = usable[i];
      // How long it is isn't known: a clip of a made-up length is no clip.
      if (!isPhoto(r) && !infos[i]) {
        (res.unread ??= []).push(r.name);
        continue;
      }
      res.paths.push(r.path);
      const about = { path: r.path, name: r.name, start: 0 };
      const framed = { cropX: 0.5, cropY: 0.5, zoom: 1, look };
      if (isPhoto(r)) {
        const from = STILL_FILE / 2;
        takes.push({ clip: { id: newId(), ...about, inS: from, outS: from + STILL_S, duration: STILL_FILE, ...framed, still: true }, sound: null });
        res.photos++;
        continue;
      }
      const whole = Math.max(MIN_S, infos[i]?.duration || 1);
      let cuts = kept(r.ranges)
        .map((x) => ({ inS: Math.max(0, Math.min(x.in_s, whole - MIN_S)), outS: Math.min(whole, Math.max(x.out_s, 0)) }))
        .filter((x) => x.outS - x.inS >= MIN_S);
      if (!cuts.length) cuts = [{ inS: 0, outS: whole }];
      const silent = infos[i]?.audio === false;
      for (const cut of cuts)
        takes.push({
          clip: { id: newId(), ...about, ...cut, duration: whole, ...framed },
          sound: silent ? null : { id: newId(), ...about, ...cut, duration: whole, volume: 1, fadeIn: 0, fadeOut: 0 },
        });
      res.clips++;
      res.segments += cuts.length;
    }
    return { takes, res };
  }
  const isPhoto = (r: ClipRef) => r.kind === "image" || r.kind === "raw";
  /** Add at a place, or (E in the library) at the end of the first track. */
  export async function addClips(refs: ClipRef[], at: DropPlace | null = null): Promise<AddResult> {
    const { takes, res } = await toTakes(refs);
    const songs = await Promise.all(refs.filter((r) => r.kind === "audio").map((r) => songFrom(r.path)));
    // From here to `change` nothing waits: what he did meanwhile is in `edit`.
    await letGo();
    if (!alive) return { ...res, late: true };
    const was = edit;
    const puts = at ? putsAt(takes, songs, at.t, at.track, at.kind) : broughtIn(takes, songs, atTheEnd(edit), { t: songPlace(edit), track: 1 });
    const ids = puts.map((p) => p.item.id);
    if (ids.length) {
      res.songs = songs.length;
      res.covered = at?.aside ? "" : coversSaid(covered(edit, puts));
      if (takes.length) res.where = !at ? (clips.length ? "at the end" : "") : puts[0].track ? `on V${puts[0].track + 1}` : "";
      // The same as what was drawn while it was held.
      change(land(edit, puts, !!at?.aside));
      res.undo = undoer(ids, !!res.covered);
      // Several don't stay selected: the next thing is to drag one of them, and
      // that would take all along.
      sel = takes.length + songs.length > 1 ? new Set() : new Set(ids);
      if (nothingIn(was)) seek(0);
      await line?.grew();
      const mine = new Set(ids);
      const all = everything(edit).filter((f) => mine.has(f.item.id));
      res.end = Math.max(0, ...all.map((f) => endOf(f.item)));
      if (all.length) line?.reveal(Math.min(...all.map((f) => f.item.start)), Math.max(...all.map((f) => endOf(f.item))));
      if (!takes.length) tab = "sound";
    }
    return res;
  }
  /** Where a song goes when nobody says: at the start, or after the last one. */
  const songPlace = (e: Edit) => Math.max(0, ...(e.audio[1]?.items ?? []).slice(-1).map(endOf));
  /** "They cover 2.1 s of DJI_0012.MP4" for the notice after a drop. */
  function coversSaid(hits: ReturnType<typeof covered>): string {
    const seen = hits.some((h) => h.kind === "video") ? hits.filter((h) => h.kind === "video") : hits;
    if (seen.reduce((s, h) => s + h.b - h.a, 0) < 0.05) return "";
    const names = [...new Set(seen.map((h) => find(edit, h.id)?.item.name))];
    return `${seen.reduce((s, h) => s + h.b - h.a, 0).toFixed(1)} s of ${names.length === 1 ? names[0] : `${names.length} clips`}`;
  }

  /** Those of `refs` the film doesn't have yet. A clip whose marked parts are
   *  new comes back with only those. */
  export function unused(refs: ClipRef[]): ClipRef[] {
    const have = [...clips, ...soundsOf(edit)];
    return refs.flatMap((r) => {
      if (isPhoto(r)) return have.some((c) => samePath(c.path, r.path)) ? [] : [r];
      const mine = have.filter((c) => samePath(c.path, r.path));
      if (!mine.length || allRejected(r.ranges)) return [r];
      const ranges = kept(r.ranges).filter((x) => !mine.some((c) => Math.min(c.outS, x.out_s) - Math.max(c.inS, x.in_s) > 0.5 * Math.min(x.out_s - x.in_s, c.outS - c.inS)));
      return ranges.length ? [{ ...r, ranges }] : [];
    });
  }
  // ── a drag from the library over the timeline ───────────────────────────
  /** What is being dragged in, once it's known. */
  let carried = $state.raw<{ takes: Take[]; songs: Sound[] } | null>(null);
  let carrying = 0;
  async function incoming(e: DragEvent | null) {
    const mine = ++carrying;
    carried = null;
    if (!e) return;
    const refs = await clipsDragged(e);
    if (mine !== carrying || !refs?.length) return;
    const { takes } = await toTakes(refs);
    const heard = await Promise.all(refs.filter((r) => r.kind === "audio").map((r) => songFrom(r.path)));
    if (mine === carrying) carried = { takes, songs: heard };
  }
  const putsFor = (t: number, track: number, kind: Kind) => (carried ? putsAt(carried.takes, carried.songs, t, track, kind) : []);
  /** Songs dropped on a picture track go to A2, clips dropped on a sound track to V1. */
  function putsAt(takes: Take[], songs: Sound[], t: number, track: number, kind: Kind): Put[] {
    return broughtIn(takes, songs, { t, track: kind === "video" ? track : 0 }, { t, track: kind === "audio" ? track : 1 });
  }

  // ── copy and paste ──────────────────────────────────────────────────────
  /** The tracks clicked last: pasted things go there. */
  let spot = { video: 0, audio: 1 };
  /** Where a paste goes: the playhead, on the track clicked last. */
  export const pastePlace = (aside = false): DropPlace => ({ t, track: Math.min(spot.video, edit.video.length - 1), kind: "video", aside });
  /** "DJI_0012.MP4", or "3 pieces". A clip and its sound are one thing. */
  function called(ids: Set<string>) {
    const all = everything(edit).filter((f) => ids.has(f.item.id));
    const n = new Set(all.map((f) => f.item.link ?? f.item.id)).size;
    return n === 1 ? all[0].item.name : `${n} pieces`;
  }
  export function copySelected(cut = false) {
    const p = copyOf(edit, sel);
    if (!p) return note("Click a clip first, then copy it.");
    oncopied(p);
    note(`${cut ? "Taken out" : "Copied"}: ${called(sel)}. Put the playhead where it goes and press ${key("paste")}.`, { about: "clips" });
    if (cut) change(remove(edit, sel));
  }
  export function pastePieces(p: Pieces, at: DropPlace) {
    const puts = pastePuts(edit, p, at.t, { video: at.kind === "video" ? at.track : spot.video, audio: at.kind === "audio" ? at.track : spot.audio });
    // On every track it lands on, pictures and sounds.
    const covers = at.aside ? "" : coversSaid(covered(edit, puts));
    change(putDown(edit, puts, at.aside));
    const ids = puts.map((x) => x.item.id);
    const back = undoer(ids, !!covers);
    sel = new Set(ids);
    // The next paste goes after it.
    seek(Math.min(extent(edit), at.t + piecesLength(p)));
    note(covers ? `What you pasted covers ${covers}. ${key("pasteAside")} moves the rest aside instead.` : "", { about: "clips", action: { label: "Undo", run: back } });
  }
  export const isEmpty = () => nothingIn(edit);

  /** What just arrived and doesn't match, and what the export does about it. */
  export async function compatNotes(paths: string[]): Promise<string[]> {
    const distinct = [...new Set(paths)];
    await Promise.all([...distinct, ...videoPaths].map(probe));
    const out: string[] = [];
    const blind = distinct.filter((p) => !probes[p]?.width);
    if (blind.length) out.push(`Couldn't read ${blind.map(baseName).join(", ")}. ${blind.length === 1 ? "It" : "They"} may not play or export.`);
    const off = distinct.map((p) => ({ p, why: differs(p) })).filter((x) => x.why);
    if (off.length && usual)
      out.push(
        `${off.length === 1 ? `${baseName(off[0].p)} differs from most of the film (${off[0].why})` : `${off.length} clips differ from most of the film (marked ≠)`}. All of it is exported at ${usual.width} × ${usual.height}, ${fps} fps, as most of it was filmed.`,
      );
    return out;
  }

  // ── keeping it ──────────────────────────────────────────────────────────
  /** The film as it stands, for its file. A drag in progress isn't in it. */
  export function snapshot(): Pick<Film, "edit" | "view" | "files"> {
    const e = history.now;
    const used = new Set(everything(e).map((f) => f.item.path));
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
  function stepFrames(n: number) {
    frame?.pause();
    seek(Math.round((t + n / fps) * fps) / fps);
  }
  /** To the cut before or after the playhead. */
  function toCut(dir: -1 | 1) {
    const all = cuts(edit);
    seek(dir > 0 ? (all.find((c) => c > t + 0.01) ?? extent(edit)) : (all.filter((c) => c < t - 0.01).pop() ?? 0));
  }

  // ── what the keys, the buttons and the menus do ─────────────────────────
  const STOPS: Record<Stop, string> = { footage: "The clip has no more footage there.", clip: "The next clip is in the way.", start: "The film starts there.", short: "It can't get shorter than that." };
  /** After closing up: which tracks couldn't come along. */
  function closed(r: Changed, was = edit) {
    if (r.edit === was) return;
    change(r.edit);
    if (r.stayed.length) {
      const names = trackNames(edit, r.stayed);
      note(`${names.join(" and ")} stayed where ${names.length === 1 ? "it was: something on it was" : "they were: something on them was"} in the way.`, { action: { label: "Undo", run: undoer() } });
    }
  }
  function cutHere(all = false) {
    const ids = all ? allAt(edit, t) : under(edit, t, sel);
    const next = cutAt(edit, t, ids);
    if (next === edit) return note("There's nothing to cut here: the playhead is on a cut or in a gap.", { about: "cut" });
    change(next);
  }
  function razor(id: string, at: number, how: "one" | "all" | "alone") {
    const next = cutAt(edit, at, how === "all" ? allAt(edit, at) : how === "alone" ? new Set([id]) : withLinked(edit, [id]));
    if (next !== edit) change(next);
  }
  function dropSide(edge: "in" | "out") {
    const r = cutAway(edit, t, sel, edge);
    if (!r) return note("Put the playhead inside a clip first.", { about: "cut" });
    if (r.edit === edit) return note(r.stayed.length ? "Something is in the way." : "There's nothing to cut away there.", { about: "cut" });
    closed(r);
    seek(r.t);
  }
  function deleteSelected(close = false) {
    if (gap) {
      closed(closeGap(edit, gap.kind, gap.track, gap));
      return;
    }
    if (!sel.size) return;
    if (close) closed(removeAndClose(edit, sel));
    else change(remove(edit, sel));
  }
  function toggleLink() {
    if (!sel.size) return note("Click a clip first.");
    if (anyLinked(edit, sel)) return change(unlink(edit, sel));
    const next = link(edit, sel);
    if (next === edit) return note("Select a picture and a sound (Shift + click), then link them.");
    change(next);
    sel = withLinked(edit, sel);
  }
  function duplicateSelected() {
    if (!sel.size) return note("Click a clip first, then duplicate it.");
    const r = duplicate(edit, sel);
    change(r.edit);
    sel = new Set(r.ids);
  }
  function nudge(frames: number) {
    if (!sel.size) return note("Click a clip first.", { about: "cut" });
    const how = { dt: frames / fps, tracks: 0, held: [...sel][0] };
    const m = moving(edit, sel, how);
    if (!m || !m.dt) return;
    // A tap must not eat a frame of the neighbour.
    if (covered(m.rest, m.puts).length) return note(frames > 0 ? STOPS.clip : "The clip before is in the way.", { about: "cut" });
    change(move(edit, sel, how), "nudge");
  }
  function selectHere() {
    const c = seenAt(edit, t);
    sel = c ? withLinked(edit, [c.id]) : allAt(edit, t);
    gap = null;
  }
  function mark(edge: "in" | "out") {
    change(setMark(edit, edge, t));
  }
  /** What a key of the table does. False: the window has to. */
  export function act(id: KeyId): boolean {
    if (busy() && id !== "snap") return true;
    const does: Partial<Record<KeyId, () => unknown>> = {
      play: togglePlay,
      back: () => frame?.shuttle(-1),
      ahead: () => frame?.shuttle(1),
      stop: () => frame?.pause(),
      frameBack: () => stepFrames(-1),
      frameOn: () => stepFrames(1),
      framesBack: () => stepFrames(-5),
      framesOn: () => stepFrames(5),
      cutBefore: () => toCut(-1),
      cutAfter: () => toCut(1),
      start: () => seek(t > filmStart(edit) || t < 0.001 ? filmStart(edit) : 0),
      end: () => seek(film),
      select: () => (tool = "select"),
      razor: () => (tool = "razor"),
      snap: () => (snap = !snap),
      cut: () => cutHere(),
      cutAll: () => cutHere(true),
      dropBefore: () => dropSide("in"),
      dropAfter: () => dropSide("out"),
      remove: () => deleteSelected(),
      removeClose: () => deleteSelected(true),
      link: toggleLink,
      copy: () => copySelected(),
      take: () => copySelected(true),
      twice: duplicateSelected,
      all: () => (sel = new Set(everything(edit).map((f) => f.item.id))),
      here: selectHere,
      nudgeBack: () => nudge(-1),
      nudgeOn: () => nudge(1),
      markIn: () => mark("in"),
      markOut: () => mark("out"),
      unmark: () => change(setMark(edit, "in", null)),
      undo,
      redo,
      export: () => openExport(),
      zoomIn: () => line?.zoomBy(1.43),
      zoomOut: () => line?.zoomBy(0.7),
      whole: () => void line?.zoomFit(),
    };
    const run = does[id];
    if (!run) return false;
    run();
    return true;
  }
  /** Esc: a drag, then the razor, then full screen, then the selection. False =
   *  nothing to do. */
  export function escape(): boolean {
    if (line?.abort()) return true;
    if (frame?.abort()) return (revert(), true);
    if (tool !== "select") return ((tool = "select"), true);
    if (full) return ((full = false), true);
    if (sel.size || gap) return ((sel = new Set()), (gap = null), true);
    return false;
  }
  export function clear() {
    if (empty) return;
    change(emptyEdit(edit.shape));
    note("Cleared.", { action: { label: "Undo", run: undoer() } });
  }
  export const isBusy = () => busy();
  export const isFull = () => full;
  export const setFull = (on: boolean) => (full = on && !empty);

  function setLook(l: Look, key: string) {
    change(patch(edit, whole ? "all" : reach, { look: l }), key && `${key}-${whole}`);
  }
  async function songFrom(path: string): Promise<Sound> {
    const info = await probe(path);
    const duration = Math.max(1, info?.duration || 180);
    return { id: newId(), path, name: baseName(path), start: 0, inS: 0, outS: duration, duration, volume: 1, fadeIn: 0, fadeOut: 1 };
  }
  async function pickSong() {
    const path = await api.pickAudio();
    if (!path) return;
    const s = await songFrom(path);
    await letGo();
    change(putDown(edit, [{ kind: "audio", track: 1, item: { ...s, start: songPlace(edit) } }]));
    sel = new Set([s.id]);
    tab = "sound";
  }
  function reframe(id: string, p: { cropX?: number; cropY?: number; zoom?: number }, done: boolean) {
    if (p.zoom != null) return change(patch(edit, new Set([id]), p), `zoom-${id}`);
    if (Object.keys(p).length) preview(patch(edit, new Set([id]), p));
    if (done) commit();
  }

  function openMenu(e: MouseEvent, on: MenuOn, at: number) {
    e.preventDefault();
    e.stopPropagation();
    if (busy()) return;
    const paste = (kind: Kind, track: number): MenuEntry => ({ label: at < 0 ? "Paste at the playhead" : "Paste here", icon: "⇥", keys: key("paste"), action: () => onpaste({ t: at < 0 ? t : at, track, kind, aside: false }) });
    if (!on || !("id" in on)) {
      const kind = on?.kind ?? "video";
      const track = on?.track ?? 0;
      const name = `${kind === "video" ? "V" : "A"}${track + 1}`;
      const its = edit[kind][track];
      const entries: MenuEntry[] = [];
      if (on && "gap" in on)
        entries.push(
          { label: `Close this gap (${(on.gap.b - on.gap.a).toFixed(1)} s)`, icon: "⇤", keys: key("remove"), action: () => closed(closeGap(edit, kind, track, on.gap)) },
          { label: `Close all gaps on ${name}`, icon: "⇤", action: () => closed(closeAllGaps(edit, kind, track)) },
          { separator: true },
        );
      entries.push(
        paste(kind, track),
        { label: "Add a song…", icon: "♫", action: () => void pickSong() },
        { separator: true },
        { label: `Select everything on ${name}`, icon: "▦", disabled: !its?.items.length, action: () => (sel = withLinked(edit, (its?.items ?? []).map((c) => c.id))) },
        { label: kind === "video" ? (its?.off ? `Show ${name}` : `Hide ${name}`) : its?.off ? `Hear ${name}` : `Silence ${name}`, icon: "◐", disabled: !its, action: () => its && change(patchTrack(edit, its.id, { off: !its.off })) },
        { label: kind === "video" ? "Add a picture track" : "Add a sound track", icon: "+", action: () => change(addTrack(edit, kind)) },
        { label: `Remove ${name}${its?.items.length ? " and what's on it" : ""}`, icon: "×", disabled: !its || edit[kind].length < 2, danger: !!its?.items.length, action: () => its && change(dropTrack(edit, its.id)) },
        { label: "Remove empty tracks", icon: "×", action: () => change(dropEmptyTracks(edit)) },
        ...(edit.markIn != null || edit.markOut != null ? [{ separator: true } as MenuEntry, { label: "Take the export's marks away", icon: "×", keys: key("unmark"), action: () => change(setMark(edit, "in", null)) } as MenuEntry] : []),
      );
      menu = { x: e.clientX, y: e.clientY, entries };
      return;
    }
    const { id } = on;
    if (!sel.has(id)) sel = withLinked(edit, [id]);
    gap = null;
    const f = find(edit, id);
    if (!f) return;
    const item = f.item;
    const clip = f.kind === "video" ? f.item : null;
    const linked = anyLinked(edit, sel);
    const entries: MenuEntry[] = [];
    if (gone.has(item.path)) entries.push({ label: "Find this file…", icon: "🔎", action: () => void findFile(item.path) }, { separator: true });
    const off = slipped.get(id);
    if (off) entries.push({ label: "Put picture and sound back in step", icon: "⇆", action: () => change(inStep(edit, off.sound)) }, { separator: true });
    entries.push(
      { label: "Cut at the playhead", icon: "✂", keys: key("cut"), action: () => cutHere() },
      { separator: true },
      { label: "Copy", icon: "⧉", keys: key("copy"), action: () => copySelected() },
      { label: "Take out, to paste elsewhere", icon: "✂", keys: key("take"), action: () => copySelected(true) },
      paste(f.kind, f.track),
      { label: "Duplicate", icon: "+", keys: key("twice"), action: duplicateSelected },
      { separator: true },
      { label: linked ? "Unlink picture and sound" : "Link picture and sound", icon: "⛓", keys: key("link"), disabled: !linked && sel.size < 2, action: toggleLink },
    );
    if (clip && !clip.still && probes[clip.path]?.audio !== false && !(clip.link && soundsOf(edit).some((s) => s.link === clip.link)))
      entries.push({ label: "Bring its sound back", icon: "♪", action: () => change(bringSound(edit, clip.id)) });
    if (clip && clips.length > 1) {
      entries.push({ separator: true }, { label: "Use its look everywhere", icon: "◐", action: () => change(patch(edit, "all", { look: clip.look })) });
      if (edit.shape !== "original") entries.push({ label: "Use its framing everywhere", icon: "⌗", action: () => change(patch(edit, "all", { cropX: clip.cropX, cropY: clip.cropY, zoom: clip.zoom })) });
    }
    entries.push(
      { separator: true },
      { label: "Show in the library", icon: "▦", disabled: gone.has(item.path) || AUDIO.test(item.path), action: () => onlibrary(item.path) },
      { label: REVEAL, icon: "↗", disabled: gone.has(item.path), action: () => void api.reveal(item.path) },
      { separator: true },
      { label: "Remove", icon: "×", keys: key("remove"), danger: true, action: () => deleteSelected() },
      { label: "Remove, and close the gap", icon: "⇤", keys: key("removeClose"), danger: true, action: () => deleteSelected(true) },
    );
    menu = { x: e.clientX, y: e.clientY, entries };
  }

  // ── drops ───────────────────────────────────────────────────────────────
  async function dropped(e: DragEvent, at: DropPlace) {
    let refs: ClipRef[] = [];
    try {
      refs = await clipsFromDrop(e);
    } catch (why) {
      return note((why as Error).message, { warn: true });
    }
    // Known only now: a song dropped from Explorer goes to a sound track.
    const songsOnly = refs.length > 0 && refs.every((r) => r.kind === "audio");
    if (songsOnly && at.kind === "video") at = { ...at, kind: "audio", track: 1 };
    carrying++;
    carried = null;
    onadded(await addClips(refs, at));
  }

  // ── exporting ───────────────────────────────────────────────────────────
  export const openExport = () => {
    if (!clips.length) return;
    frame?.pause();
    const away = [...new Set(everything(edit).map((f) => f.item.path).filter((p) => gone.has(p)))];
    if (away.length)
      return note(`${away.length === 1 ? `${baseName(away[0])} can't be found` : `${away.length} files can't be found`}, so this film can't be exported yet. Plug the drive in, find ${away.length === 1 ? "it" : "them"}, or remove ${away.length === 1 ? "it" : "them"} from the film.`, {
        warn: true,
        action: { label: "Find it…", run: () => void findFile(away[0]) },
      });
    if (cannot.length) {
      const names = cannot.length > 2 ? `${cannot.length} clips` : cannot.map(baseName).join(" and ");
      return note(`${names} can't be read, so this film can't be exported yet. Close other programs that may be using ${cannot.length === 1 ? "it" : "them"} and try again, or remove ${cannot.length === 1 ? "it" : "them"} from the film.`, {
        warn: true,
        about: "unread",
        action: { label: "Try again", run: () => void readAgain(true).then(openExport) },
      });
    }
    sheet = true;
  };
  /** The frame on screen, as a picture beside the clip it's from. */
  async function saveFrame() {
    const p = pictures(edit).find((x) => t < x.end - 1e-4) ?? pictures(edit).at(-1);
    if (!p?.clip) return note("There's no picture here to save.");
    const c = p.clip;
    const s = SHAPES[edit.shape];
    const short = 1080;
    try {
      const out = await api.editSnapshot({
        path: c.path,
        time_s: Math.min(p.inS + (t - p.start), p.outS - 0.02),
        output_w: s.w ? (s.w >= s.h ? Math.round((short * s.w) / s.h) : short) : 0,
        output_h: s.w ? (s.w >= s.h ? short : Math.round((short * s.h) / s.w)) : 0,
        fit: s.w ? "crop" : "original",
        crop_x: c.cropX,
        crop_y: c.cropY,
        zoom: c.zoom,
        adjustments: c.look.adj,
        basename: `${c.name.replace(/\.[^.]+$/, "")}_frame`,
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
  /** The timeline's height, once it has been set by hand: else it takes what a
   *  screen like this has to spare. */
  let lineH = $state<number | null>(null);
  // The picture never gets less than 360 px beside the panel, nor 180 above
  // the timeline.
  let panelShown = $derived(panelOpen && w >= 640);
  let pw = $derived(Math.max(240, Math.min(panelW, w - 366)));
  let lh = $derived(Math.max(190, Math.min(lineH ?? Math.min(400, Math.max(250, h * 0.32)), h - 52 - 44 - 180)));
  function size(e: PointerEvent, axis: "x" | "y") {
    e.preventDefault();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const from = axis === "x" ? pw + e.clientX : lh + e.clientY;
    const mv = (ev: PointerEvent) => {
      if (axis === "x") panelW = Math.max(240, Math.min(460, from - ev.clientX));
      else lineH = Math.max(190, Math.min(h * 0.62, from - ev.clientY));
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
    const picked = plain ? null : clips.find((c) => sel.has(c.id) && !gone.has(c.path));
    onlibrary(picked?.path ?? null);
  }

  let goneNow = $derived.by(() => {
    const c = seenAt(edit, t) ?? (t >= film - 1e-3 ? (pictures(edit).at(-1)?.clip ?? null) : null);
    return !c ? null : gone.has(c.path) ? `${c.name} isn't connected` : (bad[c.path] ?? null);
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
        <span>{empty ? "Nothing in it yet" : `${clips.length} clip${clips.length === 1 ? "" : "s"} · ${runtime(film - filmStart(edit))}`}</span>
      {/if}
    </div>
    <div class="grp">
      <button class="ib" onclick={undo} disabled={!canUndo} title="Undo ({key("undo")})" aria-label="Undo"><svg viewBox="0 0 24 24"><path d="M9 14 4.5 9.5 9 5" /><path d="M4.5 9.5H15a5 5 0 0 1 0 10h-3" /></svg></button>
      <button class="ib" onclick={redo} disabled={!canRedo} title="Redo ({key("redo")})" aria-label="Redo"><svg viewBox="0 0 24 24"><path d="m15 14 4.5-4.5L15 5" /><path d="M19.5 9.5H9a5 5 0 0 0 0 10h3" /></svg></button>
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
    <button class="go" onclick={openExport} disabled={!clips.length} title="Export ({key("export")})">Export</button>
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
      onplaying={(on, rate) => ((playing = on), (speed = rate || 1))}
      onreframe={reframe}
      onlength={(path, s) => {
        // What plays is the length; the header can claim a few ms more. Not a
        // step of its own: undo must not bring back frames that don't exist.
        // Much shorter than ffmpeg said is a player that gave up, not a length.
        const said = probes[path]?.duration ?? 0;
        if (said && s < said - 1) return;
        if (setDuration(edit, path, s) !== edit) void rewrite((e) => setDuration(e, path, s));
      }}
      onunplayable={makePlayable}
    />
    {#if empty}
      <!-- A drop here starts the film (the window takes it). -->
      <div class="start">
        <strong>Bring in some clips</strong>
        <p>In the library, select videos or photos and press <kbd>E</kbd>. Or copy them there with <kbd>{MOD}C</kbd> and paste them here with <kbd>{MOD}V</kbd>, or drag them in. From Explorer works too. Parts you marked with <kbd>[</kbd> and <kbd>]</kbd> come in as clips of their own.</p>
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
        sounds={soundsOf(edit).filter((s) => sel.has(s.id) || (!!current?.link && s.link === current.link && !sel.size))}
        count={reach.size}
        crops={edit.shape !== "original"}
        poster={current ? (posters[current.path] ?? null) : null}
        probe={current ? (probes[current.path] ?? null) : null}
        differs={current ? differs(current.path) : null}
        {songs}
        keys={{ before: key("dropBefore"), after: key("dropAfter") }}
        onlook={setLook}
        onclip={(p, k) => change(patch(edit, "drift" in p ? stillsOf(reach) : reach, p), k && `${k}-${[...reach].join()}`)}
        onlasts={(s) => change([...stillsOf(reach)].reduce((e, id) => trim(e, id, "out", s - lengthOf(clipById(e, id)!), { aside: true }).edit, edit))}
        ontrim={(edge, v) => {
          if (!current) return;
          const r = trim(edit, current.id, edge, v - (edge === "in" ? current.inS : current.outS));
          if (r.stop) note(r.stop === "clip" && edge === "in" ? "The clip before is in the way." : STOPS[r.stop], { about: "cut" });
          change(r.edit);
        }}
        onhere={dropSide}
        onframing={() => current && change(patch(edit, "all", { cropX: current.cropX, cropY: current.cropY, zoom: current.zoom }))}
        ontrack={(id, gain) => change(patchTrack(edit, id, { gain }), `gain-${id}`)}
        onsound={(ids, p, k) => change(patchSound(edit, ids, p), k && `${k}-${[...ids].join()}`)}
        onslip={(id, inS) => {
          const s = find(edit, id);
          if (s) change(slip(edit, new Set([id]), inS - s.item.inS).edit, `slip-${id}`);
        }}
        onbring={() => current && change(bringSound(edit, current.id))}
        onselect={(id) => (sel = isLinked(edit, id) ? withLinked(edit, [id]) : new Set([id]))}
        onremove={(id) => change(remove(edit, new Set([id])))}
        onaddsong={pickSong}
      />
    </div>
  {/if}

  <div class="tools">
    {#if !full}
      <div class="left">
        <div class="seg" role="radiogroup" aria-label="Tool">
          <button class="tb" role="radio" aria-checked={tool === "select"} class:on={tool === "select"} onclick={() => (tool = "select")} title="Select and move ({key("select")})"><svg viewBox="0 0 24 24"><path d="M6 3.5 18.5 12l-5.6 1.2L10 18.8z" /></svg><span>Select</span></button>
          <button class="tb" role="radio" aria-checked={tool === "razor"} class:on={tool === "razor"} onclick={() => (tool = "razor")} title="Razor: a click on a clip cuts it there ({key("razor")}). With Shift every track, with Alt only the picture or the sound."><svg viewBox="0 0 24 24"><path d="M12 3v18M7 8l5-5 5 5M7 16l5 5 5-5" /></svg><span>Razor</span></button>
        </div>
        <button class="tb" class:on={snap} onclick={() => (snap = !snap)} aria-pressed={snap} title={snap ? `What you drag catches on edges, the playhead and beats (${key("snap")})` : `What you drag doesn't catch on anything (${key("snap")})`}><svg viewBox="0 0 24 24"><path d="M6 4v7a6 6 0 0 0 12 0V4h-3.5v7a2.5 2.5 0 0 1-5 0V4z" /><path d="M6 8h3.5M14.5 8H18" /></svg><span>Snap</span></button>
        <i class="bar2"></i>
        <button class="tb" onclick={() => cutHere()} disabled={empty} title="Cut at the playhead ({key("cut")})"><svg viewBox="0 0 24 24"><circle cx="6.5" cy="6.5" r="2.5" /><circle cx="6.5" cy="17.5" r="2.5" /><path d="M8.6 8 20 18.5M8.6 16 20 5.5" /></svg><span>Cut</span></button>
        <button class="tb" onclick={(e) => deleteSelected(e.shiftKey)} disabled={!sel.size && !gap} title="Remove what's selected ({key("remove")}). With Shift the gap closes too ({key("removeClose")})."><svg viewBox="0 0 24 24"><path d="M4 7h16M9 7V5h6v2M6.5 7l1 12.5h9l1-12.5" /></svg><span>Remove</span></button>
        <button class="tb" onclick={pickSong} title="Add a song"><svg viewBox="0 0 24 24"><path d="M9 18V5.5l10-2V16" /><circle cx="6.5" cy="18" r="2.5" /><circle cx="16.5" cy="16" r="2.5" /></svg><span>Song</span></button>
      </div>
    {/if}
    <div class="mid">
      <span class="time now">{clock(t)}</span>
      <button class="ib" onclick={() => toCut(-1)} disabled={empty} title="Cut before ({key("cutBefore")})" aria-label="To the cut before"><svg viewBox="0 0 24 24"><path d="M6 5v14" /><path d="M18 6.5v11L9.5 12z" class="solid" /></svg></button>
      <button class="ib play" onclick={togglePlay} disabled={empty} title="{playing ? "Pause" : "Play"} ({key("play")}). {key("back")}, {key("stop")} and {key("ahead")} play backwards, stop and play faster." aria-label={playing ? "Pause" : "Play"}>
        <svg viewBox="0 0 24 24">{#if playing}<path d="M7.5 5.5h3v13h-3zM13.5 5.5h3v13h-3z" class="solid" />{:else}<path d="M8.5 5.5v13l10-6.5z" class="solid" />{/if}</svg>
      </button>
      <button class="ib" onclick={() => toCut(1)} disabled={empty} title="Next cut ({key("cutAfter")})" aria-label="To the next cut"><svg viewBox="0 0 24 24"><path d="M18 5v14" /><path d="M6 6.5v11l8.5-5.5z" class="solid" /></svg></button>
      <span class="time">{#if playing && speed !== 1}<b>{speed < 0 ? "−" : ""}{Math.abs(speed)}×</b>{:else}{clock(film)}{/if}</span>
    </div>
    {#if full}
      <input class="bar" type="range" min="0" max={Math.max(0.01, film)} step="0.01" value={t} oninput={(e) => seek(Number((e.currentTarget as HTMLInputElement).value))} aria-label="Move through the film" />
    {/if}
    <div class="right">
      {#if !full}
        <div class="zoom">
          <button class="ib" onclick={() => line?.zoomBy(0.7)} disabled={empty} title="Zoom out ({ZOOM})" aria-label="Zoom out"><svg viewBox="0 0 24 24"><path d="M6 12h12" /></svg></button>
          <button class="ib" onclick={() => line?.zoomBy(1.43)} disabled={empty} title="Zoom in ({ZOOM})" aria-label="Zoom in"><svg viewBox="0 0 24 24"><path d="M6 12h12M12 6v12" /></svg></button>
          <button class="tb" onclick={() => line?.zoomFit()} disabled={empty} title="The whole film, or back to where you were ({key("whole")})">Fit</button>
        </div>
        <button class="ib" onclick={saveFrame} disabled={empty} title="Save this frame as a picture (JPEG)" aria-label="Save this frame"><svg viewBox="0 0 24 24"><path d="M4 8h3l1.5-2.5h7L17 8h3v11H4z" /><circle cx="12" cy="13" r="3.4" /></svg></button>
        <button class="ib" onclick={clear} disabled={empty} title="Start over (can be undone)" aria-label="Start over"><svg viewBox="0 0 24 24"><path d="M6 3.5h8l4 4v13H6z" /><path d="M14 3.5v4h4M9.5 14h5" /></svg></button>
      {/if}
      <button class="ib" class:on={full} onclick={() => setFull(!full)} disabled={empty} title={full ? "Back to editing (Esc)" : `Just the film (${key("full")} for the whole screen)`} aria-label={full ? "Back to editing" : "Just the film"}><svg viewBox="0 0 24 24">{#if full}<path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5" />{:else}<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />{/if}</svg></button>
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
        {gap}
        {snap}
        {tool}
        {fps}
        {strips}
        {posters}
        {waves}
        {gone}
        {slipped}
        {differs}
        incoming={carried ? putsFor : null}
        onseek={(s) => seek(s)}
        onselect={(ids, g = null) => ((sel = ids), (gap = g))}
        onpreview={preview}
        onchange={(e) => change(e)}
        oncancel={revert}
        onpeek={(at) => frame?.peek(at)}
        onmenu={openMenu}
        onspot={(kind, track) => (spot = { ...spot, [kind]: track })}
        oncut={razor}
        onstep={(id) => change(inStep(edit, id))}
        ontrack={(id, off) => change(patchTrack(edit, id, { off }))}
        onincoming={(e) => void incoming(e)}
        ondropped={dropped}
        isclipdrag={isClipDrag}
        onfree={free}
      />
    </div>
  {/if}

  {#if sheet}<EditExport {edit} probes={$state.snapshot(probes)} {reading} cannot={cannot.map(baseName)} title={named ? name : null} behind={exports.length} onclosegaps={() => closed(closeBlack(edit))} onclose={() => (sheet = false)} onexport={(req, p, hdr) => { sheet = false; onexport(req, p, hdr); }} />{/if}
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
  .seg { display: inline-flex; gap: 2px; margin-right: 4px; padding: 2px; border-radius: var(--radius-md); border: 1px solid var(--border-soft); background: var(--bg); }
  .seg .tb { height: 26px; }
  .seg .tb.on { background: var(--bg-elev); box-shadow: 0 0 0 1px var(--border); color: var(--text); }
  .bar2 { width: 1px; height: 18px; margin: 0 6px; background: var(--border-soft); }
  .time b { color: var(--accent); font-weight: var(--fw-semibold); }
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
