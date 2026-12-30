import type { ReviewWord, TwitchMoment } from '../api';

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

/** A word without its case and punctuation, so "Hello" and "hello," count as the same word. */
const bare = (word: string) => word.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '') || word;

/** A changed word costs a little more than an added or removed one: of two ways to explain an edit
 * with as many steps, the one that keeps more words wins. */
const [ONE_SIDED, CHANGED] = [4, 5];

/**
 * Which old word each new one is, with as little as possible changed, added and removed in between
 * (edit distance); -1 for a new word.
 */
function sameWords(old: string[], next: string[]): number[] {
  const width = next.length + 1;
  // cost[i * width + j]: what it takes from old word i and new word j to the end
  const cost = new Uint32Array((old.length + 1) * width);
  const at = (i: number, j: number) => cost[i * width + j] ?? 0;
  for (let i = old.length; i >= 0; i--) {
    for (let j = next.length; j >= 0; j--) {
      let least: number;
      if (i === old.length) least = ONE_SIDED * (next.length - j);
      else if (j === next.length) least = ONE_SIDED * (old.length - i);
      else if (old[i] === next[j]) least = at(i + 1, j + 1);
      else
        least = Math.min(
          CHANGED + at(i + 1, j + 1),
          ONE_SIDED + Math.min(at(i + 1, j), at(i, j + 1)),
        );
      cost[i * width + j] = least;
    }
  }
  const same = next.map(() => -1);
  let [i, j] = [0, 0];
  while (i < old.length && j < next.length) {
    if (old[i] === next[j]) same[j++] = i++;
    else if (at(i, j) === CHANGED + at(i + 1, j + 1)) [i, j] = [i + 1, j + 1];
    else if (at(i, j) === ONE_SIDED + at(i + 1, j)) i++;
    else j++;
  }
  return same;
}

/**
 * New subtitle words from edited text. Every word that is still there keeps its timing, however
 * many places were edited (#552). Between two of them, as many words as before keep theirs too;
 * otherwise the new ones share the time of the words they replace (so a word can be split or
 * joined), of the word next to them if they were only added, or of the clip if there was none.
 */
export function retext(
  words: ReviewWord[],
  text: string,
  start: number,
  end: number,
): ReviewWord[] {
  const tokens = text.split(/\s+/).filter(Boolean);
  const same = sameWords(
    words.map((w) => bare(w.word.trim())),
    tokens.map(bare),
  );
  /** Old words and what they became: a kept word on its own, or all that changed between two. */
  const groups: { old: ReviewWord[]; now: string[] }[] = [];
  /** Words added before the first old word; they share its time. */
  let early: string[] = [];
  const add = (old: ReviewWord[], now: string[]) => {
    const last = groups.at(-1);
    if (old.length) {
      groups.push({ old, now: [...early, ...now] });
      early = [];
    } else if (last) last.now.push(...now);
    else early.push(...now);
  };
  let [i, j] = [0, 0];
  same.forEach((k, n) => {
    if (k < 0) return;
    add(words.slice(i, k), tokens.slice(j, n));
    add(words.slice(k, k + 1), tokens.slice(n, n + 1));
    [i, j] = [k + 1, n + 1];
  });
  add(words.slice(i), tokens.slice(j));

  const spread = (now: string[], from: number, to: number) => {
    const step = (to - from) / now.length;
    return now.map((token, n) => ({
      start: round2(from + n * step),
      end: round2(from + (n + 1) * step),
      word: ` ${token}`,
    }));
  };
  if (!groups.length) return spread(early, start, end);
  return groups.flatMap(({ old, now }) => {
    if (old.length !== now.length)
      return spread(now, old[0]?.start ?? start, old.at(-1)?.end ?? end);
    return old.map((w, n) => (w.word.trim() === now[n] ? w : { ...w, word: ` ${now[n]}` }));
  });
}

/** The words shown together, by the same rule as the render (`build_ass` in `render.py`). */
export function subtitleChunks(words: ReviewWord[], perChunk: number): ReviewWord[][] {
  const chunks: ReviewWord[][] = [];
  for (const w of words) {
    const cur = chunks.at(-1);
    const last = cur?.at(-1);
    if (cur && last && cur.length < perChunk && w.start - last.end <= 0.6) cur.push(w);
    else chunks.push([w]);
  }
  return chunks;
}

/** Shortest time a subtitle word is shown, as in the render. */
const MIN_WORD = 0.05;

/**
 * Word `i` with its start or end moved to `to` (seconds in the VOD), within the clip. A word in
 * the way gets shorter, down to `MIN_WORD`; the order of the words never changes.
 */
export function moveWord(
  words: ReviewWord[],
  i: number,
  edge: 'start' | 'end',
  to: number,
  clip: { start: number; end: number },
): ReviewWord[] {
  const out = words.map((w) => ({ ...w }));
  const [word, before, after] = [out[i], out[i - 1], out[i + 1]];
  if (!word || !Number.isFinite(to)) return words;
  const low =
    edge === 'start' ? (before ? before.start + MIN_WORD : clip.start) : word.start + MIN_WORD;
  const high = edge === 'start' ? word.end - MIN_WORD : after ? after.end - MIN_WORD : clip.end;
  if (low > high) return words;
  word[edge] = round2(Math.min(high, Math.max(low, to)));
  if (edge === 'start' && before) before.end = Math.min(before.end, word.start);
  if (edge === 'end' && after) after.start = Math.max(after.start, word.end);
  return out;
}

/** As `moveWord`, but the neighbour's edge comes along where the two words touch (#312). */
export function dragWord(
  words: ReviewWord[],
  i: number,
  edge: 'start' | 'end',
  to: number,
  clip: { start: number; end: number },
): ReviewWord[] {
  const out = moveWord(words, i, edge, to, clip);
  if (out === words) return words;
  const [other, back] = edge === 'start' ? ([i - 1, 'end'] as const) : ([i + 1, 'start'] as const);
  const [was, touched, now, next] = [words[i], words[other], out[i], out[other]];
  if (was && touched && now && next && Math.abs(was[edge] - touched[back]) < 1e-6)
    next[back] = now[edge];
  return out;
}

type Range = { start: number; end: number };

/** Whether two clips show the same moment (#328): more than half of the shorter one is in both. */
export function sameMoment(a: Range, b: Range): boolean {
  const both = Math.min(a.end, b.end) - Math.max(a.start, b.start);
  return both > Math.min(a.end - a.start, b.end - b.start) / 2;
}

/** The Twitch clip the user already made of this moment. */
export function madeBefore(clip: Range, moments: TwitchMoment[]): TwitchMoment | undefined {
  return moments.find((m) => sameMoment(clip, m));
}
