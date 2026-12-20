// VOD time ↔ output time of an edited clip (#300): the clip is the pieces of `start`–`end` that
// are left after the cuts, played one after another.

/** A range of VOD seconds, `[from, to)`. */
export type Piece = [number, number];

/** Pieces shorter than this (about one frame) are not played. */
const MIN_PIECE = 0.02;

/** The kept pieces of `start`–`end` without `cuts`, in time order. */
export function pieces(start: number, end: number, cuts: readonly Piece[]): Piece[] {
  const out: Piece[] = [];
  let at = start;
  for (const [a, b] of [...cuts].sort((x, y) => x[0] - y[0])) {
    if (b <= at || a >= end) continue;
    if (a - at >= MIN_PIECE) out.push([at, a]);
    at = Math.max(at, b);
  }
  if (end - at >= MIN_PIECE) out.push([at, end]);
  return out;
}

/** Length of the output. */
export function duration(kept: readonly Piece[]): number {
  return kept.reduce((n, [a, b]) => n + (b - a), 0);
}

/** Index of the piece that holds VOD second `at`, or of the next one after it; `-1` past the end. */
export function pieceAt(kept: readonly Piece[], at: number): number {
  return kept.findIndex(([, b]) => at < b);
}

/** Seconds into the output for VOD second `at`; a time inside a cut maps to where the cut is. */
export function toOutput(kept: readonly Piece[], at: number): number {
  let out = 0;
  for (const [a, b] of kept) {
    if (at <= a) return out;
    if (at < b) return out + (at - a);
    out += b - a;
  }
  return out;
}

/** VOD second for `out` seconds into the output; the start of the next piece at a piece edge. */
export function toVod(kept: readonly Piece[], out: number): number {
  let left = Math.max(0, out);
  for (const [a, b] of kept) {
    if (left < b - a) return a + left;
    left -= b - a;
  }
  return kept.at(-1)?.[1] ?? 0;
}
