// The timeline's view (#302): zoom around a point, the ruler's tick step, and the visible range.

import { FRAME } from './segments';

/** Tick steps in seconds, from one frame up. */
const STEPS = [
  FRAME,
  2 * FRAME,
  5 * FRAME,
  10 * FRAME,
  0.5,
  1,
  2,
  5,
  10,
  15,
  30,
  60,
  120,
  300,
  600,
];

/** The tick step for `seconds` in view: about ten labelled ticks at most. */
export function tickStep(seconds: number): number {
  return STEPS.find((n) => seconds / n <= 10) ?? 600;
}

/** Ticks on the `step` grid from `a` to `b`. */
export function ticksIn(a: number, b: number, step: number): number[] {
  const first = Math.ceil(a / step - 1e-9);
  const last = Math.floor(b / step + 1e-9);
  return Array.from({ length: Math.max(0, last - first + 1) }, (_, i) => (first + i) * step);
}

/** A tick's label: `m:ss`, with the frame (`m:ss f12`) below a second. */
export function tickLabel(s: number, step: number): string {
  const whole = Math.floor(s + 1e-6);
  const m = Math.floor(whole / 60);
  const ss = String(whole % 60).padStart(2, '0');
  const clock =
    m >= 60 ? `${Math.floor(m / 60)}:${String(m % 60).padStart(2, '0')}:${ss}` : `${m}:${ss}`;
  if (step >= 1) return clock;
  const frame = Math.round((s - whole) / FRAME);
  return frame ? `${clock} f${frame}` : clock;
}

/** Highest zoom: at least `pxPerSecond` pixels per second of the timeline. */
export function maxZoom(seconds: number, viewWidth: number, pxPerSecond = 120): number {
  if (viewWidth <= 0) return 8;
  return Math.max(8, (pxPerSecond * seconds) / viewWidth);
}

/**
 * The scroll position after zooming from `zoom` to `next` so the time under `x` (pixels from the
 * view's left edge) stays under it.
 */
export function zoomScroll(
  zoom: number,
  next: number,
  x: number,
  scrollLeft: number,
  viewWidth: number,
): number {
  const share = (scrollLeft + x) / (viewWidth * zoom);
  return Math.max(0, share * viewWidth * next - x);
}

/**
 * Zoom and scroll position that show `a`–`b` of a timeline from `from` to `to` with a margin of
 * `margin` of the clip's length on each side.
 */
export function fit(
  a: number,
  b: number,
  from: number,
  to: number,
  viewWidth: number,
  max: number,
  margin = 0.05,
): { zoom: number; scrollLeft: number } {
  const pad = (b - a) * margin;
  const zoom = Math.min(max, Math.max(1, (to - from) / (b - a + 2 * pad)));
  const scrollLeft = Math.max(0, ((a - pad - from) / (to - from)) * viewWidth * zoom);
  return { zoom, scrollLeft };
}

/** The seconds in view: `[first, last]` of a timeline from `from` to `to`. */
export function visible(
  from: number,
  to: number,
  zoom: number,
  scrollLeft: number,
  viewWidth: number,
): [number, number] {
  const total = viewWidth * zoom;
  if (total <= 0) return [from, to];
  const span = to - from;
  return [from + (scrollLeft / total) * span, from + ((scrollLeft + viewWidth) / total) * span];
}
