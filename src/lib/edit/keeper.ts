// Is the open film safe on disk? Only this decides it, and only from a save that
// came back: not from one that was sent, is on its way or failed. Nothing may
// close, replace or leave a film without asking here (`settle`), or without
// putting it by (`put`), where the next start and the next opening find it.

/** A film as it goes into its file. */
export type Doc = {
  id: string;
  json: string;
  /** What would be lost: the edit itself (every change is a new object) and the
   *  name. Where you are in the film may be a moment old. */
  core: readonly unknown[];
};
const same = (a: Doc, b: Doc) => a.id === b.id && a.core.length === b.core.length && a.core.every((x, i) => x === b.core[i]);

export type KeeperIo = {
  save: (id: string, json: string) => Promise<void>;
  /** Leave it where the next start finds it. False: that didn't work either. */
  put: (d: Doc) => boolean;
  wait: (ms: number) => Promise<void>;
  /** It is in its file. `newest`: so what was put by of it isn't needed any more. */
  done: (d: Doc, newest: boolean) => void;
  /** It isn't, after all the tries. `open`: it is still the film in the window. */
  failed: (d: Doc, why: unknown, open: boolean) => void;
};

/** A save that fails is tried again quietly for a few seconds (the disk is busy, a
 *  virus scanner has the file), like the marks in the library (saves.svelte.ts). */
export const PAUSES = [300, 700, 1500, 2500];

export class Keeper {
  /** The last one a save came back from. */
  private inFile: Doc | null = null;
  /** The newest that was sent, unless it failed. */
  private sent: Doc | null = null;
  /** Which film is open. */
  private open: string | null = null;
  private line: Promise<void> = Promise.resolve();

  constructor(private io: KeeperIo) {}

  /** Another film is in the window now. Of this one nothing is known to be kept. */
  begin(id: string) {
    this.open = id;
    this.inFile = null;
    this.sent = null;
  }
  /** Would nothing be lost if `now` went away? (null: there is nothing to keep.) */
  safe(now: Doc | null): boolean {
    return !now || (!!this.inFile && same(now, this.inFile));
  }
  /** Is exactly this in the file, down to where you are in it? */
  exact(now: Doc | null): boolean {
    return !now || (this.inFile?.id === now.id && this.inFile.json === now.json);
  }
  /** When everything sent so far has come back, one way or the other. */
  get idle(): Promise<void> {
    return this.line;
  }

  keep(d: Doc | null): Promise<void> {
    if (!d || (this.sent?.id === d.id && this.sent.json === d.json)) return this.line;
    this.sent = d;
    return (this.line = this.line.then(() => this.write(d)));
  }
  private async write(d: Doc) {
    for (let i = 0; ; i++) {
      try {
        await this.io.save(d.id, d.json);
        break;
      } catch (why) {
        // A newer one of the same film is waiting behind this: that is the one to save.
        if (this.open === d.id && this.sent && this.sent !== d) return;
        if (i < PAUSES.length) {
          await this.io.wait(PAUSES[i]);
          continue;
        }
        const open = this.open === d.id;
        if (open) this.sent = null; // the same text is sent again the next time
        else this.io.put(d);
        this.io.failed(d, why, open);
        return;
      }
    }
    if (this.open === d.id) this.inFile = d;
    try {
      this.io.done(d, this.sent === null || this.sent === d || this.sent.id !== d.id);
    } catch {
      /* the line goes on: the film is in its file */
    }
  }

  /** Before a film is left: get what `now` says into its file. False = it isn't
   *  there, so the film has to stay. */
  async settle(now: () => Doc | null): Promise<boolean> {
    for (let i = 0; i < 4; i++) {
      const d = now();
      if (i && this.safe(d)) return true;
      await this.keep(d);
      // It failed: not the same few seconds all over again.
      if (d && this.sent === null) break;
    }
    return this.safe(now());
  }
  /** The window is going away, or its film: what isn't in its file is put by. */
  leave(now: Doc | null): boolean {
    return this.exact(now) || this.io.put(now!);
  }
}
