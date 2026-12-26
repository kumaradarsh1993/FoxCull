// A crop to another shape, over a picture that is shown whole: which part of it
// is kept. Used where a frame is placed on a video (CropFrame.svelte), with the
// same sums as the export (`build_video_filter` and clips.rs in Rust).

/** Edit's way of saying it: a place in the room there is (0 = far left or top,
 *  1 = far right or bottom), and how far it is zoomed in. */
export interface Crop {
  cropX: number;
  cropY: number;
  zoom: number;
}
/** A part's way: the middle of the frame, in parts of the picture. It means the
 *  same spot whatever the shape. */
export interface Middle {
  x: number;
  y: number;
  zoom: number;
}
export interface Size {
  w: number;
  h: number;
}

export const MAX_ZOOM = 4;
export const CENTRE: Middle = { x: 0.5, y: 0.5, zoom: 1 };
const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));

/** How much of the picture the frame covers, in parts of its width and height. */
export function share(zoom: number, pic: Size, aspect: number): Size {
  const w = Math.min(pic.w, pic.h * aspect) / clamp(zoom, 1, MAX_ZOOM);
  return { w: w / pic.w, h: w / aspect / pic.h };
}

/** The frame on the picture: left, top, width and height, in parts of it. */
export function rectOf(c: Crop, pic: Size, aspect: number): { x: number; y: number; w: number; h: number } {
  const s = share(c.zoom, pic, aspect);
  return { x: (1 - s.w) * clamp(c.cropX, 0, 1), y: (1 - s.h) * clamp(c.cropY, 0, 1), w: s.w, h: s.h };
}

/** With no room to move, the place says nothing: the middle. */
const place = (mid: number, part: number) => (1 - part < 1e-4 ? 0.5 : clamp((mid - part / 2) / (1 - part), 0, 1));

export function cropOf(m: Middle, pic: Size, aspect: number): Crop {
  const s = share(m.zoom, pic, aspect);
  return { cropX: place(m.x, s.w), cropY: place(m.y, s.h), zoom: clamp(m.zoom, 1, MAX_ZOOM) };
}
export function middleOf(c: Crop, pic: Size, aspect: number): Middle {
  const r = rectOf(c, pic, aspect);
  return { x: r.x + r.w / 2, y: r.y + r.h / 2, zoom: c.zoom };
}
/** Is there anything to choose? Not in an upright clip that stays upright. */
export const hasRoom = (pic: Size, aspect: number) => {
  const s = share(1, pic, aspect);
  return s.w < 0.995 || s.h < 0.995;
};
