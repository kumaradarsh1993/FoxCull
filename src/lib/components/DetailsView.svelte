<script lang="ts">
  import { untrack } from "svelte";
  import { api } from "$lib/api";
  import { origins } from "$lib/origins.svelte";
  import { glyphSvg } from "$lib/icons";
  import Thumb from "./Thumb.svelte";
  import { LABELS, LABEL_VAR, type MediaItem, type MediaProbe } from "$lib/types";

  let {
    items,
    activeIndex = 0,
    isChosen,
    stackOf,
    onrowclick,
    onrowdblclick,
    onrowcontext,
    onrowdragstart,
    onrowdragend,
  }: {
    items: MediaItem[];
    activeIndex?: number;
    isChosen: (item: MediaItem) => boolean;
    /** For a folded stack, how many files it holds and what they are. */
    stackOf: (item: MediaItem) => { n: number; title: string } | null;
    onrowclick: (e: MouseEvent, i: number) => void;
    onrowdblclick: (i: number) => void;
    /** Right-click a row → the same media context menu as grid/filmstrip. */
    onrowcontext?: (e: MouseEvent, item: MediaItem, i: number) => void;
    onrowdragstart?: (e: DragEvent, item: MediaItem, i: number) => void;
    onrowdragend?: () => void;
  } = $props();

  type ColId =
    | "thumb"
    | "name"
    | "marks"
    | "kind"
    | "resolution"
    | "fps"
    | "duration"
    | "codec"
    | "camera"
    | "size"
    | "date"
    | "folder"
    | "tags";

  type Col = { id: ColId; label: string; width: number; min: number; optional?: boolean; align?: "right" };

  const COLUMNS: Col[] = [
    { id: "thumb", label: "", width: 54, min: 46 },
    { id: "name", label: "Name", width: 240, min: 150 },
    { id: "marks", label: "Marks", width: 140, min: 90, optional: true },
    { id: "kind", label: "Type", width: 82, min: 64 },
    { id: "resolution", label: "Resolution", width: 150, min: 92, optional: true },
    { id: "fps", label: "FPS", width: 70, min: 54, optional: true },
    { id: "duration", label: "Duration", width: 86, min: 66, optional: true },
    { id: "codec", label: "Codec", width: 92, min: 68, optional: true },
    { id: "camera", label: "Camera", width: 140, min: 90, optional: true },
    { id: "size", label: "Size", width: 92, min: 72, align: "right" },
    { id: "date", label: "Date", width: 178, min: 118 },
    { id: "folder", label: "Folder", width: 170, min: 100, optional: true },
    { id: "tags", label: "Tags", width: 170, min: 90, optional: true },
  ];
  // FPS and Codec are a click away under Columns; by default the table fits a
  // laptop window with the name first and widest (audit L10).
  const DEFAULT_COLS: ColId[] = ["thumb", "name", "marks", "kind", "resolution", "duration", "camera", "size", "date"];

  // A small window or a wide sidebar: without these two the date fits.
  const NARROW_COLS = DEFAULT_COLS.filter((c) => c !== "camera" && c !== "resolution");
  // On a big monitor the same table has ~700 px to spare: show the rest too,
  // rather than one very long name column.
  const WIDE_COLS: ColId[] = ["thumb", "name", "marks", "kind", "resolution", "fps", "duration", "codec", "camera", "size", "date", "folder", "tags"];

  // Which columns, and how wide, survive leaving the view and restarting. They
  // were component state only, so every trip into Focus and back reset them.
  const COLS_KEY = "foxcull-details-columns-v1";
  type SavedCols = { shown: ColId[] | null; widths: Partial<Record<ColId, number>> };
  function loadCols(): SavedCols {
    try {
      const v = JSON.parse(localStorage.getItem(COLS_KEY) ?? "null") as SavedCols | null;
      const ids = new Set(COLUMNS.map((c) => c.id));
      const list = v?.shown?.filter((c) => ids.has(c)) ?? null;
      return { shown: list?.length ? list : null, widths: v?.widths ?? {} };
    } catch {
      return { shown: null, widths: {} };
    }
  }
  const saved = loadCols();
  function saveCols() {
    try {
      localStorage.setItem(COLS_KEY, JSON.stringify(saved));
    } catch {
      /* storage blocked: the choice lasts until the view closes */
    }
  }

  const ROW = 52;
  const OVERSCAN = 8;
  const KB = 1024;

  let viewport = $state<HTMLDivElement | null>(null);
  let scrollTop = $state(0);
  let vpHeight = $state(0);
  let widths = $state<Record<ColId, number>>(
    Object.fromEntries(COLUMNS.map((c) => [c.id, Math.max(c.min, saved.widths[c.id] ?? c.width)])) as Record<ColId, number>,
  );
  let vpWidth = $state(0);
  /** The owner's own choice of columns; until they make one, the room decides. */
  let chosen = $state<ColId[] | null>(saved.shown);
  let shown = $derived(new Set<ColId>(chosen ?? (vpWidth >= 1700 ? WIDE_COLS : vpWidth && vpWidth < 1200 ? NARROW_COLS : DEFAULT_COLS)));
  let columnsOpen = $state(false);
  let probes = $state<Record<string, MediaProbe>>({});
  const probing = new Set<string>();

  let visibleColumns = $derived(COLUMNS.filter((c) => shown.has(c.id)));
  // The name column takes whatever room is left, so file names show in full
  // on a wide window instead of every column keeping its fixed width.
  let gridTemplate = $derived(
    visibleColumns.map((c) => (c.id === "name" ? `minmax(${widths[c.id] ?? c.width}px, 1fr)` : `${widths[c.id] ?? c.width}px`)).join(" "),
  );
  let tableWidth = $derived(visibleColumns.reduce((sum, c) => sum + (widths[c.id] ?? c.width), 0));
  let total = $derived(items.length * ROW);
  let first = $derived(Math.max(0, Math.floor(scrollTop / ROW) - OVERSCAN));
  let last = $derived(Math.min(items.length - 1, Math.ceil((scrollTop + vpHeight) / ROW) + OVERSCAN));

  type VRow = { item: MediaItem; index: number; y: number };
  let visible = $derived.by(() => {
    const out: VRow[] = [];
    for (let i = first; i <= last; i++) {
      if (i < 0 || i >= items.length) continue;
      out.push({ item: items[i], index: i, y: i * ROW });
    }
    return out;
  });

  // ── Row recycling ──────────────────────────────────────────────────────────
  // Same technique as PhotoGrid: a grow-only slot pool, row `index` rendered in
  // slot `index % poolSize`, keyed by slot so scrolling repoints existing rows
  // (and their Thumb) in place instead of destroying/recreating them. Rows are
  // positioned with `top` (not a CSS transform, which promoted a compositor layer
  // per row).
  let poolSize = $state(0);
  $effect(() => {
    const inView = vpHeight > 0 ? Math.ceil(vpHeight / ROW) : 0;
    const need = inView + OVERSCAN * 2 + 2;
    if (need > untrack(() => poolSize)) poolSize = need;
  });
  let slotRow = $derived.by(() => {
    const map: (VRow | null)[] = new Array(poolSize).fill(null);
    if (poolSize <= 0) return map;
    for (const v of visible) map[v.index % poolSize] = v;
    return map;
  });

  $effect(() => {
    const el = viewport;
    if (!el) return;
    const measure = () => {
      vpHeight = el.clientHeight;
      vpWidth = el.clientWidth;
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  });

  $effect(() => {
    for (const v of visible) {
      if (v.item.kind === "video") ensureProbe(v.item.path);
    }
  });

  $effect(() => {
    const el = viewport;
    const i = activeIndex;
    if (!el || !vpHeight) return;
    const y = i * ROW;
    if (y < el.scrollTop) el.scrollTop = y;
    else if (y + ROW > el.scrollTop + vpHeight) el.scrollTop = y + ROW - vpHeight;
  });

  function ensureProbe(path: string) {
    if (probes[path] || probing.has(path)) return;
    probing.add(path);
    api.probeMediaInfo(path)
      .then((p) => (probes = { ...probes, [path]: p }))
      .catch(() => {})
      .finally(() => probing.delete(path));
  }

  function toggleColumn(id: ColId) {
    const next = new Set(shown);
    if (next.has(id)) {
      if (next.size <= 3) return;
      next.delete(id);
    } else {
      next.add(id);
    }
    chosen = COLUMNS.filter((c) => next.has(c.id)).map((c) => c.id);
    saved.shown = chosen;
    saveCols();
  }

  function startResize(e: PointerEvent, col: Col) {
    e.preventDefault();
    e.stopPropagation();
    const startX = e.clientX;
    const startW = widths[col.id] ?? col.width;
    const move = (ev: PointerEvent) => {
      widths = { ...widths, [col.id]: Math.max(col.min, startW + ev.clientX - startX) };
    };
    const up = () => {
      saved.widths = { ...saved.widths, [col.id]: widths[col.id] };
      saveCols();
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }

  function parentName(p: string) {
    return p.replace(/[\\/][^\\/]*$/, "").split(/[\\/]/).filter(Boolean).pop() ?? "";
  }

  function fmtSize(n: number): string {
    if (!n) return "-";
    if (n < KB) return `${n} B`;
    if (n < KB * KB) return `${(n / KB).toFixed(0)} KB`;
    if (n < KB * KB * KB) return `${(n / (KB * KB)).toFixed(1)} MB`;
    return `${(n / (KB * KB * KB)).toFixed(2)} GB`;
  }

  function fmtDate(epochSecs: number): string {
    if (!epochSecs) return "-";
    return new Date(epochSecs * 1000).toLocaleString(undefined, {
      year: "numeric",
      month: "short",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
    });
  }

  function fmtTime(s: number): string {
    if (!Number.isFinite(s) || s <= 0) return "-";
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const sec = Math.floor(s % 60);
    return h ? `${h}:${m.toString().padStart(2, "0")}:${sec.toString().padStart(2, "0")}` : `${m}:${sec.toString().padStart(2, "0")}`;
  }

  function fmtResolution(p: MediaProbe | undefined): string {
    if (!p?.width || !p?.height) return "-";
    const max = Math.max(p.width, p.height);
    const label = max >= 3800 ? "4K" : max >= 2500 ? "2.7K" : max >= 1900 ? "Full HD" : max >= 1200 ? "HD" : "Other";
    return `${label} (${p.width}x${p.height})`;
  }

  const labelColor = (k: string) => LABEL_VAR[k] ?? "--text-faint";

  function value(item: MediaItem, id: ColId) {
    const p = probes[item.path];
    if (id === "name") return item.name;
    if (id === "kind") return item.kind === "image" ? item.ext.toUpperCase() : item.kind.toUpperCase();
    if (id === "resolution") return item.kind === "video" ? fmtResolution(p) : "-";
    if (id === "fps") return p?.fps ? `${Math.round(p.fps)}` : "-";
    if (id === "duration") return item.kind === "video" ? fmtTime(p?.duration ?? 0) : "-";
    if (id === "codec") return p?.codec?.toUpperCase() ?? "-";
    if (id === "camera") return origins.camera(item.path) || "-";
    if (id === "size") return fmtSize(item.size);
    if (id === "date") return fmtDate(item.mtime);
    if (id === "folder") return parentName(item.path);
    if (id === "tags") return item.tags.join(", ") || "-";
    return "";
  }
</script>

<svelte:window
  onpointerdown={(e) => {
    // Light-dismiss for the Columns menu: any press outside the toolbar closes it.
    if (columnsOpen && !(e.target as HTMLElement | null)?.closest(".details .toolbar")) columnsOpen = false;
  }}
/>

<div class="details">
  <div class="toolbar">
    <span>{items.length} items</span>
    <button class="colsBtn" class:on={columnsOpen} onclick={() => (columnsOpen = !columnsOpen)}>Columns</button>
    {#if columnsOpen}
      <div class="colsMenu">
        {#each COLUMNS.filter((c) => c.id !== "thumb") as col}
          <label><input type="checkbox" checked={shown.has(col.id)} onchange={() => toggleColumn(col.id)} /> {col.label}</label>
        {/each}
      </div>
    {/if}
  </div>
  <div class="head" style="grid-template-columns:{gridTemplate}; min-width:{tableWidth}px">
    {#each visibleColumns as col}
      <span class:ar={col.align === "right"}>
        {col.label}
        {#if col.id !== "thumb"}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <i class="resizer" onpointerdown={(e) => startResize(e, col)}></i>
        {/if}
      </span>
    {/each}
  </div>
  <div
    class="vp"
    bind:this={viewport}
    onscroll={() => {
      if (viewport) scrollTop = viewport.scrollTop;
    }}
  >
    <div class="canvas" style="height:{total}px; min-width:{tableWidth}px">
      {#each slotRow as r, s (s)}
        {#if r}
          <button
            class="row"
            class:active={r.index === activeIndex}
            class:selected={isChosen(r.item)}
            class:reject={r.item.flag === "reject"}
            style="top:{r.y}px; grid-template-columns:{gridTemplate}"
            onclick={(e) => onrowclick(e, r.index)}
            ondblclick={() => onrowdblclick(r.index)}
            oncontextmenu={(e) => onrowcontext?.(e, r.item, r.index)}
            draggable={!!onrowdragstart}
            ondragstart={(e) => onrowdragstart?.(e, r.item, r.index)}
            ondragend={() => onrowdragend?.()}
            title={r.item.path}
          >
            {#each visibleColumns as col}
              {#if col.id === "thumb"}
                <span class="c-thumb"><Thumb item={r.item} size={320} /></span>
              {:else if col.id === "marks"}
                <span class="c-marks">
                  {#if r.item.rating > 0}<span class="stars">{"★".repeat(r.item.rating)}</span>{/if}
                  {#if r.item.label}<span class="dot" style="background:var({labelColor(r.item.label)})"></span>{/if}
                  {#if r.item.flag === "pick"}<span class="fl pick">Pick</span>{/if}
                  {#if r.item.flag === "reject"}<span class="fl rej">Reject</span>{/if}
                </span>
              {:else}
                {@const pile = col.id === "name" ? stackOf(r.item) : null}
                <span class="txt" class:ar={col.align === "right"}>{value(r.item, col.id)}{#if pile}<span class="pile" title={pile.title}>{@html glyphSvg("⧈", 12)}{pile.n}</span>{/if}</span>
              {/if}
            {/each}
          </button>
        {/if}
      {/each}
    </div>
  </div>
</div>

<style>
  .details { width: 100%; height: 100%; display: flex; flex-direction: column; background: var(--viewport-bg); overflow: hidden; }
  .toolbar { position: relative; flex: 0 0 38px; display: flex; align-items: center; justify-content: flex-end; gap: 8px; padding: 5px 11px; border-bottom: 1px solid var(--border-soft); background: color-mix(in srgb, var(--bg-panel) 92%, transparent); color: var(--text-faint); font-size: var(--fs-sm); }
  .colsBtn { min-height: 28px; padding: 4px 10px; border: 1px solid var(--border-soft); border-radius: var(--radius-sm); background: var(--bg-elev); color: var(--text-dim); }
  .colsBtn.on { color: var(--accent); border-color: var(--accent); }
  .colsMenu { position: absolute; z-index: 50; top: 34px; right: 10px; width: 220px; max-height: 340px; overflow: auto; padding: 10px; display: grid; gap: 8px; border: 1px solid var(--border-strong); border-radius: var(--radius-lg); background: color-mix(in srgb, var(--bg-elev) 95%, transparent); box-shadow: var(--shadow); backdrop-filter: blur(20px); }
  .colsMenu label { display: flex; align-items: center; gap: 7px; color: var(--text-dim); }
  .head,
  .row { display: grid; align-items: center; gap: 0; padding: 0 10px; }
  .head { flex: 0 0 34px; overflow: hidden; border-bottom: 1px solid var(--border-soft); background: color-mix(in srgb, var(--bg-panel) 94%, transparent); color: var(--text-faint); font-size: var(--fs-xs); font-weight: var(--fw-semibold); text-transform: none; letter-spacing: 0.01em; }
  .head > span { position: relative; height: 100%; display: flex; align-items: center; padding-right: 10px; min-width: 0; }
  .resizer { position: absolute; top: 5px; right: 0; width: 7px; height: 22px; cursor: col-resize; border-right: 1px solid color-mix(in srgb, var(--border) 80%, transparent); }
  .resizer:hover { border-color: var(--accent); }
  .vp { flex: 1; overflow: auto; }
  .canvas { position: relative; width: 100%; }
  .row { position: absolute; top: 0; left: 0; min-width: 100%; height: 52px; text-align: left; border-bottom: 1px solid var(--border-soft); color: var(--text); background: transparent; transition: background 90ms ease; }
  .row:hover { background: color-mix(in srgb, var(--bg-hover) 72%, transparent); }
  .pile { display: inline-flex; align-items: center; gap: 3px; margin-left: 8px; padding: 0 6px; border: 1px solid var(--border); border-radius: var(--radius-xs); color: var(--text-dim); font-size: var(--fs-xs); line-height: 16px; vertical-align: middle; }
  .row.selected { background: color-mix(in srgb, var(--accent) 12%, transparent); }
  .row.active { background: color-mix(in srgb, var(--accent) 22%, transparent); box-shadow: inset 2px 0 0 var(--accent); }
  .row.reject { opacity: 0.5; }
  .c-thumb { width: 42px; height: 42px; display: flex; align-items: center; justify-content: center; overflow: hidden; border-radius: var(--radius-sm); background: #07080a; box-shadow: 0 2px 6px rgba(0,0,0,.28); }
  .txt { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding-right: 10px; color: var(--text-dim); font-size: var(--fs-md); }
  .row .txt:nth-child(2) { color: var(--text); font-weight: var(--fw-semibold); }
  .ar { justify-content: flex-end; text-align: right; }
  .head > span.ar, .row > .ar { padding-right: 18px; }
  .c-marks { display: flex; align-items: center; gap: 5px; overflow: hidden; }
  .stars { color: var(--star); font-size: var(--fs-sm); }
  .dot { width: 11px; height: 11px; border-radius: var(--radius-xs); }
  .fl { font-weight: var(--fw-semibold); font-size: var(--fs-sm); }
  .fl.pick { color: var(--pick); }
  .fl.rej { color: var(--reject); }
</style>
