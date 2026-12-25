<script lang="ts">
  // Filters → where the files came from: the cameras in the open folder, most
  // used first, and the copies from Google Photos.
  import { onMount } from "svelte";
  import { glyphSvg } from "$lib/icons";
  import { NO_CAMERA } from "$lib/camera-names";
  import { origins, type GoogleFilter } from "$lib/origins.svelte";

  let { onrename }: { onrename: (camera: string) => void } = $props();

  onMount(() => origins.now());

  const GOOGLE: [GoogleFilter, string, string][] = [
    ["all", "All", "Google copies and everything else"],
    ["only", "Only", "Only files that came from Google Photos"],
    ["hide", "Hide", "Everything except files that came from Google Photos"],
  ];
</script>

{#if origins.list.length || origins.reading}
  <div class="fm-row col">
    <span class="fm-lbl">Camera</span>
    <div class="fm-tags" role="group" aria-label="Camera">
      {#each origins.list as c (c.name)}
        {@const on = origins.cameras.has(c.name)}
        {@const own = origins.ownName(c.name)}
        <div class="camRow">
          <button class="tagrow" class:on aria-pressed={on} onclick={() => origins.toggleCamera(c.name)} title={own ? `${c.name} (${own})` : c.name}>
            <span class="tick" aria-hidden="true">{#if on}{@html glyphSvg("✓", 13)}{/if}</span>
            <span class="nm">{c.name}{#if own}<small>{own}</small>{/if}</span>
            <span class="cnt">{c.count.toLocaleString()}</span>
          </button>
          {#if c.name !== NO_CAMERA}
            <button class="ico xs" title="Give this camera your own name" aria-label={`Rename ${c.name}`} onclick={() => onrename(c.name)}>{@html glyphSvg("✎", 14)}</button>
          {/if}
        </div>
      {/each}
    </div>
    {#if origins.reading}
      <span class="note">Reading cameras: {(origins.reading.total - origins.reading.done).toLocaleString()} files to go</span>
    {/if}
  </div>
{/if}

{#if origins.googleCount || origins.google !== "all"}
  <div class="fm-row col">
    <span class="fm-lbl">Google copies <span class="cnt">{origins.googleCount.toLocaleString()}</span></span>
    <div class="seg">
      {#each GOOGLE as [val, lbl, tip] (val)}
        <button class="chip" class:on={origins.google === val} aria-pressed={origins.google === val} title={tip} onclick={() => (origins.google = val)}>{lbl}</button>
      {/each}
    </div>
    <button
      class="tagrow"
      class:on={origins.google === "safe"}
      aria-pressed={origins.google === "safe"}
      disabled={!origins.safeCount && origins.google !== "safe"}
      title="The same shot is among the open files, at least as big. These are the safest to delete"
      onclick={() => (origins.google = origins.google === "safe" ? "all" : "safe")}
    >
      <span class="nm">Only those with their original here</span><span class="cnt">{origins.safeCount.toLocaleString()}</span>
    </button>
  </div>
{/if}

<style>
  /* The menu's rows as the page draws them (Tag and Event use the same). */
  .fm-row { display: flex; flex-direction: column; align-items: stretch; gap: 5px; }
  .fm-lbl { font-size: var(--fs-sm); color: var(--text-dim); display: flex; gap: 6px; }
  .fm-tags { display: flex; flex-direction: column; gap: 2px; max-height: 224px; overflow-y: auto; }
  .camRow { display: flex; align-items: center; gap: 2px; }
  .tagrow {
    display: flex; align-items: center; gap: 8px; width: 100%; min-width: 0; text-align: left;
    padding: 6px 9px; border-radius: var(--radius-sm); font-size: var(--fs-md); color: var(--text);
  }
  .tagrow:hover:not(:disabled) { background: var(--bg-hover); }
  .tagrow:disabled { color: var(--text-faint); }
  .tagrow.on { background: color-mix(in srgb, var(--accent) 16%, transparent); }
  .tick { flex: 0 0 14px; display: inline-flex; color: var(--accent); }
  .nm { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .nm small { margin-left: 6px; font-size: var(--fs-xs); color: var(--text-faint); }
  .cnt { color: var(--text-faint); font-variant-numeric: tabular-nums; }
  .ico.xs { flex: none; width: 26px; height: 26px; display: inline-flex; align-items: center; justify-content: center; border-radius: var(--radius-sm); color: var(--text-faint); }
  .ico.xs:hover { background: var(--bg-hover); color: var(--text); }
  .seg {
    display: grid; grid-template-columns: repeat(3, 1fr); gap: 2px; padding: 2px;
    border: 1px solid var(--border-soft); border-radius: 9px;
    background: color-mix(in srgb, var(--bg) 75%, transparent);
  }
  .chip { padding: 4px 9px; border-radius: var(--radius-sm); font-size: var(--fs-sm); color: var(--text-dim); }
  .chip:hover { color: var(--text); }
  .chip.on { background: var(--bg-elev); color: var(--text); box-shadow: 0 1px 2px rgba(0, 0, 0, 0.22), 0 0 0 1px var(--border-soft); }
  .note { font-size: var(--fs-xs); color: var(--text-faint); }
</style>
