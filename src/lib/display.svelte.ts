// Which screen this window is on, live.
//
// FoxCull is used on a 1920x1080 laptop panel and on a 32-inch 4K monitor, and
// the window moves between them while it runs. Anything worked out once from
// `devicePixelRatio` at load keeps the first screen's answer after the move:
// thumbnails stayed at laptop size on the 4K screen until a restart. Read the
// sizes from here instead, and they follow the window.

/** Focus previews come in two sizes (the backend knows the same two). */
export const LOUPE_HD = 1920;
export const LOUPE_4K = 3840;

/** A screen this wide (CSS px) has room for the big-screen layout. */
export const BIG_CSS_WIDTH = 2100;

class Display {
  /** Physical pixels per CSS pixel, capped: beyond 2 nothing looks sharper. */
  dpr = $state(1);
  /** The window's own size, in CSS pixels. */
  w = $state(1280);
  h = $state(820);
  /** The screen it is on, e.g. "2560x1440@1.5". Layout sizes are kept per
   *  screen under this key. */
  screen = $state("");
  /** That screen's width in CSS pixels. */
  screenW = $state(1920);

  /** Long edge to ask for when a picture fills this window. */
  loupeEdge = $derived(Math.max(this.w, this.h) * this.dpr > LOUPE_HD * 1.15 ? LOUPE_4K : LOUPE_HD);

  private started = false;

  measure = () => {
    if (typeof window === "undefined") return;
    // Page zoom (Settings, Interface size) also changes devicePixelRatio; the
    // product is still the real pixel count, which is what sizes depend on.
    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    this.w = window.innerWidth;
    this.h = window.innerHeight;
    // Physical size of the screen, so changing the interface size on one
    // screen doesn't look like a different screen.
    const r = window.devicePixelRatio || 1;
    this.screenW = window.screen.width;
    this.screen = `${Math.round(window.screen.width * r)}x${Math.round(window.screen.height * r)}`;
  };

  /** Start following the window. Safe to call more than once. */
  start() {
    if (this.started || typeof window === "undefined") return;
    this.started = true;
    this.measure();
    window.addEventListener("resize", this.measure);
    window.addEventListener("focus", this.measure);
    // Two screens of the same scale give no resize when the window crosses
    // over, so the move itself is a trigger too (settled, not per pixel).
    let t: ReturnType<typeof setTimeout> | undefined;
    void import("@tauri-apps/api/window")
      .then(({ getCurrentWindow }) =>
        getCurrentWindow().onMoved(() => {
          clearTimeout(t);
          t = setTimeout(this.measure, 150);
        }),
      )
      .catch(() => {});
  }
}

export const display = new Display();

/** Snap a tile's drawn size to one of a few decode sizes, so dragging the size
 *  slider doesn't leave dozens of variants in the cache. The backend's cleanup
 *  list (`thumbs::TIERS`) must contain every number here. */
export function thumbTier(cssPx: number, dpr: number): number {
  const px = cssPx * dpr;
  if (px <= 200) return 192;
  if (px <= 340) return 320;
  if (px <= 500) return 480;
  if (px <= 700) return 640;
  // The largest tiles on a 4K screen: 640 was visibly soft there.
  return px <= 1000 ? 960 : 1280;
}
