<script lang="ts">
  // One line over the photos, for as long as something is so that he has to
  // know about: a drive that can't be written to, marks that couldn't be saved,
  // a folder that couldn't be opened. Nothing here goes away by itself while it
  // is still true, and never more than one line: the most pressing one.
  import { saves, type Kind } from "$lib/saves.svelte";
  import { driveWatch } from "$lib/drive-watch.svelte";
  import type { LibraryInfo } from "$lib/types";
  import { api } from "$lib/api";

  let {
    info,
    writable,
    failed = null,
    drive,
    nudge = 0,
    onreopen,
  }: {
    info: LibraryInfo | null;
    /** The open folder can be written to. */
    writable: boolean;
    /** The folder couldn't be opened, and why. */
    failed?: string | null;
    /** "E:", or the name of the drive. */
    drive: string;
    /** Goes up when he tries to mark something that can't be marked. */
    nudge?: number;
    onreopen: () => void;
  } = $props();

  let lost = $derived(saves.trouble);
  function unsaved(what: Kind, n: number): string {
    const many = n.toLocaleString();
    if (what === "cover") return "The cover wasn't saved and was";
    if (what === "cuts") return `The in and out points of ${n === 1 ? "1 clip" : `${many} clips`} weren't saved and were`;
    const [one, more] = { marks: ["mark on 1 file", "marks on # files"], edits: ["edit of 1 photo", "edits of # photos"], stacks: ["change to 1 stacked file", "change to # stacked files"], changes: ["changes to 1 file", "changes to # files"] }[what];
    const plural = what === "changes" || (n > 1 && what !== "stacks");
    return `The ${n === 1 ? one : more.replace("#", many)} ${plural ? "weren't" : "wasn't"} saved and ${plural ? "were" : "was"}`;
  }

  // Marks kept on this computer for a drive that takes them now. "Leave them" is
  // remembered per drive, until there are others.
  const LEFT_KEY = "foxcull-marks-left-here-v1";
  const leftBefore = (): Record<string, number> => {
    try {
      return JSON.parse(localStorage.getItem(LEFT_KEY) ?? "{}");
    } catch {
      return {};
    }
  };
  let declined = $state(leftBefore());
  let moving = $state(false);
  let here = $derived(info && info.left_here > 0 && declined[info.root] !== info.left_here ? info.left_here : 0);
  async function bring() {
    moving = true;
    await api.bringMarksHome().catch(() => 0); // what is left is asked about again
    moving = false;
    onreopen();
  }
  function leave() {
    declined = { ...declined, [info!.root]: here };
    localStorage.setItem(LEFT_KEY, JSON.stringify(declined));
  }
  let text = $derived.by(() => {
    if (driveWatch.gone) return `${drive} isn't connected any more. Plug it in again to go on.`;
    if (failed) return `${drive} couldn't be opened: ${failed}.`;
    if (lost?.trying) return "Saving again…";
    if (lost) return `${unsaved(lost.what, lost.files)} taken back: ${lost.why}.`;
    if (driveWatch.full) return `${drive} is full. Make some room: marks and edits can't be saved without it.`;
    if (info?.marks === "none") return `${drive} can't be written to: you can look, but marks won't be saved.`;
    // (On the computer's own disk marks are always kept elsewhere: nothing to say.)
    if (info?.marks === "here" && !writable) return `${drive} can't be written to. Marks are kept on this computer, not on the drive.`;
    if (here) return `This computer kept marks for ${here === 1 ? "1 file" : `${here.toLocaleString()} files`} on ${drive} while it couldn't be written to. Are these the same files?`;
    if (!writable) return "This folder can't be written to: nothing can be deleted from it.";
    return "";
  });
  let bad = $derived(driveWatch.gone || driveWatch.full || !!failed || !!lost);
</script>

{#if text}
  {#key nudge}
    <div class="statusLine" class:bad class:nudged={nudge > 0} role={bad ? "alert" : "status"}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3.5 2.8 19.5h18.4L12 3.5Z" /><path d="M12 10v4.2M12 17.2v.1" /></svg>
      <span class="t">{text}</span>
      {#if driveWatch.gone || (!failed && !lost && driveWatch.full)}
        <button class="btn sm" onclick={() => void driveWatch.look()}>Check again</button>
      {:else if failed}
        <button class="btn sm" onclick={onreopen}>Try again</button>
      {:else if lost}
        <button class="btn sm" disabled={lost.trying} onclick={() => void saves.tryAgain()}>Try again</button>
        <button class="btn sm" disabled={lost.trying} onclick={() => saves.forget()}>{lost.files === 1 ? "Leave it" : "Leave them"}</button>
      {:else if info?.marks === "none" || (info?.marks === "here" && !writable)}
        <button class="btn sm" onclick={onreopen}>Check again</button>
      {:else if here}
        <button class="btn sm" disabled={moving} onclick={bring}>Yes, bring the marks</button>
        <button class="btn sm" disabled={moving} onclick={leave}>No, leave them</button>
      {/if}
    </div>
  {/key}
{/if}

<style>
  .statusLine {
    flex: 0 0 auto;
    display: flex;
    align-items: center;
    gap: 9px;
    min-height: 34px;
    padding: 4px 12px;
    border-bottom: 1px solid var(--border);
    background: color-mix(in srgb, var(--star) 9%, var(--bg-panel));
    color: var(--text);
    font-size: var(--fs-md);
  }
  .statusLine.bad { background: color-mix(in srgb, var(--reject) 11%, var(--bg-panel)); }
  .t { flex: 1; min-width: 0; }
  svg { flex: 0 0 auto; width: 16px; height: 16px; fill: none; stroke: var(--star); stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .bad svg { stroke: var(--reject); }
  .nudged { animation: nudge 260ms ease-out; }
  @keyframes nudge {
    from { background: color-mix(in srgb, var(--star) 38%, var(--bg-panel)); }
  }
  @media (prefers-reduced-motion: reduce) {
    .nudged { animation: none; }
  }
</style>
