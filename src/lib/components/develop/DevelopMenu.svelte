<script lang="ts">
  // Develop for everything selected, from the grid: Auto, a look, paste, reset. The
  // thumbnails are the active photo; what's chosen goes on all of them at once, and
  // one undo takes it back.
  import { develop, tidy, type SliderDef } from "$lib/develop-session.svelte";
  import { api } from "$lib/api";
  import { display } from "$lib/display.svelte";
  import { glyphSvg } from "$lib/icons";
  import type { DevelopPicture, MediaItem } from "$lib/types";
  import DevSlider from "./DevSlider.svelte";
  import LookGrid from "./LookGrid.svelte";

  let { photos, example, onopen, onexport, onclose }: {
    photos: MediaItem[];
    /** The photo the thumbnails show. */
    example: MediaItem;
    onopen: () => void;
    onexport: () => void;
    onclose: () => void;
  } = $props();

  let paths = $derived(photos.map((p) => p.path));
  /** The look all of them have, if it is one and the same. */
  let look = $derived.by(() => {
    const first = develop.saved.get(paths[0])?.look ?? null;
    return first && paths.every((p) => develop.saved.get(p)?.look === first) ? first : null;
  });
  let amount = $state(1);
  let some = $derived(paths.some((p) => develop.saved.has(p)));
  let pics = $state.raw<DevelopPicture[]>([]);
  $effect(() => {
    const p = example.path;
    const { look: _l, amount: _a, auto: _o, ...rest } = tidy(develop.saved.get(p)) ?? {};
    let gone = false;
    void api.lookStrip(p, Math.round(150 * display.dpr), rest, "menu").then((r) => gone || (pics = r)).catch(() => {});
    return () => (gone = true);
  });
  const AMOUNT: SliderDef = { key: "exposure", label: "Strength", min: 0, max: 1, step: 0.01, hint: "How much of the look" };
  /** The strength goes to the photos it was set for, also when others are selected
   *  before it is saved. */
  type Due = { paths: string[]; look: string | null };
  const strength = (due: Due | null, a: number) => due?.look && develop.look(due.paths, due.look, a);
  let held: Due | null = null;
  let settle: ReturnType<typeof setTimeout> | undefined;
</script>

<div class="dmenu" role="dialog" aria-label="Develop the selected photos">
  <div class="top">
    <strong>{photos.length === 1 ? "Develop 1 photo" : `Develop ${photos.length.toLocaleString()} photos`}</strong>
    <button class="open" onclick={onopen} title="One by one, with every slider (E)">One by one</button>
  </div>
  <button class="btn accent auto" onclick={() => { void develop.autoMany(paths); onclose(); }} title="Set the light and colour of each photo by itself (A)">{@html glyphSvg("⚡", 16)}Auto{photos.length > 1 ? " for each" : ""}</button>
  <LookGrid
    looks={develop.looks}
    {pics}
    value={look}
    onpick={(id) => {
      amount = 1;
      develop.look(paths, id === look ? null : id);
    }}
  />
  <DevSlider
    def={AMOUNT}
    of={paths.join("\n")}
    value={look ? amount : 1}
    zero={1}
    origin={look ? 0 : 1}
    disabled={!look}
    format={(v) => `${Math.round(v * 100)}%`}
    oninput={(v) => {
      const a = Math.min(1, Math.max(0, v));
      amount = a;
      clearTimeout(settle);
      const due = { paths, look };
      if (!held) settle = setTimeout(() => strength(due, a), 350);
    }}
    onhold={() => (held = { paths, look })}
    onrelease={() => { const due = held; held = null; strength(due, amount); }}
  />
  <div class="tools">
    <button disabled={!develop.saved.has(example.path)} onclick={() => develop.copy(example.path)}>Copy</button>
    <button disabled={!develop.clip} onclick={() => develop.paste(paths)}>Paste</button>
    <button disabled={!some} onclick={() => develop.resetMany(paths)}>Reset</button>
    <button onclick={onexport}>Export…</button>
  </div>
</div>

<style>
  .dmenu { display: flex; flex-direction: column; gap: 9px; width: 332px; padding: 13px 14px 9px; }
  .top { display: flex; align-items: center; justify-content: space-between; font-size: var(--fs-md); }
  .top strong { font-weight: var(--fw-semibold); }
  .open { padding: 3px 8px; margin-right: -6px; border-radius: var(--radius-xs); color: var(--accent); font-size: var(--fs-sm); }
  .open:hover, .tools button:hover:not(:disabled) { background: var(--bg-hover); }
  .auto { display: flex; align-items: center; justify-content: center; gap: 6px; width: 100%; }
  .dmenu :global(.looks) { height: min(352px, 48vh); margin-right: -14px; padding-right: 8px; }
  .tools { display: flex; justify-content: space-between; margin: 0 -6px; padding-top: 7px; border-top: 1px solid var(--border-soft); }
  .tools button { padding: 5px 9px; border-radius: var(--radius-xs); color: var(--text-dim); font-size: var(--fs-sm); }
  .tools button:disabled { opacity: 0.4; }
</style>
