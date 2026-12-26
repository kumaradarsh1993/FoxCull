<script lang="ts">
  // Two to four shots side by side, to pick the best of a burst. Used in the
  // library and on the second screen. One of them is the active one: marks go
  // to it, the arrow keys move between them, and if it is a video it is the
  // one that plays (a single decoder and a single sound, however many clips).
  import { developVersion } from "$lib/develop.svelte";
  import { api } from "$lib/api";
  import { display, LOUPE_HD, LOUPE_4K } from "$lib/display.svelte";
  import { bestGrid, type PlayerState } from "$lib/second-screen";
  import type { CutStep } from "$lib/segments";
  import { loadVideoPosterHires } from "$lib/thumbnail-loader";
  import { LABEL_VAR, type MediaItem, type VideoSegment } from "$lib/types";
  import Loupe from "./Loupe.svelte";

  let {
    items,
    activePath,
    onpick,
    onstate,
    onranges,
    oncuts,
    onexport,
    onclose,
    player = $bindable(null),
  }: {
    items: MediaItem[];
    activePath: string | null;
    onpick: (path: string) => void;
    onstate?: (s: PlayerState) => void;
    onranges?: (path: string, ranges: VideoSegment[]) => void;
    oncuts?: (step: CutStep) => void;
    onexport?: (path: string, only: VideoSegment | null) => void;
    /** Draws a way out in the corner (the library; the second screen has its
     *  own on the strip). */
    onclose?: () => void;
    /** The active video's player, for the keyboard. Null for a photo. */
    player?: ReturnType<typeof Loupe> | null;
  } = $props();

  let w = $state(1);
  let h = $state(1);
  /** Each picture's shape, known once it has loaded (3:2 until then). */
  let aspect = $state<Record<string, number>>({});
  let src = $state<Record<string, string>>({});
  let failed = $state<Record<string, boolean>>({});

  let grid = $derived(bestGrid(items.map((i) => aspect[i.path] ?? 1.5), w, h));
  let edge = $derived(Math.max(w / grid.cols, h / grid.rows) * display.dpr > LOUPE_HD * 1.15 ? LOUPE_4K : LOUPE_HD);

  const asked = new Map<string, number>(); // path (and look) -> edge already requested
  $effect(() => {
    const want = edge;
    for (const it of items) {
      const id = `${it.path}#${developVersion(it.path)}`;
      if (it.missing || it.kind === "other" || (asked.get(id) ?? 0) >= want) continue;
      asked.set(id, want);
      const p = it.kind === "video" ? loadVideoPosterHires(it.path) : api.loupeSrc(it.path, want).then((f) => api.fileSrc(f));
      p.then((url) => {
        if (url) src[it.path] = url;
        else failed[it.path] = true;
      }).catch(() => (failed[it.path] = true));
    }
  });
</script>

<div class="compare" bind:clientWidth={w} bind:clientHeight={h} style="--cols:{grid.cols}; --rows:{grid.rows}">
  {#each items as it, i (it.path)}
    {@const on = it.path === activePath}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="pane" class:on class:reject={it.flag === "reject"} onclick={() => !on && onpick(it.path)}>
      <div class="pic">
        {#if it.kind === "video" && on && !it.missing}
          <Loupe item={it} bind:this={player} {onstate} {onranges} {oncuts} {onexport} />
        {:else if src[it.path]}
          <img
            src={src[it.path]}
            alt={it.name}
            draggable="false"
            onload={(e) => {
              const im = e.currentTarget as HTMLImageElement;
              if (im.naturalHeight) aspect[it.path] = im.naturalWidth / im.naturalHeight;
            }}
          />
          {#if it.kind === "video"}<span class="clip" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M8 5.2v13.6L19 12z" /></svg></span>{/if}
        {:else}
          <span class="none">{it.missing ? "File not found" : failed[it.path] || it.kind === "other" ? "Can't preview this file" : ""}</span>
        {/if}
      </div>
      <div class="cap">
        <span class="n">{i + 1}</span>
        <span class="name" title={it.path}>{it.name}</span>
        {#if it.rating}<span class="stars">{"★".repeat(it.rating)}</span>{/if}
        {#if it.label}<span class="dot" style="background:var({LABEL_VAR[it.label] ?? '--text-faint'})"></span>{/if}
        {#if it.flag}<span class="flag {it.flag}">{it.flag === "pick" ? "✓ Pick" : "✕ Reject"}</span>{/if}
      </div>
    </div>
  {/each}
  {#if onclose}
    <button class="out" onclick={onclose} title="Back to the grid (Esc or C)">
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" /></svg>Stop comparing
    </button>
  {/if}
</div>

<style>
  .out {
    position: absolute;
    top: 14px;
    right: 14px;
    z-index: 5;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: var(--control-h-sm);
    padding: 0 11px;
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: var(--radius-sm);
    background: rgba(12, 14, 18, 0.72);
    color: #fff;
    font-size: var(--fs-md);
  }
  .out:hover {
    background: rgba(48, 52, 62, 0.9);
  }
  .out svg {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
  }
  .compare {
    position: relative;
    width: 100%;
    height: 100%;
    display: grid;
    grid-template-columns: repeat(var(--cols), minmax(0, 1fr));
    grid-template-rows: repeat(var(--rows), minmax(0, 1fr));
    gap: 6px;
    padding: 6px;
    background: #050607;
  }
  .pane {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border-radius: var(--radius-sm);
    overflow: hidden;
    outline: 2px solid transparent;
    outline-offset: -2px;
    cursor: pointer;
  }
  .pane.on {
    outline-color: var(--accent);
    cursor: default;
  }
  .pic {
    position: relative;
    flex: 1;
    min-height: 0;
    display: grid;
    place-items: center;
  }
  .pic img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .pane.reject .pic img {
    opacity: 0.45;
  }
  .clip {
    position: relative;
    display: grid;
    place-items: center;
    width: 54px;
    height: 54px;
    border-radius: 50%;
    background: rgba(0, 0, 0, 0.55);
    pointer-events: none;
  }
  .clip svg {
    width: 26px;
    fill: #fff;
  }
  .none {
    color: rgba(255, 255, 255, 0.55);
    font-size: var(--fs-md);
  }
  /* White on near-black in every theme: this is the picture's surround. */
  .cap {
    flex: none;
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    height: 34px;
    padding: 0 12px;
    color: rgba(255, 255, 255, 0.72);
    font-size: var(--fs-md);
  }
  .pane.on .cap {
    color: #fff;
  }
  .n {
    color: rgba(255, 255, 255, 0.45);
    font-variant-numeric: tabular-nums;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .stars {
    flex: none;
    color: var(--star);
  }
  .dot {
    flex: none;
    width: 10px;
    height: 10px;
    border-radius: 50%;
  }
  .flag {
    flex: none;
    font-weight: var(--fw-semibold);
  }
  .flag.pick {
    color: var(--pick);
  }
  .flag.reject {
    color: var(--reject);
  }
</style>
