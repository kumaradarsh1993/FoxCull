// Every key of the Edit window: what it does, what it's called, and the key it
// has unless changed. The window asks here what a press means, and buttons,
// menus and hints ask here what to print, so nothing else names a key.
// Premiere's keys wherever Premiere has one. No Svelte and no Tauri.

export type KeyGroup = "Playing" | "Tools" | "Cutting" | "Clips" | "The film" | "The timeline";
export type KeyRow = {
  id: string;
  label: string;
  group: KeyGroup;
  /** Written as "Ctrl+Shift+K"; Ctrl is Cmd on a Mac. The first is the one shown. */
  keys: string[];
  /** Goes on while the key is held down. */
  held?: true;
};

const rows = [
  { id: "play", label: "Play or pause", group: "Playing", keys: ["Space"] },
  { id: "back", label: "Play backwards, faster with each press", group: "Playing", keys: ["J"] },
  { id: "stop", label: "Stop", group: "Playing", keys: ["K"] },
  { id: "ahead", label: "Play forwards, faster with each press", group: "Playing", keys: ["L"] },
  { id: "frameBack", label: "One frame back", group: "Playing", keys: ["ArrowLeft"], held: true },
  { id: "frameOn", label: "One frame on", group: "Playing", keys: ["ArrowRight"], held: true },
  { id: "framesBack", label: "Five frames back", group: "Playing", keys: ["Shift+ArrowLeft"], held: true },
  { id: "framesOn", label: "Five frames on", group: "Playing", keys: ["Shift+ArrowRight"], held: true },
  { id: "cutBefore", label: "To the cut before", group: "Playing", keys: ["ArrowUp"], held: true },
  { id: "cutAfter", label: "To the next cut", group: "Playing", keys: ["ArrowDown"], held: true },
  { id: "start", label: "To the start", group: "Playing", keys: ["Home"] },
  { id: "end", label: "To the end", group: "Playing", keys: ["End"] },
  { id: "full", label: "The film on the whole screen", group: "Playing", keys: ["F"] },

  { id: "select", label: "Select and move", group: "Tools", keys: ["V"] },
  { id: "razor", label: "Razor: a click cuts", group: "Tools", keys: ["C"] },
  { id: "snap", label: "Catch on edges, on or off", group: "Tools", keys: ["S"] },

  { id: "cut", label: "Cut at the playhead", group: "Cutting", keys: ["Ctrl+K"] },
  { id: "cutAll", label: "Cut every track at the playhead", group: "Cutting", keys: ["Ctrl+Shift+K"] },
  { id: "dropBefore", label: "Cut away what's before the playhead, and close up", group: "Cutting", keys: ["Q"] },
  { id: "dropAfter", label: "Cut away what's after the playhead, and close up", group: "Cutting", keys: ["W"] },

  { id: "remove", label: "Remove, and leave the gap", group: "Clips", keys: ["Delete", "Backspace"] },
  { id: "removeClose", label: "Remove, and close the gap", group: "Clips", keys: ["Shift+Delete", "Shift+Backspace"] },
  { id: "link", label: "Unlink picture and sound, or link them", group: "Clips", keys: ["Ctrl+L"] },
  { id: "copy", label: "Copy", group: "Clips", keys: ["Ctrl+C"] },
  { id: "take", label: "Take out, to paste elsewhere", group: "Clips", keys: ["Ctrl+X"] },
  { id: "paste", label: "Paste at the playhead", group: "Clips", keys: ["Ctrl+V"] },
  { id: "pasteAside", label: "Paste, and move the rest aside", group: "Clips", keys: ["Ctrl+Shift+V"] },
  { id: "twice", label: "The same again, right after it", group: "Clips", keys: ["Ctrl+D"] },
  { id: "all", label: "Select everything", group: "Clips", keys: ["Ctrl+A"] },
  { id: "here", label: "Select what's under the playhead", group: "Clips", keys: ["D"] },
  { id: "nudgeBack", label: "Move it one frame back", group: "Clips", keys: ["Alt+ArrowLeft"], held: true },
  { id: "nudgeOn", label: "Move it one frame on", group: "Clips", keys: ["Alt+ArrowRight"], held: true },

  { id: "markIn", label: "Mark where the export starts", group: "The film", keys: ["I", "["] },
  { id: "markOut", label: "Mark where the export ends", group: "The film", keys: ["O", "]"] },
  { id: "unmark", label: "Take the marks away", group: "The film", keys: ["Alt+X"] },
  { id: "undo", label: "Undo", group: "The film", keys: ["Ctrl+Z"], held: true },
  { id: "redo", label: "Redo", group: "The film", keys: ["Ctrl+Y", "Ctrl+Shift+Z"], held: true },
  { id: "export", label: "Export", group: "The film", keys: ["Ctrl+E", "Ctrl+M"] },

  { id: "zoomIn", label: "Closer", group: "The timeline", keys: ["=", "Ctrl+="], held: true },
  { id: "zoomOut", label: "Further away", group: "The timeline", keys: ["-", "Ctrl+-"], held: true },
  { id: "whole", label: "The whole film, or back to where you were", group: "The timeline", keys: ["\\"] },
] as const satisfies readonly KeyRow[];

