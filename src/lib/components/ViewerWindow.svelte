<script lang="ts">
  // The second screen: whatever is active in the library, as large as this
  // monitor allows. It shows and plays; the library decides (see
  // $lib/second-screen.ts). Keys pressed here go to the library, so every
  // shortcut works whichever window you clicked last.
  import { onDestroy, onMount } from "svelte";
  import { api } from "$lib/api";
  import { display } from "$lib/display.svelte";
  import { prefetchLoupe } from "$lib/thumbnail-loader";
  import { canLetGo, hear, tell, type PlayerState, type ViewerCmd, type ViewerLive, type ViewerShow } from "$lib/second-screen";
  import { LABEL_VAR, type MediaItem } from "$lib/types";
  import Loupe from "./Loupe.svelte";
  import CompareGrid from "./CompareGrid.svelte";
  import DevelopStage from "./develop/DevelopStage.svelte";

  let item = $state.raw<MediaItem | null>(null);
  /** Same item with its latest marks. Kept apart from `item`: handing the
   *  player a new object for the same clip would restart it at every star. */
  let marked = $state.raw<MediaItem | null>(null);
  let compare = $state.raw<MediaItem[] | null>(null);
  let position = $state("");
  /** The library's Develop panel is open: its picture, live. */
  let live = $state.raw<ViewerLive | null>(null);
  let liveFailed = $state<string | null>(null);
  let liveOn = $derived(!!live && live.path === item?.path && liveFailed !== live.path && !item.missing && !compare);
  let showInfo = $state(false);
  let origin = $state.raw<ViewerShow["origin"]>(null);
  let nextVideo = $state<string | null>(null);
  let casting = $state(false);
  let castState = $state<string | null>(null);
  let player = $state<ReturnType<typeof Loupe> | null>(null);
  let screens = $state(1);
  let ready = $state(false);

  // ── what the library sends ────────────────────────────────────────────────
  // Holding an arrow key sends ~30 items a second. The first lands at once and
  // the rest at a pace a person can see, always ending on the one you stopped at.
  const PACE_MS = 90;
  let lastApplied = 0;
  let waiting: ReturnType<typeof setTimeout> | undefined;
  function onShow(s: ViewerShow) {
    clearTimeout(waiting);
    const since = performance.now() - lastApplied;
    if (since >= PACE_MS || s.item?.path === item?.path) apply(s);
    else waiting = setTimeout(() => apply(s), PACE_MS - since);
  }
  const same = (a: MediaItem | null, b: MediaItem | null) =>
    a === b || (!!a && !!b && a.path === b.path && a.missing === b.missing && a.mtime === b.mtime && a.size === b.size);

  function apply(s: ViewerShow) {
    ready = true;
    const moved = !same(item, s.item);
    const marksChanged = JSON.stringify([marked?.rating, marked?.label, marked?.flag]) !== JSON.stringify([s.item?.rating, s.item?.label, s.item?.flag]);
    if (moved) {
      item = s.item;
      lastApplied = performance.now();
      now = null;
      if (s.item?.kind !== "video") tell("main", "viewer-player", null);
    }
    marked = s.item;
    compare = s.compare;
    position = s.position;
    showInfo = s.showInfo;
    origin = s.origin;
    nextVideo = s.nextVideo;
    casting = s.casting;
    castState = s.castState;
    if (moved || marksChanged) flashBar();
    prefetchLoupe(s.next, display.loupeEdge);
  }

  // ── driving the player ────────────────────────────────────────────────────
  let now: PlayerState | null = null;
  /** Asked to play a clip that hasn't opened yet (a double-click in the grid
   *  selects it and plays it in one go): play once it has. */
  let playWhenReady: string | null = null;
  function onState(s: PlayerState) {
    now = s;
    tell("main", "viewer-player", s);
    if (playWhenReady && playWhenReady === s.path && s.dur > 0) {
      playWhenReady = null;
      if (s.paused) player?.togglePlay();
    }
  }
  function onCmd(c: ViewerCmd) {
    if (c.cmd === "toggle") {
      if (!player || now?.path !== c.path || !now.dur) playWhenReady = playWhenReady === c.path ? null : c.path;
      else player.togglePlay();
      return;
    }
    if (!player) return;
    if (c.cmd === "seekBy") player.seekBy(c.s);
    else if (c.cmd === "seekTo") player.seekToFrac(c.frac, c.final);
    else if (c.cmd === "in") player.setInPoint();
    else if (c.cmd === "out") player.setOutPoint();
    else if (c.cmd === "skim") player.toggleSkim(c.slower);
    else if (c.cmd === "grab") player.grabHere();
    else if (c.cmd === "shorten") player.shortenPart();
    else if (c.cmd === "part") void (c.what === "stars" ? player.ratePart(c.stars ?? 0) : c.what === "reject" ? player.rejectPart() : player.clearPart());
    else if (c.cmd === "cuts") player.showCuts(c.path, c.cuts);
    else if (c.cmd === "nudge") player.nudgeMark(c.dir, c.big);
    else if (c.cmd === "letGo") player.letGo();
  }

  // ── the bar at the top: which shot this is, and the window's own buttons ──
  let barShown = $state(false);
  let pointer = $state(false);
  let barTimer: ReturnType<typeof setTimeout> | undefined;
  let pointerTimer: ReturnType<typeof setTimeout> | undefined;
  function flashBar() {
    barShown = true;
    clearTimeout(barTimer);
    barTimer = setTimeout(() => (barShown = false), 2200);
  }
  function onpointermove(e: PointerEvent) {
    if (e.movementX === 0 && e.movementY === 0) return; // the page moved, not the mouse
    pointer = true;
    clearTimeout(pointerTimer);
    pointerTimer = setTimeout(() => (pointer = false), 2200);
  }

  let fullscreen = $state(true);
  async function toggleFullscreen(on: boolean | null = null) {
    const i = await api.viewerFullscreen(on).catch(() => null);
    if (i) fullscreen = i.fullscreen;
  }
  let note = $state<string | null>(null);
  async function swap() {
    try {
      const i = await api.viewerSwap();
      fullscreen = i.fullscreen;
    } catch (e) {
      note = String(e);
      setTimeout(() => (note = null), 3000);
    }
  }

  // ── keys ──────────────────────────────────────────────────────────────────
  function onkeydown(e: KeyboardEvent) {
    if (["Shift", "Control", "Alt", "Meta"].includes(e.key)) return;
    const plain = !e.ctrlKey && !e.metaKey && !e.altKey;
    e.preventDefault(); // nothing here scrolls, and a focused button must not take Space too
    if (plain && e.key.toLowerCase() === "f") {
      void toggleFullscreen();
      return;
    }
    if (e.key === "Escape" && !compare && !canLetGo(now)) {
      if (fullscreen) void toggleFullscreen(false);
      return;
    }
    const { key, code, shiftKey, ctrlKey, metaKey, altKey, repeat } = e;
    tell("main", "viewer-key", { key, code, shiftKey, ctrlKey, metaKey, altKey, repeat });
  }

  const offs: Promise<() => void>[] = [];
  onMount(() => {
    offs.push(hear("viewer-live", (l) => (live = l)), hear("viewer-show", onShow), hear("viewer-cmd", onCmd));
    void Promise.all(offs).then(() => tell("main", "viewer-hello", null));
    void api.viewerCheck().then((i) => {
      if (!i) return;
      fullscreen = i.fullscreen;
      screens = i.screens;
    });
  });
  onDestroy(() => {
    for (const o of offs) void o.then((f) => f());
    clearTimeout(waiting);
    clearTimeout(barTimer);
    clearTimeout(pointerTimer);
  });
  // The window's own size buttons and Alt+Enter-style changes land here too.
  $effect(() => {
    void display.w;
    void display.h;
    void api.viewerCheck().then((i) => {
      if (i) {
        fullscreen = i.fullscreen;
        screens = i.screens;
      }
    }).catch(() => {});
  });
