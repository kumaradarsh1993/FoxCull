<script lang="ts">
  // The looks as thumbnails of the photo itself, group by group. Resting on one
  // shows it on the photo; a click keeps it, a second click takes it off.
  import type { DevelopPicture, LookInfo } from "$lib/types";

  let {
    looks,
    pics,
    value,
    disabled = false,
    onhover = () => {},
    onpick,
  }: {
    looks: LookInfo[];
    /** One per look, in the same order; empty while they're being made. */
    pics: DevelopPicture[];
    value: string | null;
    disabled?: boolean;
    onhover?: (id: string | null) => void;
    onpick: (id: string) => void;
  } = $props();

  let box = $state<HTMLDivElement | null>(null);
  let groups = $derived.by(() => {
    const out: { name: string; looks: { info: LookInfo; i: number }[] }[] = [];
    looks.forEach((info, i) => {
      if (out.at(-1)?.name !== info.group) out.push({ name: info.group, looks: [] });
      out.at(-1)!.looks.push({ info, i });
    });
    return out;
  });

  function paint(el: HTMLCanvasElement, pic: DevelopPicture | undefined) {
    const draw = (p: DevelopPicture | undefined) => {
      if (!p) return; // the last photo's picture stays until this one's is there
      if (el.width !== p.width || el.height !== p.height) {
        el.width = p.width;
        el.height = p.height;
      }
      el.getContext("2d")!.putImageData(new ImageData(p.data, p.width, p.height), 0, 0);
      el.dataset.ready = "";
    };
    draw(pic);
    return { update: draw };
  }

  // Resting, not passing: running over the grid on the way elsewhere shouldn't
  // flash six looks across the photo.
  let timer: ReturnType<typeof setTimeout> | undefined;
  let hovering = false;
  function enter(id: string) {
    if (disabled) return;
    clearTimeout(timer);
    timer = setTimeout(() => { hovering = true; onhover(id); }, hovering ? 0 : 90);
  }
  function leave() {
    clearTimeout(timer);
    timer = setTimeout(() => { hovering = false; onhover(null); }, 40);
  }
  $effect(() => () => clearTimeout(timer));

  // The chosen look is in view when another photo comes up.
  $effect(() => {
    const id = value;
    if (!id || !box) return;
    const el = box.querySelector<HTMLElement>(`[data-look="${id}"]`);
    if (!el) return;
    const [a, b] = [el.offsetTop, el.offsetTop + el.offsetHeight];
    if (a < box.scrollTop) box.scrollTop = a - 24;
    else if (b > box.scrollTop + box.clientHeight) box.scrollTop = b - box.clientHeight + 6;
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="looks" class:disabled bind:this={box} onpointerleave={leave}>
  {#each groups as g (g.name)}
    <div class="group">{g.name}</div>
    <div class="cells">
      {#each g.looks as l (l.info.id)}
        <button
          class="look"
          class:on={value === l.info.id}
          data-look={l.info.id}
          {disabled}
          aria-pressed={value === l.info.id}
          title={value === l.info.id ? "Click to take it off" : l.info.note}
          onpointerenter={() => enter(l.info.id)}
          onpointerdown={(e) => e.preventDefault()}
          onclick={() => onpick(l.info.id)}
        >
          <span class="pic"><canvas use:paint={pics[l.i]}></canvas></span>
          <span class="nm">{l.info.name}</span>
        </button>
      {/each}
    </div>
  {/each}
</div>

<style>
  .looks { position: relative; overflow-y: auto; overscroll-behavior: contain; }
  .group { padding: 7px 0 4px; font-size: var(--fs-xs); color: var(--text-faint); }
  .group:first-child { padding-top: 0; }
  .cells { display: grid; grid-template-columns: repeat(3, 1fr); gap: 4px 8px; }
  .look { display: flex; flex-direction: column; gap: 3px; min-width: 0; padding: 0; border: 0; background: none; color: var(--text-dim); text-align: center; cursor: pointer; }
  .pic { position: relative; display: block; aspect-ratio: 3 / 2; border-radius: var(--radius-xs); overflow: hidden; background: var(--bg-elev); }
  canvas { display: block; width: 100%; height: 100%; object-fit: cover; opacity: 0; transition: opacity var(--dur-fast); }
  canvas:global([data-ready]) { opacity: 1; }
  /* The ring is drawn over the picture, so choosing one moves nothing. */
  .pic::after { content: ""; position: absolute; inset: 0; border-radius: inherit; box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--text) 10%, transparent); transition: box-shadow var(--dur-fast); }
  .look:hover:not(:disabled) .pic::after { box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--text) 70%, transparent); }
  .look.on .pic::after { box-shadow: inset 0 0 0 2px var(--accent), inset 0 0 0 3px var(--bg-panel); }
  .nm { overflow: hidden; padding-bottom: 2px; font-size: var(--fs-xs); line-height: 15px; text-overflow: ellipsis; white-space: nowrap; }
  .look:hover:not(:disabled) .nm { color: var(--text); }
  .look.on .nm { color: var(--accent); font-weight: var(--fw-semibold); }
  .look:focus-visible { outline: none; }
  .look:focus-visible .pic { outline: 2px solid var(--accent); outline-offset: 2px; }
  .disabled { opacity: 0.45; }
</style>
