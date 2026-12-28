import { describe, expect, it } from 'vitest';

import type { ReviewWord } from '../../api';
import { looksOf, segments, setLook, type SegmentEdit } from './segments';
import { cutWords, fillers, isCut, outputWords, restoreWords, runs, wordRange } from './words';

/** One word every half second, without pauses. */
const words = (text: string, from = 10, step = 0.5): ReviewWord[] =>
  text
    .split(' ')
    .map((w, i) => ({ start: from + i * step, end: from + (i + 1) * step, word: ` ${w}` }));
const edit: SegmentEdit = { start: 8, end: 20, removed: [], splits: [] };

describe('the words in the output', () => {
  const list = words('a b c d'); // 10, 10.5, 11, 11.5
  const at = (kept: [number, number][]) =>
    outputWords(list, kept).map((w) => [w.word.trim(), w.start, w.end]);

  it('leaves out words cut away and moves the ones after them', () => {
    expect(
      at([
        [10, 10.5],
        [11, 12],
      ]),
    ).toEqual([
      ['a', 0, 0.5],
      ['c', 0.5, 1],
      ['d', 1, 1.5],
    ]);
  });

  it('drops a word that starts in a cut and ends one with its piece', () => {
    expect(
      at([
        [10, 10.7],
        [11.2, 12],
      ]),
    ).toEqual(
      [
        ['a', 0, 0.5],
        ['b', 0.5, 0.7],
        ['d', 1, 1.5],
      ].map(([w, a, b]) => [w, expect.closeTo(Number(a)), expect.closeTo(Number(b))]),
    );
  });

  it('keeps a word running into a clip without cuts', () => {
    expect(at([[10.2, 11]])).toEqual([
      ['a', 0, expect.closeTo(0.3)],
      ['b', expect.closeTo(0.3), expect.closeTo(0.8)],
    ]);
  });
});

describe('the range of words', () => {
  it('is exactly theirs between other words', () => {
    expect(wordRange(words('a b c d e'), 1, 3)).toEqual([10.5, 12]);
  });

  it('takes a little of the pause around them, never another word', () => {
    const list = [
      { start: 10, end: 10.5, word: 'a' },
      { start: 11, end: 11.5, word: 'b' },
      { start: 11.52, end: 12, word: 'c' },
    ];
    expect(wordRange(list, 1, 1)).toEqual([10.95, 11.52]);
  });

  it('grows into the pause for a short word, and is null without room', () => {
    const list = (gap: number) => [
      { start: 10, end: 10.5, word: 'a' },
      { start: 10.5, end: 10.6, word: 'b' },
      { start: 10.6 + gap, end: 12, word: 'c' },
    ];
    const [from, to] = wordRange(list(0.5), 1, 1) ?? [0, 0];
    expect(from).toBeCloseTo(10.5);
    expect(to).toBeCloseTo(10.7);
    expect(wordRange(list(0), 1, 1)).toBeNull();
  });

  it('groups neighbours', () => {
    expect(runs([5, 2, 3, 3])).toEqual([
      [2, 3],
      [5, 5],
    ]);
  });
});

describe('cutting words', () => {
  const list = words('a b c d e f');

  it('removes exactly the range of three words, and restoring brings it back', () => {
    const cut = cutWords(edit, list, [1, 2, 3]);
    expect(cut).toEqual({ ...edit, removed: [[10.5, 12]] });
    expect(list.map((w) => isCut(segments(cut), w))).toEqual([
      false,
      true,
      true,
      true,
      false,
      false,
    ]);
    expect(restoreWords(cut, list, [1, 2, 3])).toEqual(edit);
    expect(restoreWords(cut, list, [2]).removed).toEqual([
      [10.5, 11],
      [11.5, 12],
    ]);
  });

  it('words cut one after another make one gap', () => {
    const once = cutWords(edit, list, [1]);
    expect(cutWords(once, list, [2]).removed).toEqual([[10.5, 11.5]]);
  });

  it('drops a short pause that is left between two cuts', () => {
    const pause = [
      { start: 10, end: 10.5, word: 'a' },
      { start: 10.7, end: 11, word: 'b' },
      { start: 11.2, end: 11.5, word: 'c' },
      { start: 11.7, end: 12, word: 'd' },
    ];
    const cut = cutWords(cutWords(edit, pause, [1]), pause, [2]);
    expect(cut.removed).toHaveLength(1);
  });

  it('moves the start at the edge of the clip, and never removes everything', () => {
    const tight = { ...edit, start: 10, end: 13 };
    const cut = cutWords(tight, list, [0]);
    expect(cut).toEqual({ ...tight, start: 10.5 });
    expect(restoreWords(cut, list, [0]).start).toBeCloseTo(9.95);
    expect(cutWords(tight, list, [0, 1, 2, 3, 4, 5])).toBe(tight);
  });

  it('keeps the layouts', () => {
    const two = setLook({ ...edit, splits: [11] }, [1], { layout: 'crop' });
    const cut = cutWords(two, list, [1, 2]);
    expect(segments(cut)).toEqual([
      [8, 10.5],
      [11.5, 20],
    ]);
    expect(looksOf(cut).map((l) => l.layout)).toEqual([undefined, 'crop']);
    const back = restoreWords(cut, list, [1, 2]);
    expect(looksOf(back).map((l) => l.layout)).toEqual([undefined, 'crop']);
    expect(back.removed).toEqual([]);
  });
});

it('filler words depend on the language', () => {
  const list = words('Ähm, um zehn uh hmm. Er');
  expect(fillers(list, 'de')).toEqual([0, 4]);
  expect(fillers(list, 'en')).toEqual([1, 3, 4]);
  expect(fillers(list, '')).toEqual([4]);
});
