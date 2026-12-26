<script lang="ts">
  // The two quiet buttons beside the reject count. Photos and videos apart: a
  // video is gigabytes of something that can't be filmed again, so it never goes
  // along with the photos unseen.
  import { fmtBytes } from "$lib/activity.svelte";

  let {
    photos,
    videos,
    videoBytes,
    elsewhere,
    writable,
    filtered,
    ondelete,
  }: {
    photos: number;
    videos: number;
    videoBytes: number;
    /** Rejected clips that are listed with their video but lie in another folder. */
    elsewhere: number;
    writable: boolean;
    /** A filter hides some of what is here. */
    filtered: boolean;
    ondelete: (what: "photos" | "videos") => void;
  } = $props();

  const HOLD_MS = 850;
  let holding = $state<{ what: "photos" | "videos"; ms: number } | null>(null);
  let raf = 0;
  function start(what: "photos" | "videos") {
    const t0 = performance.now();
    const tick = () => {
      const ms = performance.now() - t0;
      if (ms >= HOLD_MS) {
        holding = null;
        ondelete(what);
        return;
      }
      holding = { what, ms };
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
  }
  function end() {
    cancelAnimationFrame(raf);
    holding = null;
  }
  const many = (n: number, one: string) => `${n.toLocaleString()} rejected ${one}${n === 1 ? "" : "s"}`;
  let also = $derived(filtered ? ", also those your filters hide" : "");
  let stay = $derived(elsewhere ? ` ${many(elsewhere, "clip")} ${elsewhere === 1 ? "is" : "are"} in FoxCull Clips: open that folder to delete ${elsewhere === 1 ? "it" : "them"}.` : "");
</script>

{#snippet button(what: "photos" | "videos", off: boolean, title: string, label: string)}
  <button class="btn sm" disabled={off} onpointerdown={() => start(what)} onpointerup={end} onpointerleave={end} onpointercancel={end} {title}>
    <span class="fill" style="width:{holding?.what === what ? (holding.ms / HOLD_MS) * 100 : 0}%"></span>
    <span class="lbl">
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13" /></svg>
      <span class="text">{label}</span>
    </span>
  </button>
{/snippet}

{@render button("photos", !writable || !photos, photos ? `Hold to delete the ${many(photos, "photo")} here${also}. Videos stay, and so do rejects in other folders.` : (videos ? "No photo is rejected here." : "Nothing rejected here.") + stay, "Delete rejected")}
{#if videos}
  {@render button("videos", !writable, `Hold to delete the ${many(videos, "video")} here${also}: ${fmtBytes(videoBytes)}.${stay}`, `Also ${many(videos, "video")} · ${fmtBytes(videoBytes)}`)}
{/if}

<style>
  .btn {
    position: relative;
    flex: none;
    margin-left: 6px;
    overflow: hidden;
    border-color: var(--border-soft);
    background: transparent;
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }
  .btn:hover:not(:disabled) { border-color: color-mix(in srgb, var(--reject) 50%, var(--border)); color: var(--reject); }
  .fill { position: absolute; inset: 0 auto 0 0; background: color-mix(in srgb, var(--reject) 30%, transparent); }
  .lbl { position: relative; display: inline-flex; align-items: center; gap: 5px; white-space: nowrap; }
  svg { width: 12px; height: 12px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
</style>
