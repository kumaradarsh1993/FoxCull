<script lang="ts" module>
  import { glyphSvg } from "$lib/icons";

  export type MenuItem = {
    label: string;
    icon?: string;
    /** Its shortcut, as shown on the right: "E", "Ctrl+X". A single letter also
     *  works while the menu is open. */
    keys?: string;
    danger?: boolean;
    disabled?: boolean;
    on?: boolean; // shows a tick
    /** Opens beside this row instead of doing something. */
    sub?: MenuEntry[];
    action?: () => void;
  };
  export type MenuEntry =
    | { separator: true }
    /** What the menu is about, when that isn't the one thing clicked. */
    | { header: string }
    /** The stars and colour labels in one row each. null = they differ. */
    | { stars: number | null; set: (n: number) => void }
    | { colour: string | null; set: (key: string) => void }
    | MenuItem;

  const isItem = (e: MenuEntry | undefined): e is MenuItem => !!e && "label" in e;
  /** Menus are put together from optional groups: no divider first, last, after
   *  the heading, or twice in a row. */
  function tidy(entries: MenuEntry[]): MenuEntry[] {
    const out: MenuEntry[] = [];
    for (const e of entries) {
      const last = out[out.length - 1];
      if ("separator" in e && (!last || "separator" in last || "header" in last)) continue;
      out.push(e);
    }
    while (out.length && "separator" in out[out.length - 1]) out.pop();
    return out;
  }
</script>

<script lang="ts">
  // The app's right-click menu, at the pointer. Closes on a click elsewhere,
  // Escape, resize, or when the window loses focus. The arrow keys, Enter and
  // the shortcuts it shows all work while it's open; nothing else does, so a key
  // can't act on the photos behind it.
  import { LABELS } from "$lib/types";

  let { x, y, entries, onclose }: { x: number; y: number; entries: MenuEntry[]; onclose: () => void } = $props();

  let rows = $derived(tidy(entries));
  /** The open submenu: which row, and where. */
  let sub = $state<{ row: number; rows: MenuEntry[]; x: number; y: number } | null>(null);
  /** The highlighted row, in the submenu when `inSub`. */
  let hot = $state(-1);
  let inSub = $state(false);

  let el = $state<HTMLDivElement | null>(null);
  let subEl = $state<HTMLDivElement | null>(null);
  // Null until measured, so it can't spill off the window.
  let pos = $state<{ x: number; y: number } | null>(null);
  $effect(() => {
    if (!el) return;
    void rows;
    const { offsetWidth: w, offsetHeight: h } = el;
    pos = { x: Math.max(6, Math.min(x, innerWidth - w - 6)), y: Math.max(6, Math.min(y, innerHeight - h - 6)) };
  });
  // Beside its row: right, or left when there's no room.
  $effect(() => {
    if (!subEl || !el || !sub || !pos) return;
    const { offsetWidth: w, offsetHeight: h } = subEl;
    const row = el.children[sub.row] as HTMLElement | undefined;
    const right = pos.x + el.offsetWidth - 5;
    const nx = right + w <= innerWidth - 6 ? right : Math.max(6, pos.x - w + 5);
    const ny = Math.max(6, Math.min(pos.y + (row?.offsetTop ?? 0) - 7, innerHeight - h - 6));
    if (nx !== sub.x || ny !== sub.y) sub = { ...sub, x: nx, y: ny };
  });

  // The menu holds the focus while it's open, and gives it back.
  $effect(() => {
    const before = document.activeElement as HTMLElement | null;
    el?.focus({ preventScroll: true });
    return () => before?.focus?.({ preventScroll: true });
  });

  let timer: ReturnType<typeof setTimeout> | null = null;
  function openSub(i: number) {
    const e = rows[i];
    if (isItem(e) && e.sub && sub?.row !== i) sub = { row: i, rows: tidy(e.sub), x: -9999, y: 0 };
  }
  /** Pointing at a row. A short wait lets the pointer cross other rows on its
   *  way into the submenu. */
  function over(i: number, nested: boolean) {
    hot = i;
    inSub = nested;
    if (timer) clearTimeout(timer);
    if (nested) return;
    const e = rows[i];
    timer = setTimeout(() => (isItem(e) && e.sub ? openSub(i) : (sub = null)), 140);
  }
  $effect(() => () => {
    if (timer) clearTimeout(timer);
  });

  function choose(e: MenuItem, i: number) {
    if (e.disabled) return;
    if (e.sub) return openSub(i);
    onclose();
    e.action?.();
  }
  function mark(f: () => void) {
    onclose();
    f();
  }

  function step(dir: 1 | -1) {
    const list = inSub && sub ? sub.rows : rows;
    for (let i = hot + dir, n = 0; n < list.length; i += dir, n++) {
      const k = (i + list.length) % list.length;
      const e = list[k];
      if (isItem(e) && !e.disabled) return (hot = k);
    }
  }
  function onkeydown(e: KeyboardEvent) {
    if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
    // Before the window's own shortcuts see it.
    e.preventDefault();
    e.stopImmediatePropagation();
    const list = inSub && sub ? sub.rows : rows;
    if (e.key === "Escape") return onclose();
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      if (hot < 0 && e.key === "ArrowUp") hot = list.length;
      return void step(e.key === "ArrowDown" ? 1 : -1);
    }
    const at = list[hot];
    if (e.key === "ArrowRight") {
      if (!inSub && isItem(at) && at.sub) {
        openSub(hot);
        inSub = true;
        hot = -1;
        step(1);
      }
      return;
    }
    if (e.key === "ArrowLeft") {
      if (inSub && sub) {
        hot = sub.row;
        inSub = false;
        sub = null;
      }
      return;
    }
    if ((e.key === "Enter" || e.key === " ") && isItem(at)) {
      choose(at, hot);
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const k = e.key.toLowerCase();
    for (const r of rows) {
      if ("stars" in r && k >= "1" && k <= "5") return mark(() => r.set(Number(k)));
      if ("stars" in r && k === "`") return mark(() => r.set(0));
      if ("colour" in r) {
        const l = LABELS.find((x) => x.digit === k);
        if (l) return mark(() => r.set(l.key));
      }
      if (isItem(r) && !r.disabled && r.keys?.toLowerCase() === k) return choose(r, rows.indexOf(r));
    }
  }

  /** What the pointer is on in a row of stars or colours, said in words. */
  let named = $state("");
  let star = $state(0);
