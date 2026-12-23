// Words that differ between a Mac and everything else.
export const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
/** In front of a key: "⌘C" or "Ctrl+C". */
export const MOD = isMac ? "⌘" : "Ctrl+";
export const REVEAL = isMac ? "Reveal in Finder" : "Show in Explorer";
/** What scrolls to zoom. */
export const ZOOM = isMac ? "Pinch" : "Ctrl + scroll";
