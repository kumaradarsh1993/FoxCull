import { deletedAs } from "$lib/folder-set";
import type { MediaItem } from "$lib/types";

/** `photos` and `videos`: the rejects that "Delete rejected" would delete. */
const none = () => ({ reject: 0, pick: 0, undecided: 0, missing: 0, photos: 0, videos: 0, videoBytes: 0 });

/** How many of a group of files are picked, rejected and so on. "?" entries are
 *  counted apart: a reject on a file that is already gone is nothing to delete. */
class Tally {
  constructor(
    private items: MediaItem[],
    private open: readonly string[],
    private subfolders: boolean,
  ) {}
  n = $derived.by(() => {
    const n = none();
    for (const i of this.items) {
      if (i.missing) n.missing++;
      else if (i.flag === "reject") {
        n.reject++;
        const as = deletedAs(i, this.open, this.subfolders);
        if (as) n[as]++;
        if (as === "videos") n.videoBytes += i.size;
      }
      else if (i.flag === "pick") n.pick++;
      else if (!i.flag) n.undecided++;
    }
    return n;
  });
}

/** The folder in groups that are counted on their own, so that a pick or a
 *  reject recounts a few hundred files and not all of them (with 20,000 open,
 *  each press of X cost a tenth of a second). `open`: the folders it is. */
export function tallies(items: MediaItem[], open: readonly string[], subfolders: boolean): Tally[] {
  const out: Tally[] = [];
  for (let i = 0; i < items.length; i += 400) out.push(new Tally(items.slice(i, i + 400), open, subfolders));
  return out;
}

export function sum(parts: Tally[]) {
  const all = none();
  for (const { n } of parts) for (const k of Object.keys(all) as (keyof typeof all)[]) all[k] += n[k];
  return all;
}
