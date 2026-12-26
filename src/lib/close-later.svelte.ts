// "Finish first, then close": FoxCull goes to the taskbar, works on, and closes
// when the last job is done. A job that fails keeps it open, and its button on
// the taskbar asks to be looked at: a failure nobody saw is worse than a window.

import { api } from "$lib/api";
import { activity } from "$lib/activity.svelte";
import { saves } from "$lib/saves.svelte";
import { photoExport } from "$lib/photo-export.svelte";

/** Nothing to do for this long: what follows a job (marks, the next one in the
 *  queue) has started by then. */
const QUIET_MS = 1500;

class CloseLater {
  on = $state(false);
  private since = 0;
  private idle = 0;
  private timer: ReturnType<typeof setInterval> | null = null;
  private then: () => Promise<unknown> = api.quitApp;

  /** `then`: what happens at the end instead of closing (the installer of an
   *  update, which closes FoxCull itself). */
  start(then: () => Promise<unknown> = api.quitApp) {
    this.then = then;
    this.on = true;
    this.since = Date.now();
    this.idle = 0;
    // One that is paused would keep it waiting for ever.
    for (const j of activity.foreground) if (j.paused) activity.pause(j.id, false);
    this.timer ??= setInterval(() => void this.look(), 1000);
    void api.outOfTheWay();
  }
  stay() {
    this.on = false;
    if (this.timer) clearInterval(this.timer);
    this.timer = null;
  }

  private async look() {
    if (activity.failed.some((j) => (j.ended ?? 0) > this.since) || saves.trouble) {
      this.stay();
      void api.lookAtMe();
      return;
    }
    if (activity.foreground.length || photoExport.running) {
      this.idle = 0;
      return;
    }
    this.idle ||= Date.now();
    if (Date.now() - this.idle < QUIET_MS) return;
    await saves.settled();
    if (!this.on || saves.trouble) return;
    this.stay();
    await this.then().catch(() => {});
  }
}

export const closeLater = new CloseLater();
