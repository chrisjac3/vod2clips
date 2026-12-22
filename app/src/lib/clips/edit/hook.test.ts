import { describe, expect, it } from 'vitest';

import { hookInVod, hookShows, moveHook, trimHook, type HookTimes } from './hook';

const whole: HookTimes = { start: null, end: null };

describe('the times of the hook', () => {
  it('shows for the whole clip unless set', () => {
    expect([0, 5, 99].every((s) => hookShows(whole, s))).toBe(true);
    const first = { start: null, end: 3 };
    expect([0, 2.9, 3].map((s) => hookShows(first, s))).toEqual([true, true, false]);
    expect(hookShows({ start: 2, end: null }, 1)).toBe(false);
  });

  it('moves the edges, and goes back to the clip’s own', () => {
    const first = trimHook(whole, 'end', 3, 20);
    expect(first).toEqual({ start: null, end: 3 });
    expect(trimHook(first, 'start', 9, 20)).toEqual({ start: 2.8, end: 3 });
    expect(trimHook({ start: 2, end: 3 }, 'end', 0, 20)).toEqual({ start: 2, end: 2.2 });
    expect(trimHook(first, 'end', 25, 20)).toEqual(whole);
  });

  it('moves as a whole inside the clip', () => {
    expect(moveHook({ start: null, end: 3 }, 5, 20)).toEqual({ start: 5, end: 8 });
    expect(moveHook({ start: 5, end: 8 }, 30, 20)).toEqual({ start: 17, end: null });
    expect(moveHook(whole, 5, 20)).toEqual(whole);
  });

  it('lies in the VOD around the cuts', () => {
    const kept: [number, number][] = [
      [100, 103],
      [110, 120],
    ];
    const at = (h: HookTimes) => hookInVod(h, kept, 13).map((s) => Math.round(s * 100) / 100);
    expect(at({ start: null, end: 3 })).toEqual([100, 103]);
    expect(at({ start: 3, end: 5 })).toEqual([110, 112]);
    expect(at(whole)).toEqual([100, 120]);
  });
});
