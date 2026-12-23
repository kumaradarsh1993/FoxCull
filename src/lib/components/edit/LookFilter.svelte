<script lang="ts">
  // The part of a look CSS filters can't do, as an SVG filter to point at.
  // sRGB, so the maths lands in the same colour space as the export's.
  import type { EditAdjustments } from "$lib/types";
  import { splitTables, warmthMatrix } from "$lib/edit/looks";
  let { id, adj }: { id: string; adj: EditAdjustments } = $props();
  let t = $derived(splitTables(adj.splitTone));
</script>

<svg width="0" height="0" aria-hidden="true">
  <filter {id} color-interpolation-filters="sRGB" x="0" y="0" width="100%" height="100%">
    <feColorMatrix type="matrix" values={warmthMatrix(adj.warmth)} />
    <feComponentTransfer>
      <feFuncR type="table" tableValues={t.r} />
      <feFuncG type="table" tableValues={t.g} />
      <feFuncB type="table" tableValues={t.b} />
    </feComponentTransfer>
  </filter>
</svg>

<style>
  svg { position: absolute; width: 0; height: 0; pointer-events: none; }
</style>
