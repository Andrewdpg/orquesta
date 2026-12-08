/// Pure math of the canvas viewport: the world is drawn with `translate(x, y) scale(k)`.
export interface View { x: number; y: number; k: number }
export interface Size { w: number; h: number }
export interface Rect { x: number; y: number; w: number; h: number }

export const MIN_K = 0.25;
export const MAX_K = 2;

const clampK = (k: number) => Math.min(MAX_K, Math.max(MIN_K, k));

/// Zooms by `factor` keeping the screen point (px, py) over the same world point.
export function zoomAt(v: View, factor: number, px: number, py: number): View {
  const k = clampK(v.k * factor);
  const f = k / v.k;
  return { k, x: px - (px - v.x) * f, y: py - (py - v.y) * f };
}

/// Fits the content in the box, centered. It never magnifies past 1: a short graph stays readable.
/// `floor` is the smallest scale it accepts: below it the graph overflows and starts at the left edge.
export function fit(content: Size, box: Size, pad = 32, floor = MIN_K): View {
  if (!content.w || !content.h || !box.w || !box.h) return { x: 0, y: 0, k: 1 };
  const k = clampK(Math.max(floor, Math.min(1, (box.w - 2 * pad) / content.w, (box.h - 2 * pad) / content.h)));
  const x = content.w * k > box.w - 2 * pad ? pad : (box.w - content.w * k) / 2;
  return { k, x, y: (box.h - content.h * k) / 2 };
}

/// Moves the view so the world point (wx, wy) is at the center of the box.
export function centerOn(v: View, wx: number, wy: number, box: Size): View {
  return { k: v.k, x: box.w / 2 - wx * v.k, y: box.h / 2 - wy * v.k };
}

/// The part of the world the box shows, in world coordinates.
export function visible(v: View, box: Size): Rect {
  return { x: -v.x / v.k, y: -v.y / v.k, w: box.w / v.k, h: box.h / v.k };
}
