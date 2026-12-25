import type { MediaItem } from "$lib/types";

/** How many of a group of files are picked, rejected and so on. "?" entries are
 *  counted apart: a reject on a file that is already gone is nothing to delete. */
class Tally {
  constructor(private items: MediaItem[]) {}
  n = $derived.by(() => {
    const n = { reject: 0, pick: 0, undecided: 0, missing: 0, rejectVideos: 0, rejectVideoBytes: 0 };
    for (const i of this.items) {
      if (i.missing) n.missing++;
      else if (i.flag === "reject") {
        n.reject++;
        if (i.kind === "video") {
          n.rejectVideos++;
          n.rejectVideoBytes += i.size;
        }
      }
      else if (i.flag === "pick") n.pick++;
      else if (!i.flag) n.undecided++;
    }
    return n;
  });
}

/** The folder in groups that are counted on their own, so that a pick or a
 *  reject recounts a few hundred files and not all of them (with 20,000 open,
 *  each press of X cost a tenth of a second). */
export function tallies(items: MediaItem[]): Tally[] {
  const out: Tally[] = [];
  for (let i = 0; i < items.length; i += 400) out.push(new Tally(items.slice(i, i + 400)));
  return out;
}

export function sum(parts: Tally[]) {
  const all = { reject: 0, pick: 0, undecided: 0, missing: 0, rejectVideos: 0, rejectVideoBytes: 0 };
  for (const { n } of parts) {
    all.reject += n.reject;
    all.pick += n.pick;
    all.undecided += n.undecided;
    all.missing += n.missing;
    all.rejectVideos += n.rejectVideos;
    all.rejectVideoBytes += n.rejectVideoBytes;
  }
  return all;
}
