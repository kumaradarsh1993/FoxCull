// DEV-ONLY: a made-up set of people for the fake backend (see mock-ipc.ts). It
// remembers answers until the page is loaded again, so naming, joining and the
// "Is this …?" page can be clicked through. Drawn faces, invented names.

type Args = Record<string, any>;
type Emit = (event: string, payload: unknown) => void;
interface MFace {
  id: number;
  file: number;
  person: number | null;
  ask: number | null;
  look: number;
  thing?: boolean;
  said?: boolean;
}

const NAMES = ["Alice", "Bob", "Carol", "Dave with a really rather long family name", "Erin", "Frank", "Grace", "Heidi", "Ivan"];
const HAIR = ["#2b1d14", "#5b3a1e", "#8d5a2b", "#1a1a1d", "#b98a4a", "#6b6b70", "#3a2a3f", "#a3472a", "#d9c9a3"];
const SKIN = ["#f2cfb0", "#d9a77c", "#b97f55", "#8c5a3c", "#f6dcc6"];

function portrait(look: number, id: number): string {
  const tilt = ((id * 37) % 21) - 10;
  const back = `hsl(${(id * 53) % 360},24%,${34 + ((id * 7) % 30)}%)`;
  const hair = HAIR[look % HAIR.length];
  const skin = SKIN[look % SKIN.length];
  const long = look % 3 === 0;
  return (
    "data:image/svg+xml;charset=utf-8," +
    encodeURIComponent(
      `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="256" height="256"><rect width="100" height="100" fill="${back}"/><g transform="rotate(${tilt} 50 60)">${long ? `<ellipse cx="50" cy="58" rx="35" ry="42" fill="${hair}"/>` : ""}<ellipse cx="50" cy="110" rx="42" ry="28" fill="hsl(${look * 67},40%,42%)"/><ellipse cx="50" cy="55" rx="26" ry="32" fill="${skin}"/><path d="M23 50 Q26 18 50 19 Q75 18 77 50 Q64 34 50 35 Q36 34 23 50z" fill="${hair}"/><circle cx="40" cy="54" r="3" fill="#222"/><circle cx="60" cy="54" r="3" fill="#222"/><path d="M40 70 Q50 ${74 + (id % 6)} 60 70" stroke="#7a3b32" stroke-width="2.5" fill="none" stroke-linecap="round"/></g></svg>`,
    )
  );
}

