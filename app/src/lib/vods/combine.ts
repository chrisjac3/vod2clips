// Several clips of a VOD as one (#555). The app's backend combines them (`review/combine.rs`);
// this says beforehand what comes out.

import type { ReviewClip } from '../api';

/** Longest time from the first start to the last end, and longest combined clip, in seconds. */
export const MAX_SPAN = 900;
export const MAX_KEPT = 600;

type Range = [start: number, end: number];

/** The parts of the VOD a clip shows, without what was cut out by hand. */
export function keptParts(clip: ReviewClip): Range[] {
  if (clip.segments?.length) return clip.segments.map((s) => [s.start, s.end]);
  let parts: Range[] = [[clip.start, clip.end]];
  for (const [a, b] of clip.removed ?? [])
    parts = parts
      .flatMap(([start, end]): Range[] => [
        [start, Math.min(end, a)],
        [Math.max(start, b), end],
      ])
      .filter(([start, end]) => end > start);
  return parts;
}

export type Combination = {
  /** Length of the combined clip; what several clips show counts once. */
  seconds: number;
  /** Position in `clips` of the earliest one: title, hook, caption and music come from it. */
  first: number;
  /** Why they cannot be combined. */
  problem: 'far' | 'long' | null;
};

/** What combining `clips` gives; there must be at least one. */
export function combination(clips: ReviewClip[]): Combination {
  let seconds = 0;
  let until = -Infinity;
  for (const [start, end] of clips.flatMap(keptParts).sort((a, b) => a[0] - b[0])) {
    seconds += Math.max(0, end - Math.max(start, until));
    until = Math.max(until, end);
  }
  const starts = clips.map((c) => c.start);
  const from = Math.min(...starts);
  const span = Math.max(...clips.map((c) => c.end)) - from;
  return {
    seconds,
    first: starts.indexOf(from),
    problem: span > MAX_SPAN ? 'far' : seconds > MAX_KEPT ? 'long' : null,
  };
}

/** For every clip that is part of a combined one in use, the number of that one (from 1). */
export function partsOf(clips: ReviewClip[]): Map<number, number> {
  const parts = new Map<number, number>();
  // A combined clip always comes after its own clips
  for (let i = clips.length - 1; i >= 0; i--) {
    const clip = clips[i];
    if (!clip || (clip.discarded && !parts.has(i))) continue;
    for (const n of clip.combined_from ?? []) parts.set(n - 1, i + 1);
  }
  return parts;
}
