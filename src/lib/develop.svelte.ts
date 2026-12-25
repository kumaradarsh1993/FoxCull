// Which photos had their Develop settings changed since the app started, so that
// whatever shows them asks for the new picture. Kept in one place because the
// change can come from another window, or from Auto working in the background.
import { SvelteMap } from "svelte/reactivity";
import { api } from "./api";

const versions = new SvelteMap<string, number>();
let listening = false;

function listen() {
  if (listening) return;
  listening = true;
  api
    .onDevelopChanged((c) => {
      for (const p of c.paths) versions.set(p, (versions.get(p) ?? 0) + 1);
    })
    .catch(() => (listening = false)); // not inside the app (tests)
}

/** Goes up each time the photo's settings change. Read it in a `$derived`, and an
 *  effect that uses that runs again only for the photo that changed. */
export function developVersion(path: string): number {
  listen();
  return versions.get(path) ?? 0;
}
