<script lang="ts">
  // The Edit window (its own OS window since 2026-10-04): either the list of
  // films, or one film in the studio. Owns what neither can: which film is open
  // and keeping it, the window's keyboard, what comes in (the library's inbox, a
  // drop anywhere, a paste) and saying what happened to it.
  import { onDestroy, onMount, tick } from "svelte";
  import { api } from "$lib/api";
  import type { ClipRef, EditExportRequest, EditInbox, ExportEnded, ExportNow } from "$lib/types";
  import { clipsOf, isEmpty, type Pieces } from "$lib/edit/model";
  import { chordOf, keyOf, keymap, KEYS, type KeyId } from "$lib/edit/keys";
  import { baseName, learn, type Plan } from "$lib/edit/export";
  import { filmName, firstPath, newFilm, pack, unpack, type Film } from "$lib/edit/film-file";
  import { Keeper, type Doc } from "$lib/edit/keeper";
  import { DO_LABEL, clipsFromDrop, films, hearFilm, isClipDrag, tellFilm, type FilmDo, type FilmHead } from "$lib/edit/films";
  import { isMac } from "$lib/platform";
  import EditStudio, { type AddResult } from "./EditStudio.svelte";
  import type { DropPlace } from "./edit/EditTimeline.svelte";
  import FilmShelf from "./edit/FilmShelf.svelte";

  let studio = $state<ReturnType<typeof EditStudio> | null>(null);
  let dropHot = $state(false);

  type Action = { label: string; run: () => void };
  type Notice = { id: number; text: string; warn: boolean; actions: Action[]; about?: string; stay?: boolean };
  let notices = $state<Notice[]>([]);
  let seq = 0;
  /** `about`: one notice at a time about this (copying and pasting, say). */
  /** Nothing to say (""): what was said about it goes. */
  function notify(text: string, o: { warn?: boolean; stay?: boolean; action?: Action; actions?: Action[]; about?: string } = {}) {
    if (!text) {
      notices = notices.filter((n) => !o.about || n.about !== o.about);
      return 0;
    }
    const id = ++seq;
    const actions = o.actions ?? (o.action ? [o.action] : []);
    // The same thing said twice is one notice.
    notices = [...notices.filter((n) => n.text !== text && !(o.about && n.about === o.about)), { id, text, warn: !!o.warn, actions, about: o.about, stay: o.stay }].slice(-4);
    // Information fades. What the owner should act on stays until closed, and so
    // does a finished film: it may have taken an hour.
    if (!o.warn && !o.stay) setTimeout(() => dismiss(id), actions.length ? 15000 : 6000);
    return id;
  }
  const dismiss = (id: number) => (notices = notices.filter((n) => n.id !== id));

  // ── the open film ─────────────────────────────────────────────────────────
  /** What the studio opened with; the live film is in there. */
  let film = $state.raw<Film | null>(null);
  let meta = $state({ id: "", name: "", named: false, created: 0, edited: 0 });
  let shelf = $state.raw<FilmHead[]>([]);
  let phase = $state<"opening" | "shelf" | "film">("opening");

  // Kept after every change, half a second later; where you are in it, a few
  // seconds later. A close can come sooner than that: the last thing the page
  // does is leave the film in local storage, and the next start files it.
  // One per film: what couldn't be saved stays until it is, whichever is open.
  // Whether a film is safe, only the keeper says (keeper.ts).
  const LEFT = "foxcull-film-left";
  const leftAt = (id: string) => `${LEFT}:${id}`;
  let onDisk = false;
  let pictured = "";
  let trouble = 0;
  const keeper = new Keeper({
    save: films.save,
    put: ({ id, json }) => {
      try {
        localStorage.setItem(leftAt(id), JSON.stringify({ id, json }));
        return true;
      } catch {
        return false;
      }
    },
    wait: (ms) => new Promise((r) => setTimeout(r, ms)),
    done: (d, newest) => {
      if (newest) localStorage.removeItem(leftAt(d.id)); // it was for a page that never got this far
      if (meta.id !== d.id) return;
      onDisk = true;
      if (trouble) dismiss(trouble);
      trouble = 0;
      const first = firstPath(d.core[0] as Film["edit"]);
      if (first && first !== pictured) {
        pictured = first;
        void films.picture(d.id, first);
      }
    },
    failed: (_, why, open) => {
      if (!open) return void notify(`The last changes to that film couldn't be saved: ${why}. FoxCull kept them, and they're there when you open it.`, { warn: true, stay: true });
      if (!notices.some((n) => n.id === trouble)) trouble = notify(`This film can't be saved right now: ${why}. It stays open, and FoxCull keeps trying.`, { warn: true, action: { label: "Try again", run: () => void keep() } });
      keepIn(10_000);
    },
  });
  let timer: ReturnType<typeof setTimeout> | null = null;
  let due = 0;
  function keepIn(ms: number) {
    const at = Date.now() + ms;
    if (timer && due <= at) return;
    if (timer) clearTimeout(timer);
    due = at;
    timer = setTimeout(() => void keep(), ms);
  }
  /** The open film as it stands. null: there is nothing to keep. */
  function now(): Doc | null {
    if (!film || !studio) return null;
    const s = studio.snapshot();
    // An empty film nobody named isn't worth a place in the list.
    if (!onDisk && !meta.named && isEmpty(s.edit)) return null;
    return { id: meta.id, json: pack({ ...$state.snapshot(meta), ...s }), core: [s.edit, meta.name, meta.named] };
  }
  function keep(): Promise<void> {
    if (timer) clearTimeout(timer);
    timer = null;
    return keeper.keep(now());
  }
  function leave() {
    keeper.leave(now());
    void keep();
  }
  /** What was left behind: by the last session, or (`one`) of the film about to
   *  open. It goes only once it is in its file: it may be the only copy. */
  async function takeUp(one?: string) {
    for (const key of Object.keys(localStorage).filter((k) => (one ? k === leftAt(one) : k.startsWith(LEFT)))) {
      let left: { id: string; json: string };
      let edited: number;
      try {
        left = JSON.parse(localStorage.getItem(key) ?? "");
        edited = JSON.parse(left.json).edited;
      } catch {
        localStorage.removeItem(key); // not a film
        continue;
      }
      try {
        // It nearly always got through after all, and since then the library may have
        // moved the film's files: writing it again would point at the old places.
        const there = (await films.load(left.id).catch(() => null)) as { edited?: number } | null;
        if (!there || (there.edited ?? 0) < edited) await films.save(left.id, left.json);
        localStorage.removeItem(key);
      } catch (e) {
        notify(`The last changes to a film still can't be saved: ${e}. FoxCull keeps them and tries again.`, { warn: true, about: "left" });
      }
    }
  }

  function changed() {
    meta.edited = Date.now();
    keepIn(500);
    announceSoon();
  }

  /** The library shows the open film's name and marks its files. */
  let telling: ReturnType<typeof setTimeout> | undefined;
  function announceSoon() {
    clearTimeout(telling);
    telling = setTimeout(announce, 150);
  }
  function announce() {
    clearTimeout(telling);
    if (!film || !studio) return tellFilm("main", "film-now", null);
    const { edit } = studio.snapshot();
    tellFilm("main", "film-now", { id: meta.id, name: meta.name, clips: clipsOf(edit).length, paths: [...new Set(clipsOf(edit).map((c) => c.path))] });
  }

  /** Only after `putAway`, or with no film open. */
  async function mount(f: Film, had: boolean) {
    leave(); // nothing, unless somebody forgot
    meta = { id: f.id, name: f.name, named: f.named, created: f.created, edited: f.edited };
    keeper.begin(f.id);
    onDisk = had;
    pictured = had ? firstPath(f.edit) : "";
    forget();
    film = f;
    phase = "film";
    document.title = `${f.name} · FoxCull Edit`;
    await films.setOpen(f.id);
    await tick();
    announce();
  }
  /** What was said about the film that was open, with its Undo, goes with it. A
   *  finished export is still news. */
  function forget() {
    adds.clear();
    notices = notices.filter((n) => n.stay);
  }
  async function open(id: string): Promise<boolean> {
    let f: Film | null = null;
    await keeper.idle; // its last save may still be on its way
    await takeUp(id);
    try {
      // Still not in its file: then that is the film, not the older one.
      const left = localStorage.getItem(leftAt(id));
      f = unpack(left ? JSON.parse(JSON.parse(left).json) : await films.load(id));
      if (!f) notify("That film can't be opened here: it was made by a newer FoxCull, or its file is damaged.", { warn: true });
    } catch (e) {
      notify(`${e}`, { warn: true });
    }
    if (!f) return false;
    await mount({ ...f, id }, true);
    return true;
  }
  /** Keep the open film and put it away. False: it can't be saved, so it stays. The
   *  only way out of a film. */
  async function putAway(): Promise<boolean> {
    if (!film) return true;
    if (timer) clearTimeout(timer);
    timer = null;
    if (!(await keeper.settle(now))) return false;
    const { id, named } = meta;
    const nothing = studio && isEmpty(studio.snapshot().edit) && !named;
    film = null;
    forget();
    if (nothing && onDisk) await films.delete(id).catch(() => {});
    await films.setOpen(null);
    announce();
    return true;
  }
  async function toShelf() {
    if (!(await putAway())) return;
    await refresh();
    phase = "shelf";
    document.title = "FoxCull Edit";
  }
  const refresh = async () => (shelf = (await films.list().catch(() => ({ films: [] as FilmHead[] }))).films);

  const NOT_SAVED = "The open film can't be saved right now, so it stays open and no new one was started.";
  async function startFilm(): Promise<void> {
    if (!(await putAway())) throw NOT_SAVED;
    await refresh();
    await mount(newFilm(), false);
  }
  /** A film gets its name from its first clip, once. */
  function nameIt() {
    if (meta.named || onDisk || !studio) return;
    const first = firstPath(studio.snapshot().edit);
    if (first) rename(filmName(first, studio.filmedAt(first), shelf.map((f) => f.name)), false);
  }
  function rename(name: string, byHand = true) {
    meta.name = name;
    if (byHand) meta.named = true;
    meta.edited = Date.now(); // or the next start takes the file for the newer one
    document.title = `${name} · FoxCull Edit`;
    keepIn(500);
    announceSoon();
  }

  /** The one edit FoxCull kept before there were films (up to nightly.23). */
  const OLD = ["foxcull-edit-timeline-v2", "foxcull-edit-timeline-v1"];
  const MOVED = "foxcull-edit-timeline-is-a-film";
  async function bringOld(taken: string[]): Promise<string | null> {
    if (localStorage.getItem(MOVED)) return null;
    try {
      const raw = OLD.map((k) => localStorage.getItem(k)).find((x) => x);
      const f = raw ? unpack(JSON.parse(raw)) : null;
      if (!f || isEmpty(f.edit)) return null;
      const path = firstPath(f.edit);
      f.name = filmName(path, (await films.files([path]))[0]?.mtime ?? null, taken);
      await films.save(f.id, pack(f));
      if (path) void films.picture(f.id, path).catch(() => {});
      // The old entry stays where it is: an older build still finds it.
      localStorage.setItem(MOVED, f.id);
      return f.id;
    } catch {
      return null;
    }
  }

  // ── bringing clips in ─────────────────────────────────────────────────────
  /** What the last few additions were, for the buttons under their message. */
  const adds = new Map<number, { refs: ClipRef[]; undo: AddResult["undo"] }>();
  /** Where he is: here, or in the library. */
  const say = (text: string, stay: boolean) => (stay ? tellFilm("main", "film-said", { token: 0, text, warn: true, can: [] }) : notify(text, { warn: true }));
  let token = 0;
  const count = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;

  /** Clips for the film: say what came in, what didn't and why. `stay` = the
   *  owner is in the library, so it is said there. */
  async function add(refs: ClipRef[], o: { place?: ReturnType<NonNullable<typeof studio>["pastePlace"]> | null; again?: boolean; stay?: boolean; other?: boolean } = {}) {
    if (!studio || !refs.length) return;
    const fresh = o.again ? refs : studio.unused(refs);
    const there = refs.filter((r) => !fresh.some((f) => f.path === r.path));
    const res = fresh.length ? await studio.addClips(fresh, o.place ?? null) : null;
    await report(res, { ...o, refs, there });
  }
  async function report(res: AddResult | null, o: { refs?: ClipRef[]; there?: ClipRef[]; stay?: boolean; other?: boolean; pasted?: boolean } = {}) {
    if (res?.late) return void notify("The film was closed before the new clips could be read, so they aren't in it. Add them again.", { warn: true });
    if (!studio) return;
    const there = o.there ?? [];
    const can: FilmDo["do"][] = [];
    const said: string[] = [];
    if (res && (res.clips || res.photos || res.songs)) {
      nameIt();
      const what = [res.clips && count(res.clips, "clip"), res.photos && count(res.photos, "photo"), res.songs && count(res.songs, "song")].filter(Boolean).join(" and ");
      // Dropped or pasted in here, he sees it. A line only for what he can't see.
      const seen = !o.stay && !o.other && !res.covered && res.segments <= res.clips && !there.length;
      const parts = res.segments > res.clips ? `, as the ${res.segments} parts marked in the library` : "";
      // Nothing to say then, and what was said about the clips before goes.
      if (seen) said.push("");
      else said.push(`${o.pasted ? "Pasted" : "Added"} ${what}${o.stay ? ` to “${meta.name}”` : ""}${res.where ? ` ${res.where}` : ""}${parts}.`);
      if (res.covered) said.push(`${res.clips + res.photos > 1 ? "They cover" : "It covers"} ${res.covered}. Hold Ctrl while dropping to move the rest aside instead.`);
      if (!seen) can.push("undo");
      if (o.other) can.push("new");
    }
    if (there.length) {
      said.push(there.length === 1 ? `${there[0].name} is in the film already.` : `${there.length} are in the film already.`);
      can.push("again");
    }
    const id = ++token;
    if (can.length) {
      adds.set(id, { refs: can.includes("again") && !can.includes("new") ? there : (o.refs ?? []), undo: res?.undo ?? (() => {}) });
      if (adds.size > 6) adds.delete(adds.keys().next().value!);
    }
    const left: string[] = [];
    if (res?.unread?.length) left.push(`${res.unread.length > 2 ? `${res.unread.length} files` : res.unread.join(" and ")} left out: ${res.unread.length === 1 ? "it" : "they"} can't be read right now.`);
    if (res?.missing) left.push(`${count(res.missing, "missing file")} left out: shown as “?” in the library.`);
    if (res?.other) left.push(`${count(res.other, "file")} left out: FoxCull can't edit ${res.other === 1 ? "it" : "them"}.`);
    if (res?.rejected) left.push(`${count(res.rejected, "video")} left out: all ${res.rejected === 1 ? "its" : "their"} parts are rejected.`);
    if (!said.length && !left.length) left.push("Nothing to add.");
    if (o.stay) tellFilm("main", "film-said", { token: id, text: [...said, ...left].join(" "), warn: !said.length, can });
    else {
      if (said.length) notify(said.join(" "), { about: "clips", actions: can.map((d) => ({ label: d === "again" && there.length > 1 ? "Add them again" : DO_LABEL[d], run: () => void act({ token: id, do: d }) })) });
      for (const l of left) notify(l, { warn: true });
    }
    if (res?.paths.length) for (const n of await studio.compatNotes(res.paths)) notify(n);
  }
  async function act({ token: id, do: what }: FilmDo, stay = false) {
    const a = adds.get(id);
    if (!a) return;
    adds.delete(id);
    if (what === "again") return void (await add(a.refs, { again: true, stay }));
    // Kept before they are taken out: if it can't be, they stay where they are.
    const refuse = () => (adds.set(id, a), say(NOT_SAVED, stay));
    if (what === "new" && !(await keeper.settle(now))) return void refuse();
    const back = a.undo();
    if (what === "new") {
      if (!(await putAway())) return void (back?.(), refuse());
      await startFilm();
      await add(a.refs, { again: true, stay });
    } else if (stay) tellFilm("main", "film-said", { token: 0, text: `Taken out of “${meta.name}” again.`, warn: false, can: [] });
  }

  let taking: Promise<void> = Promise.resolve();
  const drainInbox = (opening = false) => (taking = taking.then(() => drain(opening)));
  /** `opening`: the window came up for them, so the owner is here now. */
  async function drain(opening = false) {
    const items = await api.takeToolInbox<EditInbox>("edit").catch(() => [] as EditInbox[]);
    for (const it of items) {
      if (it?.type !== "add" || !it.clips?.length) continue;
      const had = !!film && !studio?.isEmpty();
      const stay = !!it.stay && had && !opening;
      // One that can't come in doesn't keep the others out.
      try {
        if (it.to === "new" || !film) await startFilm();
        await add(it.clips, { stay, other: had && it.to === "open", again: it.to === "new" });
      } catch (e) {
        say(`${count(it.clips.length, "clip")} couldn't be brought in: ${(e as Error)?.message ?? e}`, stay);
      }
    }
  }

  /** `at`: where a menu was opened; else the playhead. */
  async function paste(at?: DropPlace, aside = false) {
    // Whatever was copied last: in Explorer, in the library, or in here.
    const copied = await films.copied();
    let refs: ClipRef[] = [];
    if (copied.length) {
      const ranges = await api.videoRanges(copied.filter((c) => c.kind === "video").map((c) => c.path)).catch(() => ({}) as Record<string, ClipRef["ranges"]>);
      refs = copied.map((c) => ({ ...c, ranges: ranges[c.path] ?? [] }));
    } else {
      const had = await api.stashGet<ClipRef[] | { pieces: Pieces }>("clips");
      if (had && !Array.isArray(had)) {
        if (!film) await startFilm();
        if (studio) studio.pastePieces(had.pieces, at ?? studio.pastePlace(aside));
        nameIt();
        return;
      }
      refs = had ?? [];
    }
    if (!refs.length) return notify(`Nothing copied yet. Select videos or photos in the library and press ${keyOf("copy", isMac)}, then paste here.`);
    if (!film) await startFilm();
    if (!studio) return;
    const res = await studio.addClips(refs, at ?? studio.pastePlace(aside));
    // The next paste goes after this one.
    if (res.end) studio?.seek(res.end);
    await report(res, { refs, pasted: true });
  }

  // A drop anywhere but on the timeline adds at the end. Drops on the timeline
  // stop there.
  function onDragOver(e: DragEvent) {
    if (!isClipDrag(e)) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    dropHot = !(e.target as HTMLElement | null)?.closest?.(".view");
  }
  function onDragLeave(e: DragEvent) {
    if (e.relatedTarget === null || !(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node)) dropHot = false;
  }
  async function onDrop(e: DragEvent) {
    dropHot = false;
    if (!isClipDrag(e)) return;
    e.preventDefault();
    try {
      const refs = await clipsFromDrop(e);
      if (!film) await startFilm();
      await add(refs, { again: true });
    } catch (why) {
      notify((why as Error).message, { warn: true });
    }
  }

  // ── keyboard ──────────────────────────────────────────────────────────────
  // Which key does what is in one table: src/lib/edit/keys.ts.
  const MAP: Map<string, KeyId> = keymap();
  const HELD = new Set<KeyId>(KEYS.filter((k) => k.held).map((k) => k.id));
  const osWindow = async () => (await import("@tauri-apps/api/window").catch(() => null))?.getCurrentWindow() ?? null;
  async function wholeScreen(on: boolean) {
    studio?.setFull(on);
    await (await osWindow())?.setFullscreen(on).catch(() => {});
  }
  const toLibrary = (path: string | null = null) => api.showInLibrary(path).catch((e) => notify(`${e}`, { warn: true }));
  async function onkeydown(e: KeyboardEvent) {
    const el = e.target as HTMLElement | null;
    if (document.querySelector('[role="dialog"]')) return;
    // Typing keeps its keys; a slider or a tick keeps only the arrows.
    const kind = el?.tagName === "INPUT" ? (el as HTMLInputElement).type : "";
    if (el?.tagName === "TEXTAREA" || el?.tagName === "SELECT" || (kind && kind !== "range" && kind !== "checkbox")) return;
    if (kind === "range" && e.key.startsWith("Arrow")) return;
    // Back and forth between the two windows, from either.
    if (e.ctrlKey && e.key === "Tab") {
      e.preventDefault();
      if (studio) studio.toLibrary(true);
      else void toLibrary();
      return;
    }
    const id = MAP.get(chordOf(e));
    if (!studio) {
      if (id === "paste" && phase === "shelf") {
        e.preventDefault();
        await paste();
      }
      return;
    }
    if (id) {
      e.preventDefault();
      if (e.repeat && !HELD.has(id)) return;
      if (studio.isBusy() && id !== "snap") return;
      if (id === "paste" || id === "pasteAside") await paste(undefined, id === "pasteAside");
      else if (id === "full") await wholeScreen(!studio.isFull());
      else studio.act(id);
      return;
    }
    if (e.key === "Escape") {
      if (studio.isFull()) await wholeScreen(false);
      else studio.escape();
    }
  }

  async function sideBySide() {
    try {
      await api.tileWindows("edit");
    } catch (e) {
      notify(`Couldn't arrange the windows: ${e}`, { warn: true });
    }
  }

  // ── the list ──────────────────────────────────────────────────────────────
  async function remove(f: FilmHead) {
    await films.delete(f.id).catch((e) => notify(`${e}`, { warn: true }));
    localStorage.removeItem(leftAt(f.id));
    await refresh();
    notify(`Deleted “${f.name}”. Its clips weren't touched.`, { action: { label: "Undo", run: () => void films.undelete(f.id).then(refresh, (e) => notify(`${e}`, { warn: true })) } });
  }
  /** A film of its own, from another one's file. */
  async function copyFilm(raw: unknown, name: string) {
    const f = unpack(raw);
    if (!f) return notify("That film can't be read here.", { warn: true });
    const used = new Set(shelf.map((x) => x.name.toLowerCase()));
    for (let n = 2, base = name; used.has(name.toLowerCase()); n++) name = `${base} ${n}`;
    const made = { ...f, id: newFilm().id, name, named: true, created: Date.now(), edited: Date.now() };
    await films.save(made.id, pack(made)).catch((e) => notify(`${e}`, { warn: true }));
    const from = firstPath(made.edit);
    if (from) await films.picture(made.id, from);
    await refresh();
  }

  // ── exports ───────────────────────────────────────────────────────────────
  // They run in the backend, one after another, whatever this window shows.
  let exports = $state.raw<ExportNow[]>([]);
  const planned = new Map<number, { plan: Plan; hdr: boolean }>();
  async function startExport(req: EditExportRequest, plan: Plan, hdr: boolean) {
    try {
      const id = await api.editExport(req);
      planned.set(id, { plan, hdr });
      if (exports.some((x) => x.id === id && x.waiting)) notify(`${req.basename} is next, after the export that's running.`);
    } catch (e) {
      notify(`${req.basename} can't be exported. ${e}`, { warn: true });
    }
  }
  function exportEnded(x: ExportEnded) {
    const p = planned.get(x.id);
    planned.delete(x.id);
    if (x.path) {
      const path = x.path;
      if (p) learn(p.plan, p.hdr, x.seconds);
      notify(`Exported ${baseName(path)}${x.reencoded ? "" : ", an exact copy"}.${x.hdr_lost ? " HDR couldn't be kept on this computer, so it has normal colours." : ""}`, { stay: true, action: { label: "Show in folder", run: () => void api.reveal(path) } });
    } else if (x.stopped) notify(`Stopped. ${x.name} wasn't exported and nothing was left behind.`);
    else notify(`${x.name} wasn't exported. ${x.error} Nothing was left behind.`, { warn: true });
  }

  const offs: Promise<() => void>[] = [];
  onMount(async () => {
    document.title = "FoxCull Edit";
    offs.push(api.onToolInbox(() => void drainInbox()), hearFilm("film-do", (d) => void act(d, true)), hearFilm("film-files-moved", (p) => void studio?.follow(p)), api.onExports((l) => (exports = l)), api.onExportEnded(exportEnded));
    void api.exportsNow().then((l) => (exports = l));
    await takeUp();
    const had = await films.list().catch(() => ({ films: [] as FilmHead[], open: null }));
    shelf = had.films;
    const id = had.open ?? (await bringOld(had.films.map((f) => f.name)));
    // Clips for a new film are waiting: the old one needn't open first.
    if (!id || !(await open(id))) {
      await refresh();
      phase = "shelf";
    }
    await drainInbox(true);
  });
  onDestroy(() => {
    offs.forEach((o) => void o.then((off) => off()));
    clearTimeout(telling);
    leave();
  });
