import { describe, expect, it } from 'vitest';

import {
  dragWord,
  formatTime,
  madeBefore,
  moveWord,
  parseTime,
  retext,
  sameMoment,
  subtitleChunks,
  wordsText,
} from './review';

const words = [
  { start: 10, end: 10.4, word: ' hello' },
  { start: 11, end: 11.5, word: ' world' },
];

describe('review helpers', () => {
  it('reads and writes times', () => {
    expect(parseTime('123.5')).toBe(123.5);
    expect(parseTime('2:03.5')).toBe(123.5);
    expect(parseTime(' 1:02:03 ')).toBe(3723);
    for (const bad of ['', 'x', '1:60', '1.5:00', '1:2:3:4', '-3'])
      expect(parseTime(bad)).toBeNull();
    expect(formatTime(123.46)).toBe('2:03.5');
    expect(formatTime(5)).toBe('0:05.0');
    expect(formatTime(3723)).toBe('1:02:03.0');
    expect(parseTime(formatTime(4000.3))).toBe(4000.3);
  });

  it('keeps word timings when only the spelling changes', () => {
    expect(wordsText(words)).toBe('hello world');
    expect(retext(words, 'Hello  World!', 0, 30)).toEqual([
      { start: 10, end: 10.4, word: ' Hello' },
      { start: 11, end: 11.5, word: ' World!' },
    ]);
  });

  it('spreads a different number of words over the old time', () => {
    expect(retext(words, 'one two three', 0, 30)).toEqual([
      { start: 10, end: 10.5, word: ' one' },
      { start: 10.5, end: 11, word: ' two' },
      { start: 11, end: 11.5, word: ' three' },
    ]);
    expect(retext([], 'new', 20, 30)).toEqual([{ start: 20, end: 30, word: ' new' }]);
    expect(retext(words, '  ', 0, 30)).toEqual([]);
  });

  it('changes only the timing around a split, joined, added or removed word (#131)', () => {
    const w = (start: number, end: number, word: string) => ({ start, end, word: ` ${word}` });
    const four = [w(1, 2, 'a'), w(2, 3, 'bc'), w(3, 4, 'd'), w(5, 6, 'e')];
    expect(retext(four, 'a b c d e', 0, 9)).toEqual([
      four[0],
      w(2, 2.5, 'b'),
      w(2.5, 3, 'c'),
      four[2],
      four[3],
    ]);
    expect(retext(four, 'a bcd e', 0, 9)).toEqual([four[0], w(2, 4, 'bcd'), four[3]]);
    expect(retext(four, 'a bc d new e', 0, 9)).toEqual([
      four[0],
      four[1],
      w(3, 3.5, 'd'),
      w(3.5, 4, 'new'),
      four[3],
    ]);
    expect(retext(four, 'new a bc d e', 0, 9).slice(0, 3)).toEqual([
      w(1, 1.5, 'new'),
      w(1.5, 2, 'a'),
      four[1],
    ]);
    expect(retext(four, 'a d e', 0, 9)).toEqual([four[0], four[2], four[3]]);
  });

  it('groups the words like the render: by number and at pauses over 0.6 s', () => {
    const at = (start: number) => ({ start, end: start + 0.4, word: ' x' });
    const starts = (perChunk: number) =>
      subtitleChunks([at(1), at(1.5), at(2), at(3.5)], perChunk).map((c) => c.map((x) => x.start));
    expect(starts(2)).toEqual([[1, 1.5], [2], [3.5]]);
    expect(starts(8)).toEqual([[1, 1.5, 2], [3.5]]);
    expect(subtitleChunks([], 2)).toEqual([]);
  });

  it('moves the start or end of a word and keeps the order (#131)', () => {
    const clip = { start: 9, end: 12 };
    expect(moveWord(words, 1, 'start', 10.2, clip)).toEqual([
      { start: 10, end: 10.2, word: ' hello' }, // makes room
      { start: 10.2, end: 11.5, word: ' world' },
    ]);
    expect(moveWord(words, 0, 'end', 11.2, clip)[1]).toMatchObject({ start: 11.2, end: 11.5 });
    expect(moveWord(words, 1, 'start', 3, clip)[1]).toMatchObject({ start: 10.05 });
    expect(moveWord(words, 0, 'start', 3, clip)[0]).toMatchObject({ start: 9 });
    expect(moveWord(words, 0, 'start', 11, clip)[0]).toMatchObject({ start: 10.35, end: 10.4 });
    expect(moveWord(words, 1, 'end', 99, clip)[1]).toMatchObject({ end: 12 });
    expect(moveWord(words, 1, 'end', NaN, clip)).toBe(words);
  });
});

describe('dragWord', () => {
  const clip = { start: 10, end: 20 };
  const words = [
    { start: 11, end: 11.5, word: ' a' },
    { start: 11.5, end: 12, word: ' b' },
    { start: 13, end: 13.5, word: ' c' },
  ];
  const times = (w: typeof words) => w.map((x) => [x.start, x.end]);

  it('moves the edge two touching words share as one', () => {
    const right = dragWord(words, 1, 'start', 11.8, clip);
    expect(times(right).slice(0, 2)).toEqual([
      [11, 11.8],
      [11.8, 12],
    ]);
    expect(times(dragWord(right, 0, 'end', 11.3, clip)).slice(0, 2)).toEqual([
      [11, 11.3],
      [11.3, 12],
    ]);
  });

  it('leaves a pause between words alone, and the words given', () => {
    expect(times(dragWord(words, 2, 'start', 13.2, clip))[1]).toEqual([11.5, 12]);
    expect(dragWord(words, 1, 'start', NaN, clip)).toBe(words);
    expect(words[1]).toEqual({ start: 11.5, end: 12, word: ' b' });
  });
});

describe('sameMoment (#328)', () => {
  const at = (start: number, end: number) => ({ start, end });

  it('needs more than half of the shorter clip', () => {
    expect(sameMoment(at(100, 130), at(114, 160))).toBe(true); // 16 of 30 s
    expect(sameMoment(at(100, 130), at(115, 160))).toBe(false); // exactly half
    expect(sameMoment(at(100, 130), at(130, 160))).toBe(false);
    expect(sameMoment(at(100, 130), at(200, 230))).toBe(false);
    expect(sameMoment(at(100, 400), at(150, 160))).toBe(true); // inside
  });

  it('finds the Twitch clip of a moment', () => {
    const moments = [
      { title: 'a', start: 0, end: 30 },
      { title: 'b', start: 100, end: 130 },
    ];
    expect(madeBefore(at(105, 140), moments)?.title).toBe('b');
    expect(madeBefore(at(40, 80), moments)).toBeUndefined();
  });
});
