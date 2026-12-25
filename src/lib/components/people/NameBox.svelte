<script lang="ts">
  // Type a name: people there already come up while typing, arrows and Enter pick
  // one, any other text is a new person.
  import { people } from "$lib/people.svelte";

  let {
    onname,
    oncancel,
    placeholder = "Who is this?",
    value = "",
    without = null,
    known = false,
    focus = false,
  }: {
    onname: (name: string) => void;
    oncancel?: () => void;
    placeholder?: string;
    value?: string;
    /** Leave this person out of the list. */
    without?: number | null;
    /** Only people there already. */
    known?: boolean;
    focus?: boolean;
  } = $props();

  // svelte-ignore state_referenced_locally
  let text = $state(value);
  let open = $state(false);
  let at = $state(-1);
  let el = $state<HTMLInputElement | null>(null);
  $effect(() => {
    if (focus && el) {
      el.focus();
      el.select();
    }
  });

  let fits = $derived.by(() => {
    const q = text.trim().toLowerCase();
    const all = people.named.filter((p) => p.id !== without);
    const starts = (n: string) => n.toLowerCase().split(/\s+/).some((w) => w.startsWith(q)) || n.toLowerCase().startsWith(q);
    return (q ? all.filter((p) => starts(p.name!)) : all).slice(0, 7);
  });

  function take(name: string) {
    const n = name.trim();
    if (!n || (known && !people.named.some((p) => p.name!.toLowerCase() === n.toLowerCase()))) return;
    open = false;
    text = "";
    onname(n);
  }
  function onkeydown(e: KeyboardEvent) {
    e.stopPropagation(); // the page's own keys are letters
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      open = true;
      const n = fits.length;
      if (n) at = (at + (e.key === "ArrowDown" ? 1 : at < 0 ? 0 : -1) + n) % n;
      e.preventDefault();
    } else if (e.key === "Enter") {
      take(at >= 0 && fits[at] ? fits[at].name! : known && fits.length ? fits[0].name! : text);
      e.preventDefault();
    } else if (e.key === "Escape") {
      if (oncancel) oncancel();
      else el?.blur();
      e.preventDefault();
    }
  }
</script>

<span class="box">
  <input
    bind:this={el}
    bind:value={text}
    {placeholder}
    aria-label={placeholder}
    spellcheck="false"
    autocomplete="off"
    onfocus={() => (open = true)}
    onblur={() => (open = false)}
    oninput={() => ((at = -1), (open = true))}
    {onkeydown}
  />
  {#if open && fits.length}
    <span class="list" role="listbox">
      {#each fits as p, i (p.id)}
        <!-- pointerdown: before the field loses the focus and the list goes -->
        <button class:on={i === at} role="option" aria-selected={i === at} tabindex="-1" onpointerdown={(e) => (e.preventDefault(), take(p.name!))}>{p.name}</button>
      {/each}
    </span>
  {/if}
</span>

<style>
  .box { position: relative; display: inline-flex; min-width: 0; }
  input {
    width: 100%; min-width: 0; height: var(--control-h-sm); padding: 0 10px; border-radius: var(--radius-sm);
    border: 1px solid var(--border); background: var(--bg); color: var(--text); font-size: var(--fs-md); user-select: text;
  }
  input:focus { outline: none; border-color: var(--accent); }
  .list {
    position: absolute; z-index: 5; top: calc(100% + 4px); left: 0; min-width: 100%; max-width: 280px; padding: 4px; display: flex; flex-direction: column;
    border: 1px solid var(--border); border-radius: var(--radius-md); background: var(--bg-elev); box-shadow: var(--shadow);
  }
  .list button { padding: 6px 9px; text-align: left; border-radius: var(--radius-sm); font-size: var(--fs-md); color: var(--text); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .list button:hover, .list button.on { background: color-mix(in srgb, var(--accent) 18%, transparent); }
</style>
