import type { ReviewWord } from '../api';

const round2 = (x: number) => Math.round(x * 100) / 100;

/** `1:02:03.5`, `2:03.5` or `123.5` as seconds; `null` when it is not a time. */
export function parseTime(text: string): number | null {
  const parts = text.trim().split(':');
  if (parts.length > 3 || parts.some((p) => !/^\d+(\.\d+)?$/.test(p))) return null;
  const nums = parts.map(Number);
  if (nums.slice(1).some((n) => n >= 60) || nums.slice(0, -1).some((n) => !Number.isInteger(n))) {
    return null;
  }
  return round2(nums.reduce((total, n) => total * 60 + n, 0));
}

/** Seconds as `m:ss.s`, or `h:mm:ss.s` from an hour on. */
export function formatTime(seconds: number): string {
  const tenths = Math.round(seconds * 10);
  const h = Math.floor(tenths / 36_000);
  const m = Math.floor((tenths % 36_000) / 600);
  const s = ((tenths % 600) / 10).toFixed(1).padStart(4, '0');
  return h ? `${h}:${String(m).padStart(2, '0')}:${s}` : `${m}:${s}`;
}

/** The subtitle words as one editable text. */
export function wordsText(words: ReviewWord[]): string {
  return words.map((w) => w.word.trim()).join(' ');
}

/**
 * New subtitle words from edited text. With as many words as before each keeps its timing;
 * otherwise the words are spread evenly over the time the old ones covered (or the clip).
 */
export function retext(
  words: ReviewWord[],
  text: string,
  start: number,
  end: number,
): ReviewWord[] {
  const tokens = text.split(/\s+/).filter(Boolean);
  if (tokens.length === words.length) {
    return words.map((w, i) => ({ ...w, word: ` ${tokens[i]}` }));
  }
  const from = words[0]?.start ?? start;
  const to = words.at(-1)?.end ?? end;
  const step = (to - from) / Math.max(tokens.length, 1);
  return tokens.map((token, i) => ({
    start: round2(from + i * step),
    end: round2(from + (i + 1) * step),
    word: ` ${token}`,
  }));
}
