// The clip as segments on the video track (#301): `start`, `end` and the `removed` ranges; `splits`
// are cut points without a gap, so a split segment can be selected, trimmed or deleted on its own.
// `looks` are the layouts chosen for them (#309). Only clips with a chosen layout are stored as
// `segments` (#306).

import type { ClipSegment } from '../../api';
import { pieces, type Piece } from './time';

/** The layout chosen for a segment; empty: automatic. */
export type Look = Pick<ClipSegment, 'layout' | 'crop'>;
/** A look from VOD second `from` to the next step. */
export type LookStep = Look & { from: number };

export type SegmentEdit = {
  start: number;
  end: number;
  /** Ranges cut out, sorted. */
  removed: Piece[];
  /** Split points inside the kept parts. */
  splits: number[];
  /** The chosen layouts, sorted; the first step starts at 0. None: all automatic. */
  looks?: LookStep[];
};

/** One frame of the 30 fps output: the step of every edge. */
export const FRAME = 1 / 30;
/** Shortest segment, in seconds. */
export const MIN_SEGMENT = 0.2;

const round = (s: number) => Math.round(s / FRAME) * FRAME;
const same = (a: number, b: number) => Math.abs(a - b) < 1e-6;

/** The segments in time order: the kept parts, divided at the split points. */
export function segments(edit: SegmentEdit): Piece[] {
  const out: Piece[] = [];
  for (const [a, b] of pieces(edit.start, edit.end, edit.removed)) {
    let at = a;
    for (const s of [...edit.splits].sort((x, y) => x - y)) {
      if (s > at && s < b) {
        out.push([at, s]);
        at = s;
      }
    }
    out.push([at, b]);
  }
  return out;
}

const lookKey = (l: Look | undefined) => JSON.stringify([l?.layout ?? null, l?.crop ?? null]);

/** The look at VOD second `at`. */
export function lookAt(looks: readonly LookStep[] | undefined, at: number): Look {
  const step = looks?.filter((l) => l.from <= at).at(-1);
  return {
    ...(step?.layout && { layout: step.layout }),
    ...(step?.crop && { crop: step.crop }),
  };
}

/** The look of each segment. */
export function looksOf(edit: SegmentEdit): Look[] {
  return segments(edit).map(([a, b]) => lookAt(edit.looks, (a + b) / 2));
}

/** The looks of `segs` as steps: a segment's look holds up to the next one, so the clip can grow. */
function toSteps(segs: readonly Piece[], looks: readonly Look[]): LookStep[] {
  const out: LookStep[] = [];
  segs.forEach(([a], i) => {
    const look = looks[i] ?? {};
    if (!i || lookKey(look) !== lookKey(out.at(-1))) out.push({ from: i ? a : 0, ...look });
  });
  return out.some((l) => l.layout) ? out : [];
}

/** Gives the segments at `indices` a look; `{}` makes them automatic again. */
export function setLook(edit: SegmentEdit, indices: Iterable<number>, look: Look): SegmentEdit {
  const to = new Set(indices);
  const looks = looksOf(edit).map((l, i) => (to.has(i) ? look : l));
  return { ...edit, looks: toSteps(segments(edit), looks) };
}

/** The segments as they are stored (#306), touching ones with the same look as one. */
export function toStored(edit: SegmentEdit): ClipSegment[] {
  const looks = looksOf(edit);
  const out: ClipSegment[] = [];
  segments(edit).forEach(([start, end], i) => {
    const last = out.at(-1);
    if (last && same(last.end, start) && lookKey(last) === lookKey(looks[i])) last.end = end;
    else out.push({ start, end, ...looks[i] });
  });
  return out;
}

/** Split points and looks of stored segments. */
export function fromStored(segs: readonly ClipSegment[]): { splits: number[]; looks: LookStep[] } {
  const list = segs.map((s): Piece => [s.start, s.end]);
  const { splits, looks } = fromSegments(list, segs) ?? { splits: [], looks: [] };
  return { splits, looks: looks ?? [] };
}

