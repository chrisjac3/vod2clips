// Cutting the clip by its words (#311): the range a word takes, cutting and restoring it on the
// timeline's segments, and finding filler words.

import type { ReviewWord } from '../../api';
import {
  fromSegments,
  looksOf,
  MIN_SEGMENT,
  segments,
  type Look,
  type SegmentEdit,
} from './segments';
import { toOutput, type Piece } from './time';

/** Seconds of the pause around the words that go with them. */
const PAD = 0.05;
const EPS = 1e-6;

/**
 * The range of the words `first` to `last`: from the start to the end of the words and a little of
 * the pause around them, never into another word. Null if it is shorter than a cut can be, also
 * with the pauses around it.
 */
export function wordRange(words: readonly ReviewWord[], first: number, last: number): Piece | null {
  const [a, b] = [words[first], words[last]];
  if (!a || !b) return null;
  // Not before the word before it ends, nor after the next one starts
  const low = Math.min(a.start, words[first - 1]?.end ?? a.start - PAD);
  const high = Math.max(b.end, words[last + 1]?.start ?? b.end + PAD);
  let from = Math.max(low, a.start - PAD, 0);
  let to = Math.min(high, b.end + PAD);
  const missing = MIN_SEGMENT - (to - from);
  if (missing > 0) {
    to = Math.min(high, to + missing);
    from = Math.max(low, 0, to - MIN_SEGMENT);
  }
  return to - from >= MIN_SEGMENT - EPS ? [from, to] : null;
}

/** Runs of neighbouring numbers: `[2, 3, 5]` is 2–3 and 5–5. */
export function runs(indices: readonly number[]): Piece[] {
  const out: Piece[] = [];
  for (const i of [...new Set(indices)].sort((x, y) => x - y)) {
    const last = out.at(-1);
    if (last && last[1] === i - 1) last[1] = i;
    else out.push([i, i]);
  }
  return out;
}

/** Whether the clip leaves the word out. */
export function isCut(segs: readonly Piece[], w: ReviewWord): boolean {
  const mid = (w.start + w.end) / 2;
  return !segs.some(([a, b]) => mid >= a && mid < b);
}

/**
 * The words that are left in the output, in its seconds, by the same rule as the render (`remap` in
 * `cuts.py`): with cuts, a word belongs to the piece it starts in.
 */
export function outputWords(words: readonly ReviewWord[], kept: readonly Piece[]): ReviewWord[] {
  const stays = (w: ReviewWord) =>
    kept.length < 2
      ? kept.some(([a, b]) => w.end > a && w.start < b)
      : kept.some(([a, b]) => w.start >= a && w.start < b);
  return words
    .filter(stays)
    .map((w) => ({ ...w, start: toOutput(kept, w.start), end: toOutput(kept, w.end) }));
}

type Part = { piece: Piece; look: Look };
const partsOf = (edit: SegmentEdit): Part[] => {
  const looks = looksOf(edit);
  return segments(edit).map((piece, i) => ({ piece, look: looks[i] ?? {} }));
};
const build = (parts: readonly Part[]) =>
  fromSegments(
    parts.map((p) => p.piece),
    parts.map((p) => p.look),
  );

/** Cuts out the words at `indices`; a rest too short for a segment and without a word goes too. */
export function cutWords(
  edit: SegmentEdit,
  words: readonly ReviewWord[],
  indices: readonly number[],
): SegmentEdit {
  const gone = new Set(indices);
  let parts = partsOf(edit);
  for (const [first, last] of runs(indices)) {
    const range = wordRange(words, first, last);
    if (!range) continue;
    const [from, to] = range;
    parts = parts.flatMap(({ piece: [a, b], look }) => {
      if (b <= from || a >= to) return [{ piece: [a, b], look }];
      const rest: Piece[] = [
        [a, from],
        [to, b],
      ];
      return rest
        .filter(
          ([s, e]) =>
            e - s >= MIN_SEGMENT - EPS ||
            (e - s > 0.05 && words.some((w, i) => !gone.has(i) && !isCut([[s, e]], w))),
        )
        .map((piece) => ({ piece, look }));
    });
  }
  return build(parts) ?? edit;
}

/** Puts the words at `indices` back into the clip, with the layout of the segment next to them. */
export function restoreWords(
  edit: SegmentEdit,
  words: readonly ReviewWord[],
  indices: readonly number[],
): SegmentEdit {
  let parts = partsOf(edit);
  for (const [first, last] of runs(indices)) {
    const [a, b] = [words[first], words[last]];
    if (!a || !b) continue;
    let [from, to] = wordRange(words, first, last) ?? [a.start, b.end];
    // A gap left over that is too short for a cut closes
    for (const { piece } of parts) {
      if (piece[1] <= from && from - piece[1] < MIN_SEGMENT - EPS) from = piece[1];
      if (piece[0] >= to && piece[0] - to < MIN_SEGMENT - EPS) to = piece[0];
    }
    // Only what is missing: the segments in between stay as they are
    let at = from;
    const added: Piece[] = [];
    for (const { piece } of parts) {
      if (piece[1] <= at || piece[0] >= to) continue;
      if (piece[0] > at + EPS) added.push([at, piece[0]]);
      at = Math.max(at, piece[1]);
    }
    if (to > at + EPS) added.push([at, to]);
    for (const piece of added) parts = join(parts, piece);
  }
  return build(parts) ?? edit;
}

/** `piece` added to the segment it touches, before it or else after it, or on its own. */
function join(parts: readonly Part[], [from, to]: Piece): Part[] {
  const before = parts.findIndex((p) => Math.abs(p.piece[1] - from) < EPS);
  const after = parts.findIndex((p) => Math.abs(p.piece[0] - to) < EPS);
  const [left, right] = [parts[before], parts[after]];
  if (left && right && JSON.stringify(left.look) === JSON.stringify(right.look)) {
    const whole: Part = { piece: [left.piece[0], right.piece[1]], look: left.look };
    return parts.flatMap((p) => (p === left ? [whole] : p === right ? [] : [p]));
  }
  if (left)
    return parts.map((p) => (p === left ? { ...p, piece: [left.piece[0], to] as Piece } : p));
  if (right)
    return parts.map((p) => (p === right ? { ...p, piece: [from, right.piece[1]] as Piece } : p));
  const near = parts.filter((p) => p.piece[1] <= from).at(-1) ?? parts[0];
  const own: Part = { piece: [from, to], look: near?.look ?? {} };
  return [...parts, own].sort((x, y) => x.piece[0] - y.piece[0]);
}

/** Sounds without a meaning, per language; elsewhere only those that are no word anywhere. */
const FILLERS: Record<string, readonly string[]> = {
  de: ['äh', 'ähh', 'ähm', 'ähhm', 'öh', 'öhm', 'ehm', 'hm', 'hmm', 'hmmm'],
  en: ['uh', 'uhh', 'um', 'umm', 'uhm', 'erm', 'hm', 'hmm', 'hmmm'],
};
const ANYWHERE = ['hm', 'hmm', 'hmmm'];

/** Indices of the filler words. */
export function fillers(words: readonly ReviewWord[], language: string): number[] {
  const list = FILLERS[language.slice(0, 2).toLowerCase()] ?? ANYWHERE;
  return words.flatMap((w, i) =>
    list.includes(w.word.toLowerCase().replace(/[^\p{L}]/gu, '')) ? [i] : [],
  );
}
