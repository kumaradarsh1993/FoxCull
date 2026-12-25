<script lang="ts">
  // Every film FoxCull keeps, newest first. What the Edit window shows when no
  // film is open.
  import { tick } from "svelte";
  import { ago, films as store, runtime, type FilmHead } from "$lib/edit/films";
  import { MOD } from "$lib/platform";
  import type { ExportNow } from "$lib/types";
  import ContextMenu, { type MenuEntry } from "../ContextMenu.svelte";
  import ExportBar from "./ExportBar.svelte";

  let {
    films,
    exports,
    onstopexport,
    onopen,
    onnew,
    onrename,
    onduplicate,
    onearlier,
    ondelete,
    onlibrary,
    onpaste,
  }: {
    films: FilmHead[];
    exports: ExportNow[];
    onstopexport: (id: number) => void;
    onopen: (id: string) => void;
    onnew: () => void;
    onrename: (id: string, name: string) => void;
    onduplicate: (f: FilmHead) => void;
    /** Bring back the version kept from before, as a film of its own. */
    onearlier: (f: FilmHead, raw: unknown, when: string) => void;
    ondelete: (f: FilmHead) => void;
    onlibrary: () => void;
    onpaste: () => void;
  } = $props();

  let menu = $state<{ x: number; y: number; entries: MenuEntry[] } | null>(null);
  let naming = $state<{ id: string; name: string } | null>(null);
  function named(keep: boolean) {
    const n = naming;
    naming = null;
    const name = n?.name.trim();
    if (keep && n && name && name !== films.find((f) => f.id === n.id)?.name) onrename(n.id, name);
  }
  // "autofocus" counts once for a page, so it did nothing here.
  const take = (el: HTMLInputElement) => el.focus();
  /** Once the menu is gone: it hands the focus back as it closes. */
  async function rename(f: FilmHead) {
    await tick();
    naming = { id: f.id, name: f.name };
  }
  async function openMenu(e: MouseEvent, f: FilmHead) {
    e.preventDefault();
    e.stopPropagation();
    // From the keyboard there is no pointer: open it at the button.
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const [x, y] = e.clientX || e.clientY ? [e.clientX, e.clientY] : [r.left, r.bottom];
    const old = await store.before(f.id);
    const when = old && old[1] < f.edited - 60_000 ? new Date(old[1]) : null;
    const time = when && `${ago(when.getTime()).match(/ago|just/) ? "" : `${when.getDate()} ${when.toLocaleString("en", { month: "short" })} `}${when.getHours()}:${String(when.getMinutes()).padStart(2, "0")}`;
    menu = {
      x,
      y,
      entries: [
        { label: "Open", icon: "▶", keys: "Enter", action: () => onopen(f.id) },
        { separator: true },
        { label: "Rename", icon: "✎", keys: "F2", action: () => void rename(f) },
        { label: "Duplicate", icon: "⧉", action: () => onduplicate(f) },
        ...(old && time ? [{ label: `Copy of how it was at ${time}`, icon: "⟲", action: () => onearlier(f, old[0], time) } as MenuEntry] : []),
        { separator: true },
        { label: "Delete the film", icon: "🗑", keys: "Del", danger: true, action: () => ondelete(f) },
      ],
    };
  }
  function key(e: KeyboardEvent, f: FilmHead) {
    if (e.key === "F2") void rename(f);
    else if (e.key === "Delete") ondelete(f);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<div class="shelf">
  <header data-tauri-drag-region>
    <h1>Films</h1>
    <span class="gap" data-tauri-drag-region></span>
    <ExportBar list={exports} onstop={onstopexport} />
    <button class="soft" onclick={onlibrary}>Go to the library</button>
    <button class="go" onclick={onnew}>New film</button>
  </header>
  <div class="scroll">
    {#if films.length}
      <p class="how">Every film keeps itself while you work on it. To start one from the library, select videos or photos there and press <kbd>E</kbd>, or copy them and <button class="link" onclick={onpaste}>paste</button> here ({MOD}V).</p>
      <div class="grid">
        {#each films as f (f.id)}
          {@const src = store.pictureSrc(f)}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="film" oncontextmenu={(e) => void openMenu(e, f)}>
            <button class="open" onclick={() => onopen(f.id)} onkeydown={(e) => key(e, f)} aria-label="Open {f.name}">
              <span class="pic">{#if src}<img {src} alt="" draggable="false" />{:else}<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="5" width="18" height="14" rx="2" /><path d="M3 15h18M8 15v4M13 15v4" /></svg>{/if}<em>{runtime(f.seconds)}</em></span>
              {#if naming?.id !== f.id}<strong title={f.name}>{f.name}</strong>{/if}
            </button>
            {#if naming?.id === f.id}
              <input type="text" bind:value={naming.name} use:take spellcheck="false" aria-label="Name of the film" onfocus={(e) => e.currentTarget.select()} onblur={() => named(true)} onkeydown={(e) => { e.stopPropagation(); if (e.key === "Enter") named(true); else if (e.key === "Escape") named(false); }} />
            {/if}
            <span class="sub">{f.clips} clip{f.clips === 1 ? "" : "s"} · {ago(f.edited)}</span>
            <button class="more" onclick={(e) => void openMenu(e, f)} title="More" aria-label="More about {f.name}"><svg viewBox="0 0 24 24"><circle cx="6" cy="12" r="1.4" /><circle cx="12" cy="12" r="1.4" /><circle cx="18" cy="12" r="1.4" /></svg></button>
          </div>
        {/each}
      </div>
    {:else}
      <div class="none">
        <strong>Make a film from your clips</strong>
        <ol>
          <li><b>Choose.</b> In the library, select videos or photos and press <kbd>E</kbd>. Or copy them there with <kbd>{MOD}C</kbd> and paste here with <kbd>{MOD}V</kbd>.</li>
          <li><b>Shape it.</b> Drag clips to where you want them, pull their ends to trim, pick a look, add a song.</li>
          <li><b>Export.</b> For Instagram, for WhatsApp, or in full quality.</li>
        </ol>
        <p>You never have to save: a film is kept as you work and is here when you come back.</p>
        <button class="go" onclick={onlibrary}>Go to the library</button>
      </div>
    {/if}
  </div>
  {#if menu}<ContextMenu x={menu.x} y={menu.y} entries={menu.entries} onclose={() => (menu = null)} />{/if}
</div>

<style>
  .shelf { display: flex; flex-direction: column; flex: 1; min-width: 0; min-height: 0; color: var(--text); }
  header { flex: none; display: flex; align-items: center; gap: 8px; height: 52px; padding: 0 12px 0 20px; border-bottom: 1px solid var(--border-soft); background: var(--bg-panel); }
  :global([data-platform="mac"]) header { padding-left: 88px; }
  h1 { margin: 0; font-family: var(--font-display); font-size: var(--fs-lg); font-weight: var(--fw-semibold); letter-spacing: -0.01em; }
  .gap { flex: 1; align-self: stretch; }
  .scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 20px 24px 40px; }
  .how { max-width: 78ch; margin: 0 0 18px; color: var(--text-dim); font-size: var(--fs-md); line-height: 1.55; }
  .link { padding: 0; color: var(--accent); font-size: inherit; }
  .link:hover { text-decoration: underline; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 22px 16px; max-width: 1640px; }

  .film { position: relative; min-width: 0; }
  .open { display: block; width: 100%; padding: 0; text-align: left; }
  .pic { position: relative; display: grid; place-items: center; width: 100%; aspect-ratio: 16 / 10; overflow: hidden; border-radius: var(--radius-md); background: var(--bg-elev); outline: 1px solid var(--border-soft); outline-offset: -1px; }
  .pic img { width: 100%; height: 100%; object-fit: cover; }
  .pic svg { width: 34px; height: 34px; fill: none; stroke: var(--text-faint); stroke-width: 1.4; stroke-linejoin: round; }
  .pic em { position: absolute; right: 7px; bottom: 7px; padding: 1px 6px; border-radius: 4px; background: rgba(0, 0, 0, 0.66); color: #fff; font-size: var(--fs-xs); font-style: normal; font-variant-numeric: tabular-nums; }
  .open:hover .pic, .open:focus-visible .pic { outline: 2px solid var(--accent); outline-offset: 1px; }
  .open:focus-visible { outline: none; }
  strong { display: block; margin-top: 8px; padding-right: 30px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-md); font-weight: var(--fw-semibold); }
  input { width: 100%; height: 26px; margin-top: 5px; padding: 0 6px; }
  .sub { display: block; margin-top: 1px; color: var(--text-faint); font-size: var(--fs-sm); }
  .more { position: absolute; right: 0; bottom: 6px; display: grid; place-items: center; width: 28px; height: 28px; border-radius: var(--radius-sm); color: var(--text-dim); }
  .more:hover { color: var(--text); background: var(--bg-hover); }
  .more svg { width: 18px; height: 18px; fill: currentColor; }

  .none { max-width: 520px; margin: 9vh auto 0; }
  .none strong { margin: 0 0 14px; font-family: var(--font-display); font-size: var(--fs-xl); }
  ol { margin: 0 0 14px; padding-left: 20px; color: var(--text-dim); font-size: var(--fs-md); line-height: 1.6; }
  li { margin-bottom: 8px; padding-left: 4px; }
  b { color: var(--text); font-weight: var(--fw-semibold); }
  .none p { margin: 0 0 18px; color: var(--text-dim); font-size: var(--fs-md); line-height: 1.6; }
  kbd { padding: 1px 6px; border: 1px solid var(--border-strong); border-radius: 5px; background: var(--bg-elev); font-family: var(--font-mono); font-size: var(--fs-xs); }
  .go, .soft { flex: none; height: 32px; padding: 0 16px; border-radius: var(--radius-sm); font-size: var(--fs-md); white-space: nowrap; }
  .go { background: var(--accent); color: var(--accent-on); font-weight: var(--fw-semibold); }
  .go:hover { background: var(--accent-hover); }
  .soft { border: 1px solid var(--border); background: var(--bg-elev); }
  .soft:hover { background: var(--bg-hover); border-color: var(--border-strong); }
</style>
