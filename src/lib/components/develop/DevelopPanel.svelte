<script lang="ts">
  // The Develop panel, down the right side of the window. Everything it does goes
  // through `develop` (develop-session.svelte.ts); this file is only what it looks
  // like. Room is given to the looks: they take whatever height the sliders leave.
  import { develop, LIGHT, COLOUR, DETAIL, STRAIGHTEN, type SliderDef } from "$lib/develop-session.svelte";
  import { display } from "$lib/display.svelte";
  import { RATIOS } from "$lib/frame";
  import { glyphSvg } from "$lib/icons";
  import { isMac } from "$lib/platform";
  import type { MediaItem } from "$lib/types";
  import DevSlider from "./DevSlider.svelte";
  import LookGrid from "./LookGrid.svelte";

  let {
    item,
    targets,
    onclose,
    onedit,
    onexport,
  }: {
    /** What is active in the library: a photo, a video, or nothing. */
    item: MediaItem | null;
    /** The selected photos. */
    targets: MediaItem[];
    onclose: () => void;
    /** Take a video to the Edit window. */
    onedit: () => void;
    onexport: () => void;
  } = $props();

  const mod = isMac ? "⌘" : "Ctrl+";
  const shift = isMac ? "⇧" : "Shift+";
  let detail = $state(false);
  let many = $derived(targets.length > 1 ? targets.map((t) => t.path) : null);
  let off = $derived(!develop.path || !!develop.failed || !!item?.missing);
  let detailUsed = $derived(DETAIL.some((d) => develop.d[d.key]));

  // The thumbnails follow the sliders, a moment after they stop. They are made from
  // the open photo, so they wait until it is.
  $effect(() => {
    void [develop.path, develop.d, develop.info];
    if (off) return;
    const edge = Math.round(150 * display.dpr);
    const t = setTimeout(() => void develop.makeStrip(edge), !develop.info ? 900 : develop.strip.length ? 220 : 30);
    return () => clearTimeout(t);
  });

  const AMOUNT: SliderDef = { key: "exposure", label: "Strength", min: 0, max: 1, step: 0.01, hint: "How much of the look" };
  const used = (defs: SliderDef[]) => defs.some((d) => develop.d[d.key]);
  function clear(defs: SliderDef[]) {
    for (const d of defs) develop.slide(d, 0);
  }
  const hold = (e: PointerEvent) => {
    if (e.button !== 0) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    develop.before = true;
  };
  const letGo = () => (develop.before = false);

  /** The engine's reason without its technical tail. */
  const plain = (s: string) => s.replace(/\s*\(.*$/s, "").replace(/[.\s]+$/, "");

  let trouble = $derived(
    develop.failed
      ? /os error [23]\b|no such file/i.test(develop.failed)
        ? "This photo isn't there any more. It was moved or renamed, or its drive is unplugged."
        : `This photo can't be opened: ${plain(develop.failed)}`
      : develop.saveError
        ? `Not saved: ${develop.saveError}`
        : null,
  );
</script>

{#snippet group(title: string, defs: SliderDef[])}
  <div class="head">
    <span>{title}</span>
    {#if used(defs)}<button class="clear" onclick={() => clear(defs)} title="Put these back to nothing">Reset</button>{/if}
  </div>
  {#each defs as def (def.key)}
    <DevSlider {def} of={develop.path ?? ""} value={develop.d[def.key] ?? 0} disabled={off} oninput={(v) => develop.slide(def, v)} onhold={() => develop.hold()} onrelease={() => develop.release()} />
  {/each}
{/snippet}

<aside class="dpanel" aria-label="Develop">
  <header>
    <span class="title">Develop</span>
    <button class="x" onclick={onclose} title="Close the panel (E)" aria-label="Close the Develop panel">{@html glyphSvg("✕", 16)}</button>
  </header>

  {#if !item}
    <p class="empty">Pick a photo to develop it.</p>
  {:else if item.kind === "video"}
    <div class="empty">
      <p>This is a video. Looks and light for videos are in the Edit window.</p>
      <button class="btn" onclick={onedit}>Open it in Edit</button>
    </div>
  {:else if item.missing}
    <p class="empty">This file isn't where it was. Reconnect its drive, or right-click it to find it again.</p>
  {:else if !develop.path}
    <p class="empty">This kind of file can't be developed.</p>
  {:else}
    <div class="top">
      <button class="act auto" class:on={develop.autoOn} disabled={off || develop.thinking} aria-pressed={develop.autoOn} onclick={() => void develop.autoHere()} title={develop.autoOn ? "Auto chose the light and colour. Click to take it back" : "Let FoxCull set the light and colour (A)"}>
        {#if develop.thinking}<span class="spin"></span>Working…{:else if develop.autoOn}{@html glyphSvg("✓", 16)}Auto is on{:else}{@html glyphSvg("⚡", 16)}Auto{/if}
      </button>
      <button class="act" class:on={develop.before} disabled={off || !develop.changed} onpointerdown={hold} onpointerup={letGo} onpointercancel={letGo} title="Hold to see the photo as it came (\)">Before</button>
    </div>
    {#if trouble}<p class="note bad">{trouble}</p>{:else if develop.info?.note}<p class="note">This is the camera's own JPEG: {plain(develop.info.note)}. Blown highlights can't come back.</p>{/if}

    <div class="scroll" data-scrolls onscroll={(e) => (e.currentTarget.dataset.scrolledAt = String(performance.now()))}>
      <section class="lookbox">
        <div class="head">
          <span>Looks</span>
          {#if develop.d.look}<button class="clear" onclick={() => develop.setLook(null)} title="Take the look off">Remove</button>{/if}
        </div>
        <LookGrid looks={develop.looks} pics={develop.strip} value={develop.d.look ?? null} disabled={off} onhover={(id) => (develop.hover = id)} onpick={(id) => develop.setLook(id)} />
        <DevSlider def={AMOUNT} of={develop.path ?? ""} value={develop.d.look ? (develop.d.amount ?? 1) : 1} zero={1} origin={develop.d.look ? 0 : 1} disabled={off || !develop.d.look} format={(v) => `${Math.round(v * 100)}%`} oninput={(v) => develop.setAmount(v)} onhold={() => develop.hold()} onrelease={() => develop.release()} />
      </section>
      <section>{@render group("Light", LIGHT)}</section>
      <section>{@render group("Colour", COLOUR)}</section>
      <section>
        <!-- One line until it is used: the looks above need the room. -->
        <div class="head crop">
          <span>Crop</span>{#if develop.d.frame}<i title="This photo is turned or cropped"></i>{/if}
          <button class="tool" disabled={off} onclick={() => develop.turn(false)} title="Turn left" aria-label="Turn left">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4.5 4.5v5h5" /><path d="M5 9.2A7.5 7.5 0 1 1 4.6 14" /></svg>
          </button>
          <button class="tool" disabled={off} onclick={() => develop.turn(true)} title="Turn right" aria-label="Turn right">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M19.5 4.5v5h-5" /><path d="M19 9.2A7.5 7.5 0 1 0 19.4 14" /></svg>
          </button>
          <button class="tool wide" class:on={develop.cropping} disabled={off} aria-pressed={develop.cropping} onclick={() => develop.startCrop()} title={develop.cropping ? "Keep this crop (Enter)" : "Choose what to keep of the photo, and straighten it (Shift+C)"}>
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6.5 2.5v15h15" /><path d="M2.5 6.5h15v15" /></svg>{develop.cropping ? "Done" : "Crop"}
          </button>
        </div>
        {#if develop.cropping}
          <div class="shapes" role="group" aria-label="Shape">
            {#each RATIOS as r (r.id)}
              <button class:on={develop.shape === r.id} aria-pressed={develop.shape === r.id} onclick={() => develop.setShape(r.id)} title={r.hint}>{r.label}</button>
            {/each}
          </div>
          <DevSlider def={STRAIGHTEN} of={develop.path ?? ""} value={develop.d.frame?.angle ?? 0} disabled={off} format={(v) => `${v > 0 ? "+" : ""}${v.toFixed(1)}°`} oninput={(v) => develop.straighten(v)} onhold={() => develop.hold()} onrelease={() => develop.release()} />
          <div class="ends">
            <button class="clear" disabled={!develop.d.frame} onclick={() => develop.copy(undefined, true)} title="Copy this photo's settings together with its crop. The Copy button below leaves the crop out">Copy with crop</button>
            <button class="clear" disabled={!develop.d.frame} onclick={() => develop.uncrop()} title="Back to the whole photo, the way up it came">Whole photo</button>
          </div>
        {/if}
      </section>
      <section class="last">
        <button class="head fold" aria-expanded={detail} onclick={() => (detail = !detail)}>
          <span>Detail</span>
          {#if detailUsed && !detail}<i title="Something here is changed"></i>{/if}
          <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class:up={detail}><path d="M6 9.5l6 6 6-6" /></svg>
        </button>
        {#if detail}
          {#each DETAIL as def (def.key)}
            <DevSlider {def} of={develop.path ?? ""} value={develop.d[def.key] ?? 0} disabled={off} oninput={(v) => develop.slide(def, v)} onhold={() => develop.hold()} onrelease={() => develop.release()} />
          {/each}
        {/if}
      </section>
    </div>

    <footer>
      {#if many}
        <div class="many">
          <span class="count">{many.length} photos selected</span>
          <button onclick={() => void develop.autoMany(many)} title="Auto for every selected photo (A)">Auto for all</button>
          <button onclick={() => develop.spread(many)} title="Give all of them this photo's settings">Same as this</button>
          <button onclick={() => develop.resetMany(many)} title="Back to how they came, all of them">Reset all</button>
        </div>
      {/if}
      <div class="tools">
        <button disabled={off} onclick={() => develop.copy()} title="Copy this photo's settings ({mod}{shift}C)">Copy</button>
        <button disabled={off || !develop.clip} onclick={() => develop.paste([develop.path!])} title="Paste the copied settings ({mod}{shift}V; on all selected photos)">Paste</button>
        <button disabled={off || !develop.previous} onclick={() => develop.asPrevious([develop.path!])} title="The settings of the photo you were on before this one ({isMac ? '⌥⌘' : 'Ctrl+Alt+'}V)">As previous</button>
        <button disabled={off || !develop.changed} onclick={() => develop.reset()} title="Back to how the photo came. Undo brings it back">Reset</button>
      </div>
      <button class="btn exp" onclick={onexport} title="Save finished JPEGs ({mod}{shift}E)">{@html glyphSvg("⇩", 15)}Export {many ? `${many.length} photos` : "this photo"}…</button>
    </footer>
  {/if}
</aside>

<style>
  .dpanel {
    display: flex;
    flex-direction: column;
    flex: 0 0 auto;
    /* 300 on the laptop, 372 on the big screen: three looks to a row on both. */
    width: clamp(296px, 15.6vw, 372px);
    height: 100vh;
    min-height: 0;
    background: var(--bg-panel);
    border-left: 1px solid var(--border);
  }
  header { display: flex; align-items: center; justify-content: space-between; height: 48px; flex: 0 0 auto; padding: 0 8px 0 14px; }
  .title { font-size: var(--fs-lg); font-weight: var(--fw-semibold); }
  .x { display: grid; place-items: center; width: 28px; height: 28px; border-radius: var(--radius-xs); color: var(--text-dim); }
  .x:hover { background: var(--bg-hover); color: var(--text); }
  .empty { margin: 10px 14px; color: var(--text-dim); font-size: var(--fs-md); line-height: 1.5; }
  .empty p { margin: 0 0 12px; }

  .top { display: grid; grid-template-columns: 1fr 86px; gap: 8px; padding: 0 14px 10px; flex: 0 0 auto; }
  .act {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 34px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-elev);
    font-size: var(--fs-md);
    font-weight: var(--fw-medium);
    transition: background var(--dur-fast), border-color var(--dur-fast);
    touch-action: none;
  }
  .act:hover:not(:disabled) { background: var(--bg-hover); }
  .act:disabled { opacity: 0.42; }
  .auto:not(.on) { border-color: var(--accent); background: var(--accent); color: var(--accent-on); }
  .auto:not(.on):hover:not(:disabled) { background: var(--accent-hover); }
  .act.on { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 14%, var(--bg-elev)); color: var(--accent); }
  .auto:disabled:has(.spin) { opacity: 1; }
  .spin { width: 13px; height: 13px; border: 2px solid currentColor; border-right-color: transparent; border-radius: 50%; animation: turn 0.7s linear infinite; }
  @keyframes turn { to { transform: rotate(360deg); } }

  .note { flex: 0 0 auto; margin: 0 14px 8px; color: var(--text-faint); font-size: var(--fs-xs); line-height: 1.45; }
  .note.bad { padding: 7px 10px; border-radius: var(--radius-xs); background: color-mix(in srgb, var(--star) 13%, transparent); color: var(--text); font-size: var(--fs-sm); }

  .scroll { display: flex; flex-direction: column; flex: 1 1 0; min-height: 0; overflow-y: auto; }
  section { flex: 0 0 auto; padding: 5px 14px 6px; border-top: 1px solid var(--border-soft); }
  .lookbox { display: flex; flex-direction: column; flex: 1 1 0; min-height: 214px; }
  .lookbox :global(.looks) { flex: 1 1 0; min-height: 0; margin: 0 -14px 4px 0; padding-right: 8px; }
  .head { display: flex; align-items: center; justify-content: space-between; height: 26px; font-size: var(--fs-sm); font-weight: var(--fw-semibold); color: var(--text); }
  .clear { padding: 2px 6px; margin-right: -4px; border-radius: 5px; color: var(--text-faint); font-size: var(--fs-xs); font-weight: var(--fw-regular); }
  .clear:hover { background: var(--bg-hover); color: var(--text); }
  .crop { justify-content: flex-start; gap: 6px; height: 30px; }
  .crop span { margin-right: auto; }
  .crop:has(i) span { margin-right: 1px; }
  .crop i { width: 6px; height: 6px; margin-right: auto; border-radius: 50%; background: var(--accent); }
  .tool { display: flex; align-items: center; justify-content: center; gap: 6px; width: 30px; height: 26px; border: 1px solid var(--border-strong); border-radius: var(--radius-xs); background: var(--bg-elev); font-size: var(--fs-sm); }
  .tool.wide { width: 84px; font-weight: var(--fw-medium); }
  .tool:hover:not(:disabled) { background: var(--bg-hover); }
  .tool:disabled { opacity: 0.42; }
  .tool.on { border-color: var(--accent); background: var(--accent); color: var(--accent-on); }
  .tool svg { width: 16px; height: 16px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .shapes { display: grid; grid-template-columns: repeat(6, auto); gap: 2px; margin: 4px -4px 3px; }
  .ends { display: flex; justify-content: space-between; margin: 0 -4px 2px; }
  .ends .clear { margin: 0; }
  .ends .clear:disabled { opacity: 0.4; }
  .shapes button { padding: 4px 2px; border-radius: var(--radius-xs); color: var(--text-dim); font-size: var(--fs-xs); white-space: nowrap; }
  .shapes button:hover { background: var(--bg-hover); color: var(--text); }
  .shapes .on { background: color-mix(in srgb, var(--accent) 16%, transparent); color: var(--accent); }
  .fold { width: 100%; padding: 0; justify-content: flex-start; gap: 7px; cursor: pointer; }
  .fold i { width: 6px; height: 6px; border-radius: 50%; background: var(--accent); }
  .fold svg { margin-left: auto; color: var(--text-faint); transition: transform var(--dur-fast); }
  .fold svg.up { transform: rotate(180deg); }
  .fold:hover svg { color: var(--text); }

  footer { flex: 0 0 auto; padding: 8px 14px 12px; border-top: 1px solid var(--border); }
  .tools, .many { display: flex; gap: 2px; justify-content: space-between; }
  .tools { margin: 0 -6px 8px; }
  .tools button, .many button { padding: 5px 7px; border-radius: var(--radius-xs); color: var(--text-dim); font-size: var(--fs-sm); white-space: nowrap; }
  .tools button:hover:not(:disabled), .many button:hover { background: var(--bg-hover); color: var(--text); }
  .tools button:disabled { opacity: 0.4; }
  .many { flex-wrap: wrap; margin-bottom: 8px; padding: 7px 9px; border-radius: var(--radius-sm); background: color-mix(in srgb, var(--accent) 10%, var(--bg-elev)); }
  .many .count { flex: 1 0 100%; padding: 0 0 4px 7px; font-size: var(--fs-sm); font-weight: var(--fw-medium); }
  .many button { color: var(--accent); }
  .exp { display: flex; align-items: center; justify-content: center; gap: 6px; width: 100%; }
</style>
