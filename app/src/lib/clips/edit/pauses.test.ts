import { describe, expect, it } from 'vitest';

import {
  cutPauses,
  decidedEdit,
  effectsFrom,
  openPauses,
  pausesInside,
  placeEffects,
  withPauses,
} from './pauses';
import { toStored } from './segments';
import type { Piece } from './time';

const planned: Piece[] = [
  [12, 13],
  [15, 16.5],
  [20, 21],
];

describe('pause suggestions', () => {
  it('leaves out what was accepted or rejected', () => {
    expect(openPauses(planned, [], [])).toEqual(planned);
    expect(openPauses(planned, withPauses([], [[12, 13]]), [[20, 21]])).toEqual([[15, 16.5]]);
    expect(openPauses(planned, [[14, 17]], [])).toEqual([planned[0], planned[2]]); // cut by hand
  });

  it('stores a clip with one pause kept and the open ones cut', () => {
    const edit = { start: 10, end: 30, removed: withPauses([], [[12, 13]]), splits: [] };
    const open = openPauses(planned, edit.removed, [[15, 16.5]]);
    expect(toStored(decidedEdit(edit, open))).toEqual([
      { start: 10, end: 12 },
      { start: 13, end: 20 },
      { start: 21, end: 30 },
    ]);
  });

  it('keeps the effects on their moment, also one before the start (#440)', () => {
    const placed = placeEffects([{ at: 1 }, { at: 4 }], 10);
    expect(effectsFrom(placed, 10)).toEqual([{ at: 1 }, { at: 4 }]);
    expect(effectsFrom(placed, 11.25)).toEqual([{ at: 2.75 }]);
    // Edited while the first is not heard: it is still there when the start moves back
    const edited = placeEffects([{ at: 5 }], 12, placed);
    expect(effectsFrom(edited, 10)).toEqual([{ at: 1 }, { at: 7 }]);
  });

  it('moves the edge for a pause at the start or end', () => {
    const clip = { start: 10, end: 30, removed: [] };
    const pauses: Piece[] = [
      [10, 12],
      [15, 16],
      [28, 30],
    ];
    const cut = cutPauses(clip, pauses);
    expect(cut).toEqual({ start: 12, end: 28, removed: [[15, 16]] });
    expect(openPauses(pausesInside(pauses, 30, cut.start, cut.end), cut.removed, [])).toEqual([]);
  });

  it('keeps the other suggestions after a decision when an edge moves', () => {
    const pauses: Piece[] = [
      [10, 12],
      [28, 30],
    ];
    expect(pausesInside(pauses, 30, 12, 30)).toEqual([[28, 30]]);
    expect(pausesInside(pauses, 30, 12, 35)).toEqual([]);
  });
});
