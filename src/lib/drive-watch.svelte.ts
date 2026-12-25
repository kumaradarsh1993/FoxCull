// Is the open drive still there, and has it room? Asked every ten seconds while
// the window is in use, and as soon as it is used again. What it finds is said in
// the line over the photos (StatusLine.svelte) for as long as it is so.

import { api } from "$lib/api";

const EVERY_MS = 10_000;
/** Less room than this, and the next mark or edit may not be saved. */
const FULL_BYTES = 20_000_000;

class DriveWatch {
  /** The open drive isn't connected any more. */
  gone = $state(false);
  full = $state(false);
  /** Called when it is back. Set by the library. */
  onback: () => void = () => {};
  private timer: ReturnType<typeof setInterval> | null = null;
  private asking = false;

  start() {
    this.timer ??= setInterval(() => {
      if (!document.hidden) void this.look();
    }, EVERY_MS);
    window.addEventListener("focus", this.look);
  }

  look = async () => {
    if (this.asking) return; // one that hangs is answer enough
    this.asking = true;
    try {
      const d = await api.driveState();
      const was = this.gone;
      this.gone = !!d && !d.connected;
      this.full = !!d && d.connected && d.free != null && d.free < FULL_BYTES;
      if (was && !this.gone) this.onback();
    } catch {
      // not in the app
    } finally {
      this.asking = false;
    }
  };
}

export const driveWatch = new DriveWatch();
