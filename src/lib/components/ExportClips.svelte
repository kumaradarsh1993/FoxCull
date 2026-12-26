<script lang="ts">
  // Export clips: the parts of the chosen videos on the left, the one you're on
  // as a picture on the right, with the frame of the new shape on it.
  import { onMount, untrack } from "svelte";
  import { api } from "$lib/api";
  import { fmtBytes } from "$lib/activity.svelte";
  import { clipExport as x, SHAPES, type Row } from "$lib/clip-export.svelte";
  import { cropOf, hasRoom, middleOf } from "$lib/crop-frame";
  import { fmtT, type Seg } from "$lib/segments";
  import type { MediaItem } from "$lib/types";
  import type { Middle } from "$lib/crop-frame";
  import CropFrame from "./CropFrame.svelte";

  let {
    writable,
    day,
    onremember,
  }: {
    writable: boolean;
    /** The day a video was filmed, as 2026-10-12. */
    day: (i: MediaItem) => string;
    /** Frames that were placed here, for the parts to keep. */
    onremember: (path: string, frames: { in_s: number; frame: Middle }[]) => void;
  } = $props();

  let el = $state<HTMLDivElement | null>(null);
  let vid = $state<HTMLVideoElement | null>(null);
  let list = $state<HTMLDivElement | null>(null);
  let size = $state<{ w: number; h: number } | null>(null);
  let boxW = $state(0);
  let boxH = $state(0);
  let playing = $state(false);
  let failed = $state(false);
  /** Where the preview is within the part, in seconds from its start. */
  let pos = $state(0);
  let src = $state("");
  onMount(() => el?.focus());

  let row = $derived(x.row);
  let part = $derived<Seg>(row?.seg ?? { in_s: 0, out_s: row ? (x.lengths[row.item.path] ?? 0) : 0 });
  let len = $derived(Math.max(0, part.out_s - part.in_s));
  /** The picture, whole, as large as there is room. */
  let pic = $derived.by(() => {
    if (!size || !boxW || !boxH) return null;
    const k = Math.min(boxW / size.w, boxH / size.h);
    return { w: Math.round(size.w * k), h: Math.round(size.h * k) };
  });
  let room = $derived(!!size && x.aspect != null && hasRoom(size, x.aspect));

  // Another video: its file, or the copy made of it that can be played here. Not
  // another part of the same one: the file stays, so nothing would tell its size.
  let path = $derived(row?.item.path);
  $effect(() => {
    if (!path) return;
    size = null;
    failed = false;
    playing = false;
    src = api.fileSrc(path);
  });
  // Another part: a picture from its middle says more than its first one.
  $effect(() => {
    const at = part.in_s + len / 2;
    void [row?.key, src];
    untrack(() => {
      pos = len / 2;
      if (vid?.readyState) go(at);
    });
  });
  function go(t: number) {
    if (vid && Number.isFinite(t)) vid.currentTime = t;
  }
  function onmeta() {
    if (!vid) return;
    if (!vid.videoWidth) return onfail();
    size = { w: vid.videoWidth, h: vid.videoHeight };
    if (row && !x.lengths[row.item.path]) x.lengths[row.item.path] = vid.duration;
    go(part.in_s + pos);
  }
  function onfail() {
    const mine = path;
    if (!mine) return;
    void api.videoProxyCached(mine).then((copy) => {
      if (path !== mine) return;
      if (copy && src !== api.fileSrc(copy)) src = api.fileSrc(copy);
      else failed = true;
    });
  }
  function toggle() {
    if (!vid) return;
    if (vid.paused) {
      if (vid.currentTime >= part.out_s - 0.1 || vid.currentTime < part.in_s) go(part.in_s);
      void vid.play().catch(() => {});
    } else vid.pause();
  }
  function ontime() {
    if (!vid || vid.seeking) return;
    // Round and round within the part.
    if (!vid.paused && len && vid.currentTime >= part.out_s) go(part.in_s);
    pos = Math.max(0, Math.min(len, vid.currentTime - part.in_s));
  }

  function step(d: number) {
    x.at = Math.max(0, Math.min(x.shown.length - 1, x.at + d));
    requestAnimationFrame(() => list?.querySelector(".row.cur")?.scrollIntoView({ block: "nearest" }));
  }
  const start = () => writable && x.chosen.length && x.run(day, onremember);
  function key(e: KeyboardEvent) {
    e.stopPropagation(); // nothing here may mark the videos behind it
    const on = (e.target as HTMLElement).tagName;
    if (e.key === "Escape") x.close();
    else if (e.key === "Enter" && on !== "BUTTON") start();
    else if (e.key === "ArrowDown") step(1);
    else if (e.key === "ArrowUp") step(-1);
    else if (e.key === " " && on !== "BUTTON" && on !== "INPUT") toggle();
    else return;
    e.preventDefault();
  }
  const name = (r: Row) => r.item.name.replace(/\.[^.]+$/, "");
  const what = (r: Row) => (r.seg ? `${fmtT(r.seg.in_s)} – ${fmtT(r.seg.out_s)}` : "whole video");
  const secs = (s: number) => (s >= 60 ? `${Math.floor(s / 60)} min ${Math.round(s % 60)} s` : `${Number(s.toFixed(1))} s`);
  let videos = $derived(new Set(x.rows.map((r) => r.item.path)).size);
  let whole = $derived(x.chosen.filter((r) => !r.seg).length);
  let total = $derived(x.chosen.reduce((a, r) => a + x.lengthOf(r), 0));
  let allOn = $derived(x.shown.every((r) => r.on));
