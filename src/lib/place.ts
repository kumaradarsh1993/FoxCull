// Your place in a folder when its list changes under you: a filter goes on or
// off, the order changes, the rejects are deleted. The page keeps the active
// photo as a number, and the same number in another list is another photo.

type Has = { readonly path: string };

/** Where to be in `now`, having been at number `at` of `was`: on the same photo;
 *  if that one is gone, on the next that is still there; then on the one before
 *  it. -1 = the two lists have nothing in common. */
export function follow(was: readonly Has[], at: number, now: readonly Has[]): number {
  if (at < 0 || at >= was.length || !now.length) return -1;
  if (now[at]?.path === was[at].path) return at;
  const index = new Map(now.map((x, i) => [x.path, i]));
  for (let i = at; i < was.length; i++) {
    const j = index.get(was[i].path);
    if (j !== undefined) return j;
  }
  for (let i = at - 1; i >= 0; i--) {
    const j = index.get(was[i].path);
    if (j !== undefined) return j;
  }
  return -1;
}
