// The core's pause cuts as suggestions (#315). Untouched, the core makes them again by itself;
// after a decision on any of them, the editor stores all cuts and the core plans none.

import type { SegmentEdit } from './segments';
import type { Piece } from './time';

/** Shortest cut the app stores, in seconds. */
const MIN_CUT = 0.2;

const within = (p: Piece, list: readonly Piece[]) =>
  list.some(([a, b]) => p[0] >= a - 1e-6 && p[1] <= b + 1e-6);

/** The suggestions still open: neither accepted (now one of the cuts) nor rejected. */
export function openPauses(
  planned: readonly Piece[],
  removed: readonly Piece[],
  rejected: readonly Piece[],
): Piece[] {
  return planned.filter(
    (p) => p[1] - p[0] >= MIN_CUT && !within(p, removed) && !within(p, rejected),
  );
}

/** The cuts with `pauses` among them, in time order. */
export function withPauses(removed: readonly Piece[], pauses: readonly Piece[]): Piece[] {
  return [...removed, ...pauses].map(([a, b]): Piece => [a, b]).sort((x, y) => x[0] - y[0]);
}

/**
 * After a decision the core plans nothing, so its cuts hold inside `start`–`end` whatever the
 * times are; only the one at the old end goes when the clip grows past it.
 */
export function pausesInside(
  planned: readonly Piece[],
  plannedEnd: number,
  start: number,
  end: number,
): Piece[] {
  return planned.filter(
    ([a, b]) => b > start + 1e-6 && a < end - 1e-6 && (b < plannedEnd - 0.011 || end <= plannedEnd),
  );
}

type Cuttable<T> = { start: number; end: number; removed: Piece[]; effects: T[] };

/** Cuts `pauses` out. One at the clip's start or end moves that edge, and the effects with it. */
export function cutPauses<T extends { at: number }>(
  clip: Cuttable<T>,
  pauses: readonly Piece[],
): Cuttable<T> {
  const start =
    pauses.find(([a, b]) => a <= clip.start + 1e-6 && b > clip.start)?.[1] ?? clip.start;
  const end = pauses.find(([a, b]) => b >= clip.end - 1e-6 && a < clip.end)?.[0] ?? clip.end;
  return {
    start,
    end,
    removed: withPauses(
      clip.removed,
      pauses.filter(([a, b]) => a >= start && b <= end),
    ),
    effects: shiftEffects(clip.effects, start - clip.start),
  };
}

/** The edit as it is stored after a decision: the suggestions still open are cut, as before it. */
export function decidedEdit(edit: SegmentEdit, open: readonly Piece[]): SegmentEdit {
  return { ...edit, removed: withPauses(edit.removed, open) };
}

/** Effects for a clip that starts `by` seconds later; those before its new start go. */
export function shiftEffects<T extends { at: number }>(effects: readonly T[], by: number): T[] {
  if (Math.abs(by) < 1e-6) return [...effects];
  return effects
    .filter((e) => e.at >= by)
    .map((e) => ({ ...e, at: Math.round((e.at - by) * 100) / 100 }));
}
