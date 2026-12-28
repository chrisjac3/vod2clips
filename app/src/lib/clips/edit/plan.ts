// What the core planned or rendered for a clip (#308), for the editor's monitor.

import type { PlanSegment } from '../../api';
import type { Params } from './layout';
import type { Look } from './segments';
import type { Piece } from './time';

/** The layout at VOD second `at`; outside the plan (a cut, a longer clip) the one next to it. */
export function layoutAt(plan: readonly PlanSegment[], at: number): PlanSegment | undefined {
  return plan.filter((s) => s.start <= at).at(-1) ?? plan[0];
}

/** Parameters in 0–1 of the source as pixels. */
export function planPixels(params: PlanSegment['params'], width: number, height: number): Params {
  const out: Params = {};
  if (params.x !== undefined) out.x = params.x * width;
  if (params.w !== undefined) out.w = params.w * width;
  if (params.y !== undefined) out.y = params.y * height;
  if (params.h !== undefined) out.h = params.h * height;
  const g = params.game;
  if (g) out.game = { x: g.x * width, y: g.y * height, w: g.w * width, h: g.h * height };
  return out;
}

/** Parameters in pixels as 0–1 of the source: `planPixels` backwards. */
export function planShares(params: Params, width: number, height: number): PlanSegment['params'] {
  const out: PlanSegment['params'] = {};
  if (params.x !== undefined) out.x = params.x / width;
  if (params.w !== undefined) out.w = params.w / width;
  if (params.y !== undefined) out.y = params.y / height;
  if (params.h !== undefined) out.h = params.h / height;
  const g = params.game;
  if (g) out.game = { x: g.x / width, y: g.y / height, w: g.w / width, h: g.h / height };
  return out;
}

/**
 * The look for a layout chosen at VOD second `at` (#309). With a camera in it, the camera is where
 * the last render found it for this layout, nearest to `at`; before a render the core takes the
 * one from the settings (split) or the middle of the picture (full camera).
 */
export function chooseLook(
  layout: PlanSegment['layout'] | undefined,
  plan: readonly PlanSegment[],
  at: number,
): Look {
  if (!layout) return {};
  if (layout !== 'split' && layout !== 'fullcam') return { layout };
  const away = (s: PlanSegment) => Math.max(s.start - at, at - s.end, 0);
  const found = plan
    .filter((s) => s.layout === layout && s.params.w !== undefined)
    .sort((a, b) => away(a) - away(b))[0]?.params;
  if (!found) return { layout };
  const { x = 0, y = 0, w = 1, h = 1 } = found;
  return { layout, crop: { facecam: { x, y, w, h } } };
}

/** The parameters of a chosen look in pixels, as the render takes them (`_segment_params`). */
export function lookPixels({ layout, crop }: Look, width: number, height: number): Params {
  if (layout === 'fullcam' && !crop?.facecam) {
    const w = Math.min(width, (height * 9) / 16);
    return { x: (width - w) / 2, w };
  }
  return planPixels({ ...crop?.facecam, ...(crop?.game && { game: crop.game }) }, width, height);
}

/** The core's own cuts that still hold for `start`–`end` and lie in it, at least in part. One that reaches the end it was planned
 * for only shortens that clip, so it goes when the times change. */
export function plannedCuts(
  cuts: readonly Piece[],
  planned: { start: number; end: number },
  start: number,
  end: number,
): Piece[] {
  const same = start === planned.start && end === planned.end;
  return cuts.filter(([a, b]) => a < end && b > start && (same || b < planned.end - 0.011));
}
