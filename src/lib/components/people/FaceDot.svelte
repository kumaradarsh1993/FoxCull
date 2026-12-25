<script lang="ts">
  // A face, cut out of its photo. Fetched when it comes on screen.
  import { people } from "$lib/people.svelte";

  let { face, size = 24, round = true, label = "" }: { face: number | null; size?: number; round?: boolean; label?: string } = $props();

  let el = $state<HTMLElement | null>(null);
  let near = $state(false);
  $effect(() => {
    if (!el || near) return;
    const io = new IntersectionObserver((es) => es.some((e) => e.isIntersecting) && (near = true), { rootMargin: "120px" });
    io.observe(el);
    return () => io.disconnect();
  });
  $effect(() => {
    if (near) people.want(face);
  });
  let src = $derived(people.picture(face));
</script>

<span class="dot" class:round bind:this={el} style="--s:{size}px" title={label || undefined}>
  {#if src}
    <img {src} alt={label} draggable="false" />
  {:else}
    <svg viewBox="0 0 24 24" class:none={src === null} aria-hidden="true"><circle cx="12" cy="9.5" r="3.8" /><path d="M4.8 20c.9-3.7 3.7-5.6 7.2-5.6s6.3 1.9 7.2 5.6" /></svg>
  {/if}
</span>

<style>
  .dot {
    flex: none; width: var(--s); height: var(--s); display: inline-flex; align-items: center; justify-content: center;
    overflow: hidden; border-radius: var(--radius-sm); background: var(--bg-elev); color: var(--text-faint);
  }
  .round { border-radius: 50%; }
  img { width: 100%; height: 100%; object-fit: cover; display: block; }
  svg { width: 72%; height: 72%; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; opacity: 0.45; }
  svg.none { opacity: 0.8; }
</style>