/** The edit for segments in time order: gaps between them are cut out, touching ones split. */
export function fromSegments(
  segs: readonly Piece[],
  looks: readonly Look[] = [],
): SegmentEdit | null {
  const first = segs[0];
  const last = segs.at(-1);
  if (!first || !last) return null;
  const removed: Piece[] = [];
  const splits: number[] = [];
  segs.forEach(([next], i) => {
    const prev = segs[i - 1]?.[1];
    if (prev === undefined) return;
    if (same(prev, next)) splits.push(next);
    else if (next > prev) removed.push([prev, next]);
  });
  const steps = toSteps(
    segs,
    looks.map(({ layout, crop }) => ({ ...(layout && { layout }), ...(crop && { crop }) })),
  );
  return {
    start: first[0],
    end: last[1],
    removed,
    splits,
    ...(steps.length > 0 && { looks: steps }),
  };
}

/** Splits the segment under `at`; unchanged if either part would be shorter than a segment. */
export function split(edit: SegmentEdit, at: number): SegmentEdit {
  const t = round(at);
  const hit = segments(edit).find(([a, b]) => t - a >= MIN_SEGMENT && b - t >= MIN_SEGMENT);
  return hit ? { ...edit, splits: [...edit.splits, t].sort((x, y) => x - y) } : edit;
}

/** Deletes the segments at `indices` and closes the gap; the last segment cannot go. */
export function remove(edit: SegmentEdit, indices: Iterable<number>): SegmentEdit {
  const drop = new Set(indices);
  const kept = <T>(list: T[]) => list.filter((_, i) => !drop.has(i));
  return fromSegments(kept(segments(edit)), kept(looksOf(edit))) ?? edit;
}

/**
 * Moves the `side` edge of segment `i` to `value` (already snapped). It stays a segment long and
 * off its neighbours; the outer edges extend into the source down to `min` and up to `max`.
 */
export function trim(
  edit: SegmentEdit,
  i: number,
  side: 0 | 1,
  value: number,
  [min, max]: [number, number],
): SegmentEdit {
  const segs = segments(edit);
  const seg = segs[i];
  if (!seg) return edit;
  const next: Piece =
    side === 0
      ? [Math.min(Math.max(value, segs[i - 1]?.[1] ?? min), seg[1] - MIN_SEGMENT), seg[1]]
      : [seg[0], Math.max(Math.min(value, segs[i + 1]?.[0] ?? max), seg[0] + MIN_SEGMENT)];
  return (
    fromSegments(
      segs.map((s, k) => (k === i ? next : s)),
      looksOf(edit),
    ) ?? edit
  );
}

/**
 * `value` on the frame grid, or the nearest of `targets` within `tolerance` seconds (playhead,
 * segment edges, word boundaries). `free` turns snapping to targets off (Alt).
 */
export function snap(value: number, targets: readonly number[], tolerance: number, free = false) {
  if (!free) {
    let best: number | null = null;
    for (const t of targets) {
      if (
        Math.abs(t - value) <= tolerance &&
        (best === null || Math.abs(t - value) < Math.abs(best - value))
      )
        best = t;
    }
    if (best !== null) return best;
  }
  return round(value);
}

/**
 * Sets the clip's start to `at` (I): segments before it go, the one under it starts there; before
 * the first segment the clip grows, down to `min`. Unchanged if less than a segment would be left.
 */
export function setIn(edit: SegmentEdit, at: number, min: number): SegmentEdit {
  const t = Math.max(round(at), min);
  const segs = segments(edit);
  const keep = segs.filter(([, b]) => b - t >= MIN_SEGMENT);
  const [first, ...rest] = keep;
  if (!first) return edit;
  const a = t < (segs[0]?.[0] ?? t) ? t : Math.max(first[0], t);
  const looks = looksOf(edit).slice(segs.indexOf(first));
  return fromSegments([[a, first[1]], ...rest], looks) ?? edit;
}

/** Sets the clip's end to `at` (O), the mirror of `setIn`, up to `max`. */
export function setOut(edit: SegmentEdit, at: number, max: number): SegmentEdit {
  const t = Math.min(round(at), max);
  const segs = segments(edit);
  const keep = segs.filter(([a]) => t - a >= MIN_SEGMENT);
  const last = keep.at(-1);
  if (!last) return edit;
  const b = t > (segs.at(-1)?.[1] ?? t) ? t : Math.min(last[1], t);
  return fromSegments([...keep.slice(0, -1), [last[0], b]], looksOf(edit)) ?? edit;
}