</script>

<svelte:window {onkeydown} {onpointermove} oncontextmenu={(e) => e.preventDefault()} />

<div class="viewer" class:idle={!pointer && fullscreen}>
  {#if compare}
    <CompareGrid
      items={compare}
      activePath={marked?.path ?? null}
      onpick={(p) => tell("main", "viewer-pick", p)}
      onstate={onState}
      onranges={(path, ranges) => tell("main", "viewer-ranges", { path, ranges })}
      oncuts={(s) => tell("main", "viewer-cuts", s)}
      onexport={(path, only) => tell("main", "viewer-export", { path, only })}
      bind:player
    />
  {:else if item}
    <Loupe
      {item}
      {showInfo}
      {origin}
      onshow={(p) => tell("main", "viewer-show-other", p)}
      {casting}
      castPlayerState={castState}
      oncasttoggle={() => tell("main", "viewer-key", { key: " ", code: "Space", shiftKey: false, ctrlKey: false, metaKey: false, altKey: false, repeat: false })}
      onstate={onState}
      onranges={(path, ranges) => tell("main", "viewer-ranges", { path, ranges })}
      oncuts={(s) => tell("main", "viewer-cuts", s)}
      onexport={(path, only) => tell("main", "viewer-export", { path, only })}
      {nextVideo}
      onnext={(path, why) => tell("main", "viewer-next", { path, why })}
      covered={liveOn}
      bind:this={player}
    >
      {#if liveOn && live}
        <DevelopStage {item} develop={live.develop} before={live.before} lane="viewer" zoomable={false} onfail={(p) => (liveFailed = p)} />
      {/if}
    </Loupe>
  {:else}
    <div class="empty">
      {ready ? "Pick a photo or video in the library and it shows here." : ""}
    </div>
  {/if}

  <div class="bar" class:shown={pointer || (barShown && !compare)} class:buttons={pointer}>
    {#if marked && !compare}
      {#if !showInfo}
        <span class="name">{marked.name}</span>
        <span class="pos">{position}</span>
      {/if}
      {#if marked.rating}<span class="stars">{"★".repeat(marked.rating)}</span>{/if}
      {#if marked.label}<span class="dot" style="background:var({LABEL_VAR[marked.label] ?? '--text-faint'})"></span>{/if}
      {#if marked.flag}<span class="flag {marked.flag}">{marked.flag === "pick" ? "✓ Pick" : "✕ Reject"}</span>{/if}
    {/if}
    <span class="spacer"></span>
    <div class="btns">
      {#if screens > 1}
        <button onclick={swap} title="Swap screens: the picture and the library change places">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 8h13M13.5 4.5 17 8l-3.5 3.5M20 16H7M10.5 12.5 7 16l3.5 3.5" /></svg>Swap screens
        </button>
      {/if}
      <button onclick={() => toggleFullscreen()} title="Full screen on or off (F)">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d={fullscreen ? "M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5" : "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"} /></svg>{fullscreen ? "Window" : "Full screen"}
      </button>
      <button onclick={() => api.viewerClose()} title="Close the second screen (S)">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" /></svg>Close
      </button>
    </div>
  </div>
  {#if note}<div class="note" role="status">{note}</div>{/if}
</div>

<style>
  .viewer {
    position: fixed;
    inset: 0;
    background: #050607;
    overflow: hidden;
    user-select: none;
  }
  .viewer.idle,
  .viewer.idle :global(*) {
    cursor: none !important;
  }
  .empty {
    height: 100%;
    display: grid;
    place-items: center;
    color: rgba(255, 255, 255, 0.5);
    font-size: var(--fs-lg);
  }
  .bar {
    position: absolute;
    inset: 0 0 auto 0;
    z-index: 25;
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 56px;
    padding: 10px 16px 26px 22px;
    background: linear-gradient(rgba(0, 0, 0, 0.62), transparent);
    color: #fff;
    font-size: var(--fs-lg);
    text-shadow: 0 1px 3px rgba(0, 0, 0, 0.7);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--dur-menu) ease;
  }
  .bar.shown {
    opacity: 1;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--fw-semibold);
  }
  .pos {
    flex: none;
    color: rgba(255, 255, 255, 0.7);
    font-size: var(--fs-md);
    font-variant-numeric: tabular-nums;
  }
  .stars {
    flex: none;
    color: var(--star);
  }
  .dot {
    flex: none;
    width: 12px;
    height: 12px;
    border-radius: 50%;
  }
  .flag {
    flex: none;
    font-weight: var(--fw-semibold);
  }
  .flag.pick {
    color: #5fd39a;
  }
  .flag.reject {
    color: #ff7b7b;
  }
  .spacer {
    flex: 1;
  }
  .btns {
    display: flex;
    gap: 8px;
    visibility: hidden;
  }
  .bar.buttons .btns {
    visibility: visible;
    pointer-events: auto;
  }
  .btns button {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    min-height: var(--control-h);
    padding: 0 12px;
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: var(--radius-sm);
    background: rgba(12, 14, 18, 0.72);
    color: #fff;
    font-size: var(--fs-md);
    white-space: nowrap;
  }
  .btns button:hover {
    background: rgba(48, 52, 62, 0.9);
  }
  .btns svg {
    width: 15px;
    height: 15px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.9;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .note {
    position: absolute;
    left: 50%;
    top: 66px;
    z-index: 26;
    transform: translateX(-50%);
    padding: 8px 14px;
    border-radius: var(--radius-md);
    background: rgba(12, 14, 18, 0.86);
    color: #fff;
    font-size: var(--fs-md);
  }
</style>
