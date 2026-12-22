// What the core planned or rendered for a clip (#308), for the editor's monitor.

import type { PlanSegment } from '../../api';
import type { Params } from './layout';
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

/** The core's own cuts that still hold for `start`–`end`. One that reaches the end it was planned
 * for only shortens that clip, so it goes when the times change. */
export function plannedCuts(
  cuts: readonly Piece[],
  planned: { start: number; end: number },
  start: number,
  end: number,
): Piece[] {
  const same = start === planned.start && end === planned.end;
  return cuts.filter(([, b]) => same || b < planned.end - 0.011);
}
