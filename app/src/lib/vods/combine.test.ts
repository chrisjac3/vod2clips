import { describe, expect, it } from 'vitest';

import type { ReviewClip } from '../api';
import { combination, keptParts, partsOf } from './combine';

const clip = (start: number, end: number, more: Partial<ReviewClip> = {}) =>
  ({ start, end, ...more }) as ReviewClip;

describe('combining clips (#555)', () => {
  it('counts what is kept, and overlaps once', () => {
    const cut = clip(100, 130, { removed: [[110, 115]] });
    expect(keptParts(cut)).toEqual([
      [100, 110],
      [115, 130],
    ]);
    expect(combination([clip(300, 320), cut])).toEqual({ seconds: 45, first: 1, problem: null });
    expect(combination([clip(0, 30), clip(20, 50), clip(5, 10)]).seconds).toBe(50);
  });

  it('refuses clips too far apart or too long together', () => {
    expect(combination([clip(0, 30), clip(870, 900)]).problem).toBeNull();
    expect(combination([clip(0, 30), clip(880, 910)]).problem).toBe('far');
    expect(combination([clip(0, 400), clip(400, 800)]).problem).toBe('long');
  });

  it('knows which clips are part of a combined one, also of a nested one', () => {
    const all = [
      clip(0, 10, { discarded: true }),
      clip(20, 30, { discarded: true }),
      clip(40, 50, { discarded: true }),
      clip(0, 30, { combined_from: [1, 2], discarded: true }),
      clip(0, 50, { combined_from: [3, 4] }),
    ];
    expect([...partsOf(all)].sort()).toEqual([
      [0, 4],
      [1, 4],
      [2, 5],
      [3, 5],
    ]);
    all[4] = clip(0, 50, { combined_from: [3, 4], discarded: true }); // taken apart
    expect([...partsOf(all)]).toEqual([]);
  });
});
