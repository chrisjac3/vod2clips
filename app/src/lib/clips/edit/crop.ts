// The parts of the source a chosen layout shows (#310), as rectangles in 0–1 of the source frame,
// moved and resized by hand. Their shape is fixed by the area they fill.

import type { CropRect } from '../../api';
import { layoutDraws } from './layout';
import { lookPixels } from './plan';
import type { Look } from './segments';

export type Part = 'facecam' | 'game';
export type Area = { part: Part; rect: CropRect };

/** Smallest width of a rectangle, as a share of the frame. */
export const MIN_WIDTH = 0.05;

const PARTS: Record<string, Part[]> = {
  split: ['facecam', 'game'],
  fullcam: ['facecam'],
  crop: ['game'],
};

const round = (x: number) => Math.round(x * 1e5) / 1e5;
const clamp = (x: number, max: number) => Math.min(Math.max(x, 0), Math.max(0, max));

/** What `look` shows of a source of `width`×`height`: exactly the parts the render draws. */
export function areas(
  look: Look,
  config: Record<string, unknown>,
  width: number,
  height: number,
): Area[] {
  const parts = PARTS[look.layout ?? ''];
  if (!look.layout || !parts) return [];
  const draws = layoutDraws(look.layout, lookPixels(look, width, height), config, width, height);
  return parts.flatMap((part, i) => {
    const src = draws[i]?.src;
    if (!src) return [];
    const [x, y, w, h] = src;
    return [{ part, rect: { x: x / width, y: y / height, w: w / width, h: h / height } }];
  });
}

/** The rectangle moved by shares of the frame; it stays inside. */
export function moveRect(r: CropRect, dx: number, dy: number): CropRect {
  return { ...r, x: clamp(r.x + dx, 1 - r.w), y: clamp(r.y + dy, 1 - r.h) };
}

/** The rectangle `width` wide in the same shape, from its top left corner; it stays inside. */
export function resizeRect(r: CropRect, width: number): CropRect {
  const shape = r.h / r.w;
  const most = Math.min(1 - r.x, (1 - r.y) / shape);
  const w = Math.min(Math.max(width, MIN_WIDTH), most);
  return { ...r, w, h: w * shape };
}

/** The look with one of its parts chosen. */
export function withArea(look: Look, part: Part, r: CropRect): Look {
  const rect = { x: round(r.x), y: round(r.y), w: round(r.w), h: round(r.h) };
  return { ...look, crop: { ...look.crop, [part]: rect } };
}
