// The Moments filter: videos with grabbed parts, or with parts from so many
// stars up. A rejected part doesn't count.
import { kept } from "$lib/segments";
import type { MediaItem } from "$lib/types";

const has = (i: MediaItem, stars: number) => !!i.ranges?.length && kept(i.ranges).some((r) => (r.stars ?? 0) >= stars);

class Moments {
  /** null = off, 0 = any part, 3 = a part with three stars or more. */
  min = $state<number | null>(null);

  apply(items: MediaItem[]): MediaItem[] {
    const { min } = this;
    return min == null ? items : items.filter((i) => has(i, min));
  }
  count = (items: MediaItem[]) => items.reduce((n, i) => n + (has(i, 0) ? 1 : 0), 0);
  get active(): number {
    return this.min == null ? 0 : 1;
  }
  clear() {
    this.min = null;
  }
  chips() {
    return this.min == null ? [] : [{ key: "moments", label: this.min ? `Moments ★ ≥ ${this.min}` : "Moments", clear: () => this.clear() }];
  }
}
export const moments = new Moments();
