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

type Cuttable = { start: number; end: number; removed: Piece[] };

/** Cuts `pauses` out. One at the clip's start or end moves that edge. */
export function cutPauses(clip: Cuttable, pauses: readonly Piece[]): Cuttable {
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
  };
}

/** The edit as it is stored after a decision: the suggestions still open are cut, as before it. */
export function decidedEdit(edit: SegmentEdit, open: readonly Piece[]): SegmentEdit {
  return { ...edit, removed: withPauses(edit.removed, open) };
}

/** Effects placed in VOD seconds as a clip from `start` stores them; earlier ones are not heard. */
export function effectsFrom<T extends { at: number }>(placed: readonly T[], start: number): T[] {
  return placed
    .filter((e) => e.at >= start - 1e-6)
    .map((e) => ({ ...e, at: Math.max(0, Math.round((e.at - start) * 100) / 100) }));
}

/** The other way (#440): `effects` of a clip from `start` in VOD seconds, with those of `placed`
 * before it, which come back when the start is moved back. */
export function placeEffects<T extends { at: number }>(
  effects: readonly T[],
  start: number,
  placed: readonly T[] = [],
): T[] {
  return [
    ...placed.filter((e) => e.at < start - 1e-6),
    ...effects.map((e) => ({ ...e, at: start + Math.max(0, e.at) })),
  ];
}
