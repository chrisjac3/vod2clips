// When the hook shows (#313), in seconds of the output: null at the start or the end leaves it at
// the clip's own. By default it stays for the whole clip.

import { toVod, type Piece } from './time';

export type HookTimes = { start: number | null; end: number | null };

/** Shortest time the hook shows. */
export const MIN_HOOK = 0.2;

const round2 = (x: number) => Math.round(x * 100) / 100;

/** The times as numbers in a clip `total` seconds long. */
export function hookSpan(h: HookTimes, total: number): Piece {
  return [Math.min(h.start ?? 0, total), Math.min(h.end ?? total, total)];
}

/** Whether the hook shows at `out` seconds into the output. */
export function hookShows(h: HookTimes, out: number): boolean {
  return out >= (h.start ?? 0) && (h.end === null || out < h.end);
}

function times(start: number, end: number, total: number): HookTimes {
  return {
    start: start > 0.005 ? round2(start) : null,
    end: end < total - 0.005 ? round2(end) : null,
  };
}

/** One edge moved to `to`; it stays inside the clip and off the other edge. */
export function trimHook(
  h: HookTimes,
  edge: 'start' | 'end',
  to: number,
  total: number,
): HookTimes {
  const [a, b] = hookSpan(h, total);
  return edge === 'start'
    ? times(Math.min(Math.max(to, 0), Math.max(0, b - MIN_HOOK)), b, total)
    : times(a, Math.max(Math.min(to, total), a + MIN_HOOK), total);
}

/** The whole hook moved so it starts at `to`, at the same length. */
export function moveHook(h: HookTimes, to: number, total: number): HookTimes {
  const [a, b] = hookSpan(h, total);
  const start = Math.min(Math.max(to, 0), total - (b - a));
  return times(start, start + b - a, total);
}

/** From where to where the hook lies in the VOD, for the timeline. */
export function hookInVod(h: HookTimes, kept: readonly Piece[], total: number): Piece {
  const [a, b] = hookSpan(h, total);
  // The end belongs to the piece before it, not to the start of the next one
  return [toVod(kept, a), toVod(kept, Math.max(0, b - 1e-6)) + 1e-6];
}