</script>

<!-- A close within half a second of a change must not lose it. -->
<svelte:window {onkeydown} ondragend={() => (dropHot = false)} onpagehide={leave} onblur={() => void keep()} onfocus={() => { if (studio) void studio.recheck(true); else if (phase === "shelf") void refresh(); }} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- dropcapture: a drop on a track stops propagation (it's handled there),
     so the hint is cleared on the way down instead. -->
<div class="editWin" class:dropHot ondragover={onDragOver} ondragleave={onDragLeave} ondrop={onDrop} ondropcapture={() => (dropHot = false)}>
  {#if film}
    {#key film}
      <EditStudio
        bind:this={studio}
        start={film}
        name={meta.name}
        named={meta.named}
        {exports}
        onexport={startExport}
        onstopexport={(id) => void api.stopExport(id)}
        onchange={changed}
        onview={() => keepIn(4000)}
        onfilms={() => void toShelf()}
        onrename={rename}
        onlibrary={(p) => void toLibrary(p)}
        onsidebyside={sideBySide}
        onadded={(r) => void report(r)}
        onpaste={(at) => void paste(at)}
        oncopied={(pieces) => void api.stashSet("clips", { pieces })}
        note={notify}
      />
    {/key}
  {:else if phase === "shelf"}
    <FilmShelf
      films={shelf}
      {exports}
      onstopexport={(id) => void api.stopExport(id)}
      onopen={(id) => void open(id)}
      onnew={() => void startFilm()}
      onrename={(id, name) => void films.rename(id, name).then(refresh, (e) => notify(`${e}`, { warn: true }))}
      onduplicate={(f) => void films.load(f.id).then((raw) => copyFilm(raw, `${f.name} copy`), (e) => notify(`${e}`, { warn: true }))}
      onearlier={(f, raw, when) => void copyFilm(raw, `${f.name}, ${when}`)}
      ondelete={(f) => void remove(f)}
      onlibrary={() => void toLibrary()}
      onpaste={() => void paste()}
    />
  {/if}
  {#if dropHot}
    <div class="dropHint" aria-hidden="true">{film ? "Drop to add at the end, or on the timeline to choose the place" : "Drop to start a new film with these"}</div>
  {/if}
  {#if notices.length}
    <div class="notices" role="status" aria-live="polite">
      {#each notices as n (n.id)}
        <div class="notice" class:warn={n.warn}>
          <span>{n.text}</span>
          {#each n.actions as a (a.label)}
            <button class="act" onclick={() => { a.run(); dismiss(n.id); }}>{a.label}</button>
          {/each}
          <button class="x" onclick={() => dismiss(n.id)} aria-label="Dismiss">×</button>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .editWin {
    position: fixed;
    inset: 0;
    display: flex;
    background: var(--bg);
  }
  .editWin.dropHot {
    outline: 2px dashed var(--accent);
    outline-offset: -6px;
  }
  .dropHint {
    position: absolute;
    left: 50%;
    top: 14px;
    transform: translateX(-50%);
    z-index: 60;
    padding: 7px 14px;
    border-radius: 999px;
    font-size: var(--fs-sm);
    font-weight: var(--fw-semibold);
    color: var(--accent-on);
    background: var(--accent);
    box-shadow: var(--shadow);
    pointer-events: none;
  }
  /* Over the picture's top left: clear of the panel and the Export button. */
  .notices {
    position: absolute;
    left: 14px;
    top: 68px;
    z-index: 70;
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: min(420px, calc(100vw - 28px));
  }
  .notice {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 12px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    background: color-mix(in srgb, var(--bg-elev) 96%, transparent);
    box-shadow: var(--shadow);
    font-size: var(--fs-md);
    line-height: 1.45;
    color: var(--text);
    backdrop-filter: blur(16px);
  }
  .notice.warn {
    border-color: color-mix(in srgb, var(--star) 55%, var(--border));
    box-shadow: inset 3px 0 0 var(--star), var(--shadow);
  }
  .notice span { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .notice button { flex: 0 0 auto; height: 20px; border-radius: var(--radius-xs); }
  .notice .x { width: 20px; color: var(--text-faint); }
  .notice .x:hover { background: var(--bg-hover); color: var(--text); }
  .notice .act { padding: 0 4px; color: var(--accent); font-weight: var(--fw-medium); white-space: nowrap; }
  .notice .act:hover { text-decoration: underline; }
</style>
