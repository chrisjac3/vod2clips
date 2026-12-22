// How the monitor mixes the music under the speech (#314): roughly what `render.add_music` does.

import type { ReviewWord } from '../../api';
import { toOutput, type Piece } from './time';

/**
 * What is left of the music under speech. The render's sidechain compressor starts at 0.03
 * (-30 dB) with a ratio of 3; speech at -14 LUFS is some 16 dB over that, so about 11 dB go.
 */
export const DUCKED = 0.28;
/** Seconds the music takes to come back after a word, as the compressor's release. */
const RELEASE = 0.6;

/** When someone speaks, in seconds of the output, joined where the music would not come back. */
export function speech(words: readonly ReviewWord[], kept: readonly Piece[]): Piece[] {
  const out: Piece[] = [];
  for (const w of words) {
    const [a, b] = [toOutput(kept, w.start), toOutput(kept, w.end)];
    if (b - a < 0.01) continue; // cut out
    const last = out.at(-1);
    if (last && a <= last[1] + 0.05) last[1] = Math.max(last[1], b);
    else out.push([a, b]);
  }
  return out;
}

/** The music's gain, `DUCKED` to 1, at `out` seconds into the output. */
export function duckGain(spans: readonly Piece[], out: number): number {
  const last = spans.filter(([a]) => a <= out).at(-1);
  if (!last) return 1;
  const since = Math.max(0, out - last[1]);
  return DUCKED + (1 - DUCKED) * Math.min(1, since / RELEASE);
}

/** Second of the track heard at `out`; the track starts over when it ends, as in the render. */
export function musicAt(offset: number, out: number, length: number): number {
  const at = offset + out;
  return Number.isFinite(length) && length > 0 ? at % length : at;
}

/** The effects that start after `from` up to `to`, in seconds of the output. */
export function startsIn<T extends { at: number }>(fx: readonly T[], from: number, to: number) {
  return fx.filter((f) => f.at > from && f.at <= to);
}
