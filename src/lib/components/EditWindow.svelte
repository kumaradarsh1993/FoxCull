<script lang="ts">
  // The Edit window (its own OS window since 2026-10-04): the studio, fed by the
  // library. Owns what the studio can't: the window's keyboard, a drop anywhere
  // in it, paste, the library's inbox, the notices, and keeping the edit across
  // closing and reopening.
  import { onDestroy, onMount } from "svelte";
  import { api } from "$lib/api";
  import type { ClipRef, EditInbox } from "$lib/types";
  import type { Saved } from "$lib/edit/model";
  import { MOD } from "$lib/platform";
  import EditStudio, { type AddResult } from "./EditStudio.svelte";

  const SAVE_KEY = "foxcull-edit-timeline-v2";
  /** Timelines from before 2026-12-24. Read when there is no newer one, and
   *  left where it is: an older build still finds it. */
  const OLD_KEY = "foxcull-edit-timeline-v1";

  let studio = $state<ReturnType<typeof EditStudio> | null>(null);
  let restored = false;
  let dropHot = $state(false);

  type Notice = { id: number; text: string; warn: boolean; action?: { label: string; run: () => void } };
  let notices = $state<Notice[]>([]);
  let seq = 0;
  function notify(text: string, o: { warn?: boolean; action?: Notice["action"] } = {}) {
    const id = ++seq;
    // The same thing said twice is one notice.
    notices = [...notices.filter((n) => n.text !== text), { id, text, warn: !!o.warn, action: o.action }].slice(-4);
    // Information fades; what the owner should act on stays until closed.
    if (!o.warn) setTimeout(() => dismiss(id), o.action ? 15000 : 6000);
  }
  const dismiss = (id: number) => (notices = notices.filter((n) => n.id !== id));

  // ── keeping the edit ──────────────────────────────────────────────────────
  let saveTimer: ReturnType<typeof setTimeout> | null = null;
  let latest: Saved | null = null;
  function persist(st: Saved) {
    if (!restored) return; // never overwrite the kept edit before it's read
    latest = st;
    if (saveTimer) clearTimeout(saveTimer);
    saveTimer = setTimeout(save, 400);
  }
  function save() {
    if (!latest) return;
    try {
      localStorage.setItem(SAVE_KEY, JSON.stringify(latest));
    } catch {
      /* storage full or blocked: the edit just won't survive a close */
    }
    latest = null;
  }

  async function restoreSaved() {
    let st: unknown = null;
    try {
      const raw = localStorage.getItem(SAVE_KEY) ?? localStorage.getItem(OLD_KEY);
      st = raw ? JSON.parse(raw) : null;
    } catch {
      st = null;
    }
    const r = st && studio ? await studio.restore(st) : null;
    if (r) {
      notify(`Your edit from last time is back (${r.clips} clip${r.clips === 1 ? "" : "s"}).`, { action: { label: "Start over", run: () => studio?.clear() } });
      if (r.missing.length) notify(`Not there right now: ${r.missing.join(", ")}. Is that drive plugged in? They keep their place but can't play or export until it is.`, { warn: true });
    }
    restored = true;
  }

  // ── bringing clips in ─────────────────────────────────────────────────────
  async function report(res: AddResult) {
    if (res.segments) {
      notify(`Added ${res.clips} clip${res.clips === 1 ? "" : "s"}${res.segments > res.clips ? `, as the ${res.segments} parts marked in the library` : ""}.`, { action: { label: "Undo", run: () => studio?.undo() } });
    }
    const left = (n: number, what: string, why: string) => n && notify(`${n} ${what}${n === 1 ? "" : "s"} left out: ${why}`, { warn: true });
    left(res.photos, "photo", "the film takes videos.");
    left(res.missing, "missing file", "it's shown as “?” in the library.");
    left(res.other, "file", "FoxCull can't edit it.");
    if (!res.segments && !res.photos && !res.missing && !res.other) notify("Nothing to add.");
    if (res.paths.length && studio) for (const n of await studio.compatNotes(res.paths)) notify(n);
  }

  async function add(clips: ClipRef[]) {
    if (!studio || !clips.length) return;
    await report(await studio.addClips(clips));
  }

  async function drainInbox() {
    const items = await api.takeToolInbox<EditInbox>("edit").catch(() => [] as EditInbox[]);
    for (const it of items) {
      if (it?.type !== "add") continue;
      // The toolbar's Edit button only fills an EMPTY edit; with work in it,
      // bringing the window forward is all it should do.
      if (it.mode === "seed" && studio && !studio.isEmpty()) continue;
      await add(it.clips);
    }
  }

  async function paste() {
    const clips = await api.stashGet<ClipRef[]>("clips");
    if (!clips?.length) return notify(`Nothing copied yet. Select clips in the library and press ${MOD}C, then paste here.`);
    await add(clips);
  }

  // A drop anywhere but on the timeline adds at the end. Drops on the timeline
  // stop there.
  function onDragOver(e: DragEvent) {
    if (!studio?.isClipDrag(e)) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    dropHot = !(e.target as HTMLElement | null)?.closest?.(".view");
  }
  function onDragLeave(e: DragEvent) {
    if (e.relatedTarget === null || !(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node)) dropHot = false;
  }
  async function onDrop(e: DragEvent) {
    dropHot = false;
    if (!studio?.isClipDrag(e)) return;
    e.preventDefault();
    await add(await studio.clipsFromDrop(e));
  }

  // ── keyboard ──────────────────────────────────────────────────────────────
  const osWindow = async () => (await import("@tauri-apps/api/window").catch(() => null))?.getCurrentWindow() ?? null;
  async function wholeScreen(on: boolean) {
    studio?.setFull(on);
    await (await osWindow())?.setFullscreen(on).catch(() => {});
  }
  async function onkeydown(e: KeyboardEvent) {
    const el = e.target as HTMLElement | null;
    if (!studio || document.querySelector('[role="dialog"]')) return;
    // Typing keeps its keys; a slider or a tick keeps only the arrows.
    const kind = el?.tagName === "INPUT" ? (el as HTMLInputElement).type : "";
    if (el?.tagName === "TEXTAREA" || el?.tagName === "SELECT" || (kind && kind !== "range" && kind !== "checkbox")) return;
    if (kind === "range" && e.key.startsWith("Arrow")) return;
    const k = e.key.toLowerCase();
    const s = studio;
    const run: (() => unknown) | null =
      e.ctrlKey || e.metaKey
        ? k === "z" ? (e.shiftKey ? s.redo : s.undo)
        : k === "y" ? s.redo
        : k === "v" ? paste
        : k === "a" ? s.selectAll
        : k === "e" ? s.openExport
        : null
        : e.altKey ? null
        : e.key === " " ? s.togglePlay
        : e.key === "Delete" || e.key === "Backspace" ? s.deleteSelected
        : k === "c" ? s.cutHere
        : e.key === "[" ? () => s.trimHere("in")
        : e.key === "]" ? () => s.trimHere("out")
        : e.key === "," || e.key === "<" ? () => s.seekBy(-5)
        : e.key === "." || e.key === ">" ? () => s.seekBy(5)
        : e.key === "ArrowLeft" ? () => (e.shiftKey ? s.seekBy(-1) : s.stepFrame(-1))
        : e.key === "ArrowRight" ? () => (e.shiftKey ? s.seekBy(1) : s.stepFrame(1))
        : e.key === "ArrowUp" ? () => s.toCut(-1)
        : e.key === "ArrowDown" ? () => s.toCut(1)
        : e.key === "Home" ? () => s.goToEdge(false)
        : e.key === "End" ? () => s.goToEdge(true)
        : k === "f" ? () => wholeScreen(!s.isFull())
        : null;
    if (run) {
      e.preventDefault();
      await run();
      return;
    }
    if (e.key === "Escape") {
      if (s.isFull()) await wholeScreen(false);
      else s.escape();
    }
  }

  async function sideBySide() {
    try {
      await api.tileWindows("edit");
    } catch (e) {
      notify(`Couldn't arrange the windows: ${e}`, { warn: true });
    }
  }

  let unlisten: (() => void) | null = null;
  onMount(async () => {
    document.title = "FoxCull Edit";
    await restoreSaved();
    await drainInbox();
    unlisten = await api.onToolInbox(() => void drainInbox()).catch(() => null);
  });
  onDestroy(() => {
    unlisten?.();
    if (saveTimer) clearTimeout(saveTimer);
    save();
  });
</script>

<!-- A close within half a second of a change must not lose it. -->
<svelte:window {onkeydown} ondragend={() => (dropHot = false)} onpagehide={save} onblur={save} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- dropcapture: a drop on a track stops propagation (it's handled there),
     so the hint is cleared on the way down instead. -->
<div class="editWin" class:dropHot ondragover={onDragOver} ondragleave={onDragLeave} ondrop={onDrop} ondropcapture={() => (dropHot = false)}>
  <EditStudio bind:this={studio} onchange={persist} onsidebyside={sideBySide} onadded={(r) => void report(r)} note={notify} />
  {#if dropHot}
    <div class="dropHint" aria-hidden="true">Drop to add at the end, or on the timeline to choose the place</div>
  {/if}
  {#if notices.length}
    <div class="notices" role="status" aria-live="polite">
      {#each notices as n (n.id)}
        <div class="notice" class:warn={n.warn}>
          <span>{n.text}</span>
          {#if n.action}
            <button class="act" onclick={() => { n.action?.run(); dismiss(n.id); }}>{n.action.label}</button>
          {/if}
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