</script>

<button class="back" aria-label="Close" onclick={() => x.close()}></button>
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="sheet" role="dialog" aria-modal="true" aria-label="Export clips" tabindex="-1" bind:this={el} onkeydown={key}>
  <header>
    <h2>Export clips</h2>
    <p>Small files for your phone or a reel, in “FoxCull Clips” on this drive. The {videos === 1 ? "video stays" : "videos stay"} as {videos === 1 ? "it is" : "they are"}.</p>
  </header>

  <div class="shapes" role="radiogroup" aria-label="Shape">
    {#each SHAPES as s (s.id)}
      <button class:on={x.shape === s.id} role="radio" aria-checked={x.shape === s.id} onclick={() => (x.shape = s.id)}>
        <i style="aspect-ratio:{s.aspect ?? 16 / 9}"></i>{s.label}
      </button>
    {/each}
    <span class="hint">{SHAPES.find((s) => s.id === x.shape)!.hint}</span>
  </div>

  <div class="body">
    <div class="side">
      {#if x.starred}
        <div class="stars" role="radiogroup" aria-label="Only from so many stars">
          {#each [0, 1, 2, 3, 4, 5] as k (k)}
            <button class:on={x.min === k} role="radio" aria-checked={x.min === k} onclick={() => { x.min = k; x.at = 0; }} title={k ? `Only from ${k} star${k === 1 ? "" : "s"}` : "All of them"}>{k ? `${k}★` : "All"}</button>
          {/each}
        </div>
      {/if}
      <div class="list" bind:this={list}>
        {#each x.shown as r, i (r.key)}
          <div class="row" class:cur={r === row} class:off={!r.on}>
            <input type="checkbox" bind:checked={r.on} aria-label={`Export ${name(r)}, ${what(r)}`} />
            <button onclick={() => (x.at = i)}>
              <span class="n">{name(r)}{#if r.seg}<em>part {r.n}</em>{/if}</span>
              <span class="w">{what(r)}{#if r.seg}{" "}· {secs(x.lengthOf(r))}{/if}{#if r.stars}<b>{"★".repeat(r.stars)}</b>{/if}</span>
            </button>
          </div>
        {:else}
          <p class="none">No part has that many stars.</p>
        {/each}
      </div>
      {#if x.shown.length > 1}
        <button class="all" onclick={() => { const to = !allOn; for (const r of x.shown) r.on = to; }}>{allOn ? "None" : "All"}</button>
      {/if}
    </div>

    <div class="stage">
      <div class="room" bind:clientWidth={boxW} bind:clientHeight={boxH}>
        <div class="pic" style={pic ? `width:${pic.w}px;height:${pic.h}px` : "visibility:hidden"}>
          <!-- svelte-ignore a11y_media_has_caption -->
          <video
            bind:this={vid}
            {src}
            preload="auto"
            playsinline
            onloadedmetadata={onmeta}
            onerror={onfail}
            ontimeupdate={ontime}
            onseeked={ontime}
            onplay={() => (playing = true)}
            onpause={() => (playing = false)}
          ></video>
          {#if row && size && x.aspect != null}
            {#if room}
              <CropFrame picture={size} aspect={x.aspect} crop={cropOf(row.frame, size, x.aspect)} onchange={(c) => size && x.aspect != null && x.place(middleOf(c, size, x.aspect))} onclick={toggle} />
            {/if}
          {/if}
        </div>
        {#if failed}<p class="cant">This video can't be shown here, but it can be exported.</p>{/if}
      </div>
      <div class="under">
        <button class="play" onclick={toggle} disabled={failed || !size} aria-label={playing ? "Pause" : "Play"} title={playing ? "Pause (Space)" : "Play this part (Space)"}>
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d={playing ? "M7 5h3.6v14H7zM13.4 5H17v14h-3.6z" : "M8 5.2v13.6L19 12z"} /></svg>
        </button>
        <input type="range" min="0" max={len || 1} step="0.05" value={pos} disabled={failed || !len} oninput={(e) => { vid?.pause(); pos = +e.currentTarget.value; go(part.in_s + pos); }} aria-label="Where in this part" />
        <span class="t">{fmtT(pos)} / {fmtT(len)}</span>
        {#if x.aspect != null && x.shown.length > 1}
          <button class="btn sm" onclick={() => x.placeAll()} disabled={!room} title="Put the frame at the same spot in every clip of this list">Same spot for all</button>
        {/if}
      </div>
      {#if x.aspect != null}
        <p class="say">{room ? "Drag the bright frame to what matters. Every part keeps its own." : size ? "This one fits the shape as it is." : ""}&nbsp;</p>
      {/if}
    </div>
  </div>

  <footer>
    <span class="sum">
      {#if !writable}This drive is read-only, so clips can't be saved on it.
      {:else if x.chosen.length}
        <strong>{x.chosen.length} clip{x.chosen.length === 1 ? "" : "s"}</strong>{total ? ` · ${secs(total)}` : ""}{x.bytes != null ? ` · about ${fmtBytes(x.bytes)}` : ""}
        {#if whole}<em>{whole === 1 ? "1 is a whole video: no part of it is marked" : `${whole} are whole videos: no part of them is marked`}</em>{/if}
      {:else}Nothing chosen{/if}
    </span>
    <button class="btn" onclick={() => x.close()}>Cancel</button>
    <button class="btn accent" disabled={!writable || !x.chosen.length} onclick={start}>Export{x.chosen.length ? ` ${x.chosen.length} clip${x.chosen.length === 1 ? "" : "s"}` : ""}</button>
  </footer>
</div>

<style>
  .back { position: fixed; inset: 0; z-index: 294; border: 0; background: rgba(0, 0, 0, 0.6); cursor: default; }
  .sheet {
    position: fixed;
    left: 50%;
    top: 50%;
    z-index: 296;
    display: flex;
    flex-direction: column;
    width: min(1240px, 94vw);
    height: min(860px, calc(100vh - 48px));
    padding: 20px 22px 16px;
    transform: translate(-50%, -50%);
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    background: var(--bg-elev);
    box-shadow: var(--shadow);
    outline: none;
  }
  header { display: flex; align-items: baseline; gap: 14px; margin-bottom: 12px; }
  h2 { margin: 0; font-family: var(--font-display); font-size: var(--fs-xl); font-weight: var(--fw-semibold); white-space: nowrap; }
  header p { margin: 0; color: var(--text-dim); font-size: var(--fs-md); }
  .shapes { display: flex; align-items: center; gap: 6px; margin-bottom: 14px; }
  .shapes button {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding: 0 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-panel);
    color: var(--text-dim);
    font-size: var(--fs-md);
  }
  .shapes button:hover { color: var(--text); }
  .shapes button.on { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 20%, var(--bg-panel)); color: var(--text); font-weight: var(--fw-medium); }
  .shapes i { height: 16px; border: 1.5px solid currentColor; border-radius: 2px; }
  .hint { margin-left: 10px; color: var(--text-faint); font-size: var(--fs-sm); line-height: 1.4; }
  .body { display: grid; flex: 1; grid-template-columns: minmax(230px, 300px) 1fr; gap: 16px; min-height: 0; }
  .side { display: flex; flex-direction: column; gap: 8px; min-height: 0; }
  .stars { display: flex; gap: 2px; padding: 2px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--bg-panel); }
  .stars button { flex: 1; height: 26px; padding: 0; border-radius: 6px; color: var(--text-dim); font-size: var(--fs-sm); }
  .stars button:hover:not(.on) { background: var(--bg-hover); color: var(--text); }
  .stars button.on { background: var(--accent); color: var(--accent-on); }
  .list { flex: 1; min-height: 0; overflow-y: auto; border: 1px solid var(--border-soft); border-radius: var(--radius-sm); background: var(--bg-panel); }
  .row { display: flex; align-items: center; gap: 10px; padding: 0 0 0 10px; border-left: 3px solid transparent; }
  .row.cur { border-left-color: var(--accent); background: color-mix(in srgb, var(--accent) 14%, transparent); }
  .row.off button { opacity: 0.5; }
  .row input { flex: none; width: 16px; height: 16px; margin: 0; accent-color: var(--accent); }
  .row button { display: flex; flex: 1; flex-direction: column; gap: 1px; min-width: 0; padding: 7px 8px 7px 0; text-align: left; }
  .n { overflow: hidden; color: var(--text); font-size: var(--fs-md); text-overflow: ellipsis; white-space: nowrap; }
  .n em { margin-left: 7px; color: var(--text-dim); font-style: normal; }
  .w { color: var(--text-dim); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }
  .w b { margin-left: 7px; color: var(--star); font-weight: normal; letter-spacing: 0.5px; }
  .none { margin: 14px; color: var(--text-dim); font-size: var(--fs-md); }
  .all { align-self: flex-start; padding: 2px 8px; border-radius: var(--radius-xs); color: var(--text-dim); font-size: var(--fs-sm); }
  .all:hover { background: var(--bg-hover); color: var(--text); }
  .stage { display: flex; flex-direction: column; gap: 9px; min-width: 0; min-height: 0; }
  .room { position: relative; display: grid; flex: 1; place-items: center; min-height: 0; overflow: hidden; border-radius: var(--radius-sm); background: #0b0c0e; }
  .pic { position: relative; }
  video { display: block; width: 100%; height: 100%; }
  .cant { position: absolute; inset: auto 20px; margin: 0; color: #c9ccd1; font-size: var(--fs-md); text-align: center; }
  .under { display: flex; align-items: center; gap: 10px; }
  .play { display: grid; flex: none; place-items: center; width: 32px; height: 32px; border-radius: 50%; background: var(--bg-panel); color: var(--text); }
  .play:hover:not(:disabled) { background: var(--bg-hover); }
  .play:disabled { opacity: 0.4; }
  .play svg { width: 16px; height: 16px; fill: currentColor; }
  .under input { flex: 1; min-width: 60px; accent-color: var(--accent); }
  .t { color: var(--text-dim); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .say { margin: -4px 0 0; color: var(--text-faint); font-size: var(--fs-sm); }
  footer { display: flex; align-items: center; gap: 8px; margin-top: 14px; }
  .sum { flex: 1; min-width: 0; color: var(--text-dim); font-size: var(--fs-md); font-variant-numeric: tabular-nums; }
  .sum strong { color: var(--text); font-weight: var(--fw-semibold); }
  .sum em { margin-left: 10px; color: var(--text-faint); font-style: normal; }
</style>
