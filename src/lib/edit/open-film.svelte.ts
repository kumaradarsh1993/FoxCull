// The open film as the library sees it: its name on a chip, a mark on the files
// it uses, and what adding to it did. The film itself lives in the Edit window.
import { api } from "../api";
import { films, hearFilm, pathKey, tellFilm, type FilmDo, type FilmNow, type FilmSaid } from "./films";

class OpenFilm {
  now = $state.raw<FilmNow | null>(null);
  said = $state.raw<FilmSaid | null>(null);
  #used = $derived(new Set((this.now?.paths ?? []).map(pathKey)));
  #fade: ReturnType<typeof setTimeout> | undefined;

  /** Is this file in the open film? */
  has = (path: string) => this.#used.size > 0 && this.#used.has(pathKey(path));

  say(s: FilmSaid) {
    clearTimeout(this.#fade);
    this.said = s;
    this.#fade = setTimeout(() => (this.said = null), s.can.length ? 12_000 : 5_000);
  }
  hush() {
    clearTimeout(this.#fade);
    this.said = null;
  }
  act(what: FilmDo["do"]) {
    if (this.said) tellFilm("edit", "film-do", { token: this.said.token, do: what });
    this.hush();
  }
  /** To the Edit window, as it is. */
  go = () => {
    this.hush();
    return api.openToolWindow("edit");
  };

  /** Called once, by the library window. */
  listen(): () => void {
    const refresh = async () => {
      const f = await films.now();
      this.now = f && { id: f.id, name: f.name, clips: f.clips, paths: f.paths };
    };
    void refresh();
    let later: ReturnType<typeof setTimeout> | undefined;
    const offs = [
      hearFilm("film-now", (f) => (this.now = f)),
      hearFilm("film-said", (s) => this.say(s)),
      // Its files follow a move even while no Edit window is open to say so.
      hearFilm("film-files-moved", () => {
        clearTimeout(later);
        later = setTimeout(() => void refresh(), 900);
      }),
    ];
    return () => {
      clearTimeout(later);
      offs.forEach((o) => void o.then((off) => off()));
    };
  }
}
export const openFilm = new OpenFilm();