</script>

<svelte:window onkeydowncapture={onkeydown} onresize={onclose} onblur={onclose} />

<!-- a click anywhere else closes the menu -->
<button
  class="cm-backdrop"
  tabindex="-1"
  aria-label="Close menu"
  onclick={onclose}
  oncontextmenu={(e) => {
    e.preventDefault();
    onclose();
  }}
></button>

{#snippet list(items: MenuEntry[], nested: boolean)}
  {#each items as e, i (i)}
    {#if "separator" in e}
      <div class="cm-sep" role="separator"></div>
    {:else if "header" in e}
      <div class="cm-head">{e.header}</div>
    {:else if "stars" in e}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="cm-marks" onpointerenter={() => over(-1, nested)} onpointerleave={() => ((star = 0), (named = ""))}>
        {#each [1, 2, 3, 4, 5] as n (n)}
          <button
            class="cm-star"
            class:lit={star ? n <= star : n <= (e.stars ?? 0)}
            role="menuitem"
            aria-label="{n} star{n === 1 ? '' : 's'}"
            onpointerenter={() => ((star = n), (named = e.stars === n ? "No stars" : `${n} star${n === 1 ? "" : "s"}`))}
            onclick={() => mark(() => e.set(e.stars === n ? 0 : n))}
          ><svg viewBox="0 0 24 24" aria-hidden="true"><path d="m12 3.6 2.6 5.4 5.9.8-4.3 4.1 1.1 5.9L12 16.9l-5.3 2.9 1.1-5.9-4.3-4.1 5.9-.8z" /></svg></button>
        {/each}
        <span>{star ? named : e.stars === null ? "Mixed" : ""}</span>
      </div>
    {:else if "colour" in e}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="cm-marks" onpointerenter={() => over(-1, nested)} onpointerleave={() => (named = "")}>
        {#each LABELS as l (l.key)}
          <button class="cm-dot" class:lit={e.colour === l.key} role="menuitem" aria-label="{l.name} label" onpointerenter={() => (named = e.colour === l.key ? `Not ${l.name.toLowerCase()}` : l.name)} onclick={() => mark(() => e.set(l.key))}><i style="background:var({l.varName})"></i></button>
        {/each}
        <span>{!star ? named : ""}</span>
      </div>
    {:else}
      <button
        class="cm-item"
        class:danger={e.danger}
        class:on={e.on}
        class:hot={hot === i && inSub === nested}
        class:open={!nested && sub?.row === i}
        disabled={e.disabled}
        role="menuitem"
        aria-haspopup={e.sub ? "menu" : undefined}
        onpointerenter={() => over(i, nested)}
        onclick={() => choose(e, i)}
      >
        <span class="cm-ic">{#if e.on && !e.icon}{@html glyphSvg("✓")}{:else if glyphSvg(e.icon)}{@html glyphSvg(e.icon)}{:else}{e.icon ?? ""}{/if}</span>
        <span class="cm-lbl">{e.label}</span>
        {#if e.on && e.icon}<span class="cm-check">{@html glyphSvg("✓", 14)}</span>{/if}
        {#if e.keys}<span class="cm-keys">{e.keys}</span>{/if}
        {#if e.sub}<svg class="cm-more" viewBox="0 0 24 24" aria-hidden="true"><path d="m9.5 6.5 5.5 5.5-5.5 5.5" /></svg>{/if}
      </button>
    {/if}
  {/each}
{/snippet}

<div class="cm" bind:this={el} style="left:{pos?.x ?? x}px; top:{pos?.y ?? y}px" role="menu" tabindex="-1">
  {@render list(rows, false)}
</div>
{#if sub}
  <div class="cm" bind:this={subEl} style="left:{sub.x}px; top:{sub.y}px" role="menu" tabindex="-1">
    {@render list(sub.rows, true)}
  </div>
{/if}

<style>
  .cm-backdrop {
    position: fixed;
    inset: 0;
    z-index: 200;
    background: transparent;
    border: none;
    padding: 0;
    cursor: default;
  }
  .cm {
    position: fixed;
    z-index: 201;
    min-width: 228px;
    max-width: 340px;
    max-height: calc(100vh - 12px);
    overflow-y: auto;
    padding: 6px;
    background: color-mix(in srgb, var(--bg-elev) 96%, transparent);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow);
    font-size: var(--fs-md);
    user-select: none;
    outline: none;
    backdrop-filter: blur(22px) saturate(1.1);
  }
  .cm-item {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 30px;
    padding: 6px 10px;
    border-radius: var(--radius-sm);
    color: var(--text);
    line-height: 1.25;
    text-align: left;
  }
  /* One highlight, wherever the pointer or the arrow keys last were. */
  .cm-item.hot, .cm-item.open { background: color-mix(in srgb, var(--accent) 14%, var(--bg-hover)); }
  .cm-item.danger.hot { background: color-mix(in srgb, var(--reject) 20%, var(--bg-hover)); }
  .cm-item:disabled { opacity: 0.4; pointer-events: none; }
  .cm-ic { display: grid; place-items: center; flex: 0 0 auto; width: 16px; height: 16px; color: var(--text-dim); text-align: center; }
  .cm-item.danger .cm-ic { color: var(--reject); }
  .cm-item.on .cm-ic { color: var(--accent); }
  .cm-lbl { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .cm-check { display: grid; color: var(--accent); }
  .cm-keys { flex: none; padding-left: 14px; color: var(--text-faint); font-size: var(--fs-sm); }
  .cm-more { flex: none; width: 14px; height: 14px; margin-right: -3px; fill: none; stroke: var(--text-faint); stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
  .cm-sep { height: 1px; margin: 5px 10px; background: var(--border-soft); }
  .cm-head { padding: 5px 10px 6px; color: var(--text-faint); font-size: var(--fs-sm); }

  .cm-marks { display: flex; align-items: center; height: 30px; padding: 0 5px; }
  .cm-marks span { flex: 1; padding: 0 6px; overflow: hidden; color: var(--text-dim); font-size: var(--fs-sm); text-align: right; white-space: nowrap; }
  .cm-star, .cm-dot { display: grid; place-items: center; width: 25px; height: 28px; }
  .cm-star svg { width: 18px; height: 18px; fill: none; stroke: var(--text-faint); stroke-width: 1.6; stroke-linejoin: round; }
  .cm-star.lit svg { fill: var(--star); stroke: var(--star); }
  .cm-dot i { width: 14px; height: 14px; border-radius: 50%; transition: transform 0.1s; }
  .cm-dot:hover i { transform: scale(1.2); }
  .cm-dot.lit i { outline: 2px solid var(--text); outline-offset: 2px; }
</style>
