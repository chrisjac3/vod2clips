import { describe, expect, it } from 'vitest';

import { formatTime, parseTime, retext, wordsText } from './review';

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
});
