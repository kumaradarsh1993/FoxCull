// What the library and the second screen say to each other.
//
// The library decides everything: which item, whether two to four are being
// compared, what the keys do. The viewer (its own window, on the other
// monitor) shows it, plays it, and sends back what only it knows: where the
// video is, and what was pressed or clicked over there.
//
// Plain Tauri events. The viewer says "hello" when it has loaded and the
// library answers with the current state, so nothing sent while the window was
// still loading is missed.

import { emitTo, listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { OriginInfo } from "$lib/origins.svelte";
import type { Cuts, CutStep } from "$lib/segments";
import type { Develop, MediaItem, VideoSegment } from "$lib/types";

/** Where the viewer window is (Rust `ViewerInfo`). */
export interface ViewerInfo {
  open: boolean;
  screens: number;
  fullscreen: boolean;
  width: number;
  height: number;
}

/** Library → viewer: what to show. Sent whole every time. */
export interface ViewerShow {
  item: MediaItem | null;
  /** "12 of 340" */
  position: string;
  /** Photos to have ready: the way you're going first. */
  next: string[];
  showInfo: boolean;
  /** Its camera and, for a Google Photos copy, the original. */
  origin: OriginInfo | null;
  /** The video Skim goes on to; null = this is the last. */
  nextVideo: string | null;
  casting: boolean;
  castState: string | null;
  /** Two to four items side by side, or null for one at a time. */
  compare: MediaItem[] | null;
}

export interface ViewerLive {
  path: string;
  develop: Develop | null;
  before: boolean;
}

/** Library → viewer: drive its player. */
export type ViewerCmd =
  | { cmd: "toggle"; path: string }
  | { cmd: "seekBy"; s: number }
  | { cmd: "seekTo"; frac: number; final: boolean }
  | { cmd: "in" }
  | { cmd: "out" }
  | { cmd: "skim"; slower: boolean }
  | { cmd: "grab" }
  | { cmd: "shorten" }
  | { cmd: "part"; what: "stars" | "reject" | "clear"; stars?: number }
  /** An undone or redone change to a clip's parts. */
  | { cmd: "cuts"; path: string; cuts: Cuts }
  | { cmd: "nudge"; dir: -1 | 1; big: boolean }
  | { cmd: "letGo" };

/** Viewer → library: the player's state, for the strip and the keys. */
export interface PlayerState {
  path: string;
  cur: number;
  dur: number;
  paused: boolean;
  segments: VideoSegment[];
  open: number | null;
  /** An in/out marker is picked: ←/→ nudge it instead of changing item. */
  picked: boolean;
  /** A part's label is up: stars and X are for that part. */
  part: boolean;
  /** Skimming at this speed; 0 = not. */
  skim: number;
}

/** Something is going on in that player that Esc ends first. */
export const canLetGo = (s: PlayerState | null) => !!s && (s.picked || s.part || s.skim > 0);

/** Viewer → library: a key pressed over there. */
export interface ViewerKey {
  key: string;
  code: string;
  shiftKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  repeat: boolean;
}

interface Events {
  "viewer-hello": null;
  "viewer-show": ViewerShow;
  "viewer-cmd": ViewerCmd;
  /** The Develop panel is open in the library: what to show of this photo, as the
   *  sliders move. null when it's closed. */
  "viewer-live": ViewerLive | null;
  "viewer-player": PlayerState | null;
  "viewer-key": ViewerKey;
  "viewer-pick": string;
  /** The info panel's "Show the original". */
  "viewer-show-other": string;
  "viewer-ranges": { path: string; ranges: VideoSegment[] };
  /** Parts were changed over there: a step to undo. */
  "viewer-cuts": CutStep;
  "viewer-export": { path: string; only: VideoSegment | null };
  /** Skim got to the end: on to this video. */
  "viewer-next": { path: string; why?: string };
  "viewer-closed": null;
}

export function tell<K extends keyof Events>(to: "main" | "viewer", event: K, payload: Events[K]) {
  void emitTo(to, event, payload).catch(() => {});
}
export function hear<K extends keyof Events>(event: K, cb: (payload: Events[K]) => void): Promise<UnlistenFn> {
  return listen<Events[K]>(event, (e) => cb(e.payload));
}

/** Rows and columns for `n` pictures in a w×h box: whichever arrangement shows
 *  them largest, given each one's shape (width / height). Two portraits sit
 *  side by side, two panoramas stack, four end up 2×2. */
export function bestGrid(aspects: number[], w: number, h: number): { cols: number; rows: number } {
  const n = aspects.length;
  let best = { cols: Math.max(1, n), rows: 1 };
  let bestArea = -1;
  for (let cols = 1; cols <= n; cols++) {
    const rows = Math.ceil(n / cols);
    const cw = w / cols;
    const ch = h / rows;
    let area = 0;
    for (const a of aspects) {
      const fw = Math.min(cw, ch * a);
      area += (fw * fw) / a;
    }
    // An exact tie goes to the squarer grid.
    if (area > bestArea * 1.001 || (area > bestArea * 0.999 && Math.abs(cols - rows) < Math.abs(best.cols - best.rows))) {
      best = { cols, rows };
      bestArea = Math.max(area, bestArea);
    }
  }
  return best;
}