export type KeyId = (typeof rows)[number]["id"];
export const KEYS: readonly (KeyRow & { id: KeyId })[] = rows;

const CODES: Record<string, string> = { BracketLeft: "[", BracketRight: "]", Backslash: "\\", IntlBackslash: "\\", Comma: ",", Period: ".", Slash: "/", Semicolon: ";", Quote: "'", Backquote: "`", Minus: "-", Equal: "=", NumpadAdd: "=", NumpadSubtract: "-", Space: "Space", NumpadDecimal: "Delete" };
type Press = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "shiftKey" | "altKey">;
/** A press as it's written in the table. "" for a key that isn't one by itself. */
export function chordOf(e: Press): string {
  // Letters as they are printed on this keyboard; the rest by their place, so
  // Shift doesn't turn "[" into "{".
  const letter = /^[a-z]$/i.test(e.key) ? e.key.toUpperCase() : /^Key([A-Z])$/.exec(e.code)?.[1];
  const key = letter ?? CODES[e.code] ?? /^(?:Digit|Numpad)(\d)$/.exec(e.code)?.[1] ?? e.key;
  if (["Control", "Shift", "Alt", "Meta", "Dead", "Unidentified", ""].includes(key)) return "";
  return `${e.ctrlKey || e.metaKey ? "Ctrl+" : ""}${e.altKey ? "Alt+" : ""}${e.shiftKey ? "Shift+" : ""}${key}`;
}
const sorted = (chord: string) => {
  const parts = chord.split(/\+(?=.)/);
  const key = parts.pop()!;
  return `${parts.includes("Ctrl") ? "Ctrl+" : ""}${parts.includes("Alt") ? "Alt+" : ""}${parts.includes("Shift") ? "Shift+" : ""}${key}`;
};
/** What each press does, with the owner's changes over the defaults. */
export function keymap(changed: Partial<Record<KeyId, string[]>> = {}): Map<string, KeyId> {
  const out = new Map<string, KeyId>();
  for (const r of KEYS) for (const k of changed[r.id] ?? r.keys) out.set(sorted(k), r.id);
  return out;
}

const SIGNS: Record<string, string> = { ArrowLeft: "←", ArrowRight: "→", ArrowUp: "↑", ArrowDown: "↓", Delete: "Del", "-": "−", "=": "+" };
/** A key as it's printed on a button: "Ctrl+K", on a Mac "⌘K". */
export function printed(chord: string, mac: boolean): string {
  const parts = sorted(chord).split(/\+(?=.)/);
  const key = parts.pop()!;
  const mods = parts.map((m) => (mac ? ({ Ctrl: "⌘", Alt: "⌥", Shift: "⇧" }[m] ?? m) : `${m}+`)).join("");
  return mods + (SIGNS[key] ?? key);
}
/** The key an action has, for its button: "" when it has none. */
export function keyOf(id: KeyId, mac: boolean, changed: Partial<Record<KeyId, string[]>> = {}): string {
  const first = (changed[id] ?? KEYS.find((r) => r.id === id)!.keys)[0];
  return first ? printed(first, mac) : "";
}
