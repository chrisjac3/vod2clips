import { describe, expect, it } from 'vitest';

import { DUCKED, duckGain, musicAt, speech, startsIn } from './mix';

const word = (start: number, end: number) => ({ start, end, word: ' x' });

describe('the mix in the monitor', () => {
  it('knows when someone speaks in the output, without the cuts', () => {
    const words = [word(101, 102), word(102, 103), word(105, 106), word(111, 112)];
    const kept: [number, number][] = [
      [100, 104],
      [110, 120],
    ];
    expect(speech(words, kept)).toEqual([
      [1, 3],
      [5, 6],
    ]);
  });

  it('lowers the music under speech and brings it back after', () => {
    const spans: [number, number][] = [[1, 3]];
    expect(duckGain(spans, 0.5)).toBe(1);
    expect(duckGain(spans, 2)).toBe(DUCKED);
    expect(duckGain(spans, 3.3)).toBeCloseTo((1 + DUCKED) / 2);
    expect(duckGain(spans, 4)).toBe(1);
    expect(duckGain([], 4)).toBe(1);
  });

  it('starts the music in the track and loops it', () => {
    expect(musicAt(20, 5, 180)).toBe(25);
    expect(musicAt(20, 5, 24)).toBe(1);
    expect(musicAt(20, 5, NaN)).toBe(25); // length not known yet
  });

  it('finds each effect once', () => {
    const fx = [{ at: 0 }, { at: 5 }];
    expect(startsIn(fx, -0.001, 0.02)).toEqual([{ at: 0 }]);
    expect(startsIn(fx, 4.98, 5)).toEqual([{ at: 5 }]);
    expect(startsIn(fx, 5, 5.02)).toEqual([]);
  });
});