export function mockFaces(filesOf: (dirs: string[]) => { rel: string; path: string; kind: string }[], emit: Emit): Record<string, (a: Args) => unknown> {
  const names = new Map<number, string | null>();
  NAMES.forEach((n, i) => names.set(i + 2, n));
  for (let i = 0; i < 40; i++) names.set(100 + i, null);
  const faces: MFace[] = [];
  const denied = new Set<string>();
  const files = new Map<string, number>();
  const paths: string[] = [];
  let off = localStorage.getItem("mock-faces") === "off";
  let state = { paused: false, whole: true, away: true };
  let learned = true;

  function look(rel: string, path: string): number {
    let i = files.get(rel);
    if (i !== undefined) return i;
    i = files.size;
    files.set(rel, i);
    paths.push(path);
    let x = (i * 2654435761) >>> 0;
    const next = (n: number) => ((x = (x * 1103515245 + 12345) >>> 0) >>> 8) % n;
    const used = new Set<number>();
    for (let k = [0, 1, 1, 2, 2, 3, 5][next(7)]; k > 0; k--) {
      const who = Math.min(next(9), next(9));
      if (used.has(who)) continue;
      used.add(who);
      const kind = next(10);
      const f: MFace = { id: faces.length + 1, file: i, person: null, ask: null, look: who };
      if (kind < 6) f.person = who + 2;
      else if (kind < 8) f.ask = who + 2;
      else {
        const g = next(12);
        f.look = 20 + g;
        f.person = 100 + g;
      }
      faces.push(f);
    }
    return i;
  }
  const changed = () => emit("faces-changed", null);
  const of = (p: number) => faces.filter((f) => f.person === p && !f.thing);
  const byName = (name: string) => [...names].find(([, n]) => n?.toLowerCase() === name.toLowerCase())?.[0];
  const known = (name: string) => {
    let id = byName(name);
    if (id === undefined) names.set((id = 500 + names.size), name);
    return id;
  };
  const put = (ids: number[], p: number) => {
    for (const f of faces) if (ids.includes(f.id)) Object.assign(f, { person: p, ask: null, said: true, thing: false });
    changed();
  };
  const join = (from: number, into: number) => {
    for (const f of faces) {
      if (f.person === from) f.person = into;
      if (f.ask === from) f.ask = into;
    }
    names.delete(from);
  };

  return {
    faces_status: () => {
      const n = files.size;
      return {
        on: !off, ...state, drive: "/Volumes/SD_Card", system_drive: false, ready: !off, download_bytes: off ? 191_354_727 : 0,
        counts: { files: 46_491, done: 20_000 + n, failed: 3, photos_left: off ? 0 : 18_400, videos_left: off ? 0 : 7_982, video_bytes_left: 0, faces: 45_378 + faces.length, named: 18_047, teachers: 2_415, bytes: 48_000_000 },
        learned: learned ? { named_files: 20_877, people: 31, teachers: 2_415, stopped: false } : null,
        phase: off || state.paused ? "idle" : state.away ? "wait" : "look",
        why: state.away ? "busy" : null, done: 20_003 + n, total: 46_491, left_s: 35_000, error: null, device: "gpu", fallback: null,
      };
    },
    faces_turn_on: (a) => {
      off = false;
      state.whole = a.whole;
      localStorage.removeItem("mock-faces");
      changed();
    },
    faces_set: (a) => {
      if (a.key === "on") {
        off = !a.value;
        localStorage.setItem("mock-faces", off ? "off" : "on");
      } else state = { ...state, [a.key]: a.value };
      changed();
    },
    faces_learn: () => ((learned = true), changed()),
    faces_import: () => ((off = false), changed(), 46_491),
    faces_delete_all: () => {
      off = true;
      learned = false;
      localStorage.setItem("mock-faces", "off");
      faces.length = 0;
      files.clear();
      changed();
    },
    faces_people: () =>
      [...names]
        .map(([id, name]) => {
          const l = of(id);
          return { id, name, count: new Set(l.map((f) => f.file)).size, cover: l[0]?.id ?? null };
        })
        .filter((p) => p.count >= (p.name ? 1 : 3))
        .sort((a, b) => Number(!a.name) - Number(!b.name) || b.count - a.count),
    faces_view: (a) => {
      const out: Record<string, [number[], number]> = {};
      for (const f of filesOf(a.dirs)) {
        const i = look(f.rel, f.path);
        const l = faces.filter((x) => x.file === i && !x.thing);
        out[f.rel] = [[...new Set(l.flatMap((x) => (x.person === null ? [] : [x.person])))], l.filter((x) => x.person === null || !names.get(x.person)).length];
      }
      return out;
    },
    faces_in_file: (a) => {
      const i = files.get(a.rel);
      return faces
        .filter((f) => f.file === i)
        .map((f, k) => ({
          id: f.id, x: 0.1 + k * 0.18, y: 0.3, w: 0.12, h: 0.2, t: null, spans: [], person: f.person, name: f.person === null ? null : (names.get(f.person) ?? null),
          thing: !!f.thing, said: !!f.said, maybe: f.ask === null ? null : (names.get(f.ask) ?? null),
        }));
    },
    faces_questions: (a) => {
      const rows = new Map<number, { person: number; name: string; total: number; asked: { faces: number[]; sim: number }[] }>();
      for (const f of faces) {
        if (f.ask === null || f.person !== null || f.thing || denied.has(`${f.id}:${f.ask}`)) continue;
        const r = rows.get(f.ask) ?? { person: f.ask, name: names.get(f.ask) ?? "?", total: 0, asked: [] };
        rows.set(f.ask, r);
        r.total++;
        if (r.asked.length < a.each) r.asked.push({ faces: [f.id], sim: 0.4 });
      }
      return [...rows.values()].sort((x, y) => y.total - x.total);
    },
    faces_of: (a) => a.people.map((p: number) => of(p).slice(0, a.each).map((f) => f.id)),
    faces_where: (a) => paths[faces.find((f) => f.id === a.face)?.file ?? -1] ?? null,
    faces_pictures: async (a) => {
      await new Promise((r) => setTimeout(r, 60));
      return a.faces.map((id: number) => {
        const f = faces.find((x) => x.id === id);
        return f ? portrait(f.look, id) : null;
      });
    },
    faces_say: (a) => put(a.faces, a.person ?? known(a.name)),
    faces_deny: (a) => {
      for (const f of faces)
        if (a.faces.includes(f.id)) {
          denied.add(`${f.id}:${a.person}`);
          if (f.person === a.person) f.person = null;
        }
      changed();
    },
    faces_unsay: (a) => {
      for (const f of faces)
        if (a.faces.includes(f.id)) {
          denied.delete(`${f.id}:${a.person}`);
          Object.assign(f, { person: null, ask: a.person, said: false });
        }
      changed();
    },
    faces_not_person: (a) => {
      for (const f of faces) if (a.faces.includes(f.id) || (a.person !== null && f.person === a.person)) Object.assign(f, { thing: true, person: null, ask: null });
      changed();
    },
    faces_name: (a) => {
      const other = byName(a.name);
      if (other !== undefined && other !== a.person) join(a.person, other);
      else names.set(a.person, a.name);
      changed();
      return other ?? a.person;
    },
    faces_join: (a) => (join(a.from, a.into), changed()),
    faces_cover: () => changed(),
  };
}
