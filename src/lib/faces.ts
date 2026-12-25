// Faces, as the backend tells it (`src-tauri/src/faces/cmds.rs`). All of it stays
// on this computer.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";

/** A person with a name, or a group of faces that look like one person. */
export interface Person {
  id: number;
  name: string | null;
  /** Files on the whole drive. */
  count: number;
  /** The face that stands for them. */
  cover: number | null;
}

export interface FaceCounts {
  files: number;
  done: number;
  failed: number;
  photos_left: number;
  videos_left: number;
  faces: number;
  named: number;
  teachers: number;
  bytes: number;
}

export interface FacesStatus {
  on: boolean;
  paused: boolean;
  /** All of the drive, or only the folders that get opened. */
  whole: boolean;
  /** Only while nobody uses the computer. */
  away: boolean;
  drive: string | null;
  system_drive: boolean;
  /** The networks are on this computer. */
  ready: boolean;
  download_bytes: number;
  counts: FaceCounts;
  learned: { named_files: number; people: number; teachers: number } | null;
  phase: "idle" | "download" | "scan" | "learn" | "look" | "wait" | "gone" | "error" | "";
  why: "battery" | "full-screen" | "graphics" | "busy" | "export" | null;
  done: number;
  total: number;
  left_s: number | null;
  error: string | null;
  device: "gpu" | "cpu" | null;
  fallback: string | null;
}

/** A face in one file. The box is in parts of the upright picture. */
export interface FaceHere {
  id: number;
  x: number;
  y: number;
  w: number;
  h: number;
  /** In a video: the second it's seen best, and when it's on screen. */
  t: number | null;
  spans: [number, number][];
  person: number | null;
  name: string | null;
  thing: boolean;
  said: boolean;
  /** Not sure enough to say: who it might be. */
  maybe: string | null;
}

export interface Asked {
  /** One answer is for all of them (a group). The best one first. */
  faces: number[];
  sim: number;
}
export interface AskRow {
  person: number;
  name: string;
  total: number;
  asked: Asked[];
}

export const facesApi = {
  status: () => invoke<FacesStatus>("faces_status"),
  turnOn: (whole: boolean) => invoke<void>("faces_turn_on", { whole }),
  set: (key: "on" | "paused" | "whole" | "away", value: boolean) => invoke<void>("faces_set", { key, value }),
  learn: (dir: string) => invoke<void>("faces_learn", { dir }),
  import: (file: string) => invoke<number>("faces_import", { file }),
  deleteAll: () => invoke<void>("faces_delete_all"),

  people: () => invoke<Person[]>("faces_people"),
  view: (dirs: string[]) => invoke<Record<string, [number[], number]>>("faces_view", { dirs }),
  inFile: (rel: string) => invoke<FaceHere[]>("faces_in_file", { rel }),
  questions: (each: number) => invoke<AskRow[]>("faces_questions", { each }),
  of: (people: number[], each: number) => invoke<number[][]>("faces_of", { people, each }),
  where: (face: number) => invoke<string | null>("faces_where", { face }),
  pictures: (faces: number[]) =>
    invoke<(string | null)[]>("faces_pictures", { faces }).then((l) => l.map((p) => (p ? convertFileSrc(p) : null))),

  say: (faces: number[], who: { person: number } | { name: string }) =>
    invoke<void>("faces_say", { faces, person: "person" in who ? who.person : null, name: "name" in who ? who.name : null }),
  deny: (faces: number[], person: number) => invoke<void>("faces_deny", { faces, person }),
  unsay: (faces: number[], person: number) => invoke<void>("faces_unsay", { faces, person }),
  notAPerson: (what: { faces: number[] } | { group: number }) =>
    invoke<void>("faces_not_person", { faces: "faces" in what ? what.faces : [], person: "group" in what ? what.group : null }),
  /** Name a group, or rename. A name somebody has already joins the two. */
  name: (person: number, name: string) => invoke<number>("faces_name", { person, name }),
  join: (from: number, into: number) => invoke<void>("faces_join", { from, into }),
  cover: (person: number, face: number) => invoke<void>("faces_cover", { person, face }),

  pickFolder: async (title: string) => {
    const p = await openDialog({ directory: true, title });
    return typeof p === "string" ? p : null;
  },
  pickIndex: async () => {
    const p = await openDialog({ title: "Faces index", filters: [{ name: "Faces index", extensions: ["sqlite"] }] });
    return typeof p === "string" ? p : null;
  },
};
