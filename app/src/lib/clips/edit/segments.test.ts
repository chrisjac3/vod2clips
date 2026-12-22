import { describe, expect, it } from 'vitest';

import {
  FRAME,
  MIN_SEGMENT,
  fromSegments,
  fromStored,
  looksOf,
  remove,
  segments,
  setIn,
  setLook,
  setOut,
  snap,
  split,
  toStored,
  trim,
  type SegmentEdit,
} from './segments';

const edit = (over: Partial<SegmentEdit> = {}): SegmentEdit => ({
  start: 10,
  end: 40,
  removed: [[20, 25]],
  splits: [],
  ...over,
});

describe('segments', () => {
  it('are the kept parts, divided at the split points', () => {
    expect(segments(edit())).toEqual([
      [10, 20],
      [25, 40],
    ]);
    expect(segments(edit({ splits: [30, 15, 22] }))).toEqual([
      [10, 15],
      [15, 20],
      [25, 30],
      [30, 40],
    ]);
  });

  it('turn back into start, end and cuts', () => {
    const e = edit({ splits: [30] });
    expect(fromSegments(segments(e))).toEqual(e);
    expect(fromSegments([])).toBeNull();
  });
});

describe('split', () => {
  it('splits the segment at the playhead, on the frame grid', () => {
    const e = split(edit(), 30.01);
    expect(e.splits).toEqual([30]);
    expect(segments(e)).toHaveLength(3);
  });

  it('does not split inside a cut or too near an edge', () => {
    expect(split(edit(), 22)).toEqual(edit());
    expect(split(edit(), 10 + MIN_SEGMENT / 2)).toEqual(edit());
    expect(split(edit(), 5)).toEqual(edit());
  });
});

describe('remove', () => {
  it('cuts a middle segment out and closes the gap', () => {
    const e = remove(edit({ splits: [30, 35] }), [2]);
    expect(e).toEqual({
      start: 10,
      end: 40,
      removed: [
        [20, 25],
        [30, 35],
      ],
      splits: [],
    });
  });

  it('moves the clip edge when an outer segment goes', () => {
    expect(remove(edit(), [0])).toEqual({ start: 25, end: 40, removed: [], splits: [] });
    expect(remove(edit({ splits: [30] }), [2])).toEqual({
      start: 10,
      end: 30,
      removed: [[20, 25]],
      splits: [],
    });
  });

  it('joins the cuts on both sides and keeps the last segment', () => {
    const e = edit({
      removed: [
        [15, 18],
        [30, 32],
      ],
    });
    expect(remove(e, [1]).removed).toEqual([[15, 32]]);
    expect(remove(e, [0, 1, 2])).toEqual(e);
  });

  it('gives the same as the old cut tools', () => {
    // A cut from 30 to 35 made with the cut button, and by split, split, delete
    const byCut = {
      start: 10,
      end: 40,
      removed: [
        [20, 25],
        [30, 35],
      ],
    };
    const bySegments = remove(split(split(edit(), 30), 35), [2]);
    expect({ ...bySegments, splits: undefined }).toEqual({ ...byCut, splits: undefined });
  });
});

describe('trim', () => {
  const room: [number, number] = [0, 70];

  it('trims inner edges, opening or closing a cut', () => {
    const e = edit({ splits: [30] });
    expect(trim(e, 2, 0, 32, room).removed).toEqual([
      [20, 25],
      [30, 32],
    ]);
    expect(trim(edit(), 0, 1, 22, room).removed).toEqual([[22, 25]]);
    expect(trim(edit(), 1, 0, 18, room).removed).toEqual([]); // not past the neighbour;
  });

  it('extends the outer edges into the source, up to the margin', () => {
    expect(trim(edit(), 0, 0, 3, room).start).toBe(3);
    expect(trim(edit(), 0, 0, -5, room).start).toBe(0);
    expect(trim(edit(), 1, 1, 90, room).end).toBe(70);
  });

  it('keeps a segment at least MIN_SEGMENT long', () => {
    expect(trim(edit(), 0, 1, 5, room).removed).toEqual([[10 + MIN_SEGMENT, 25]]);
    expect(trim(edit(), 1, 0, 45, room).removed).toEqual([[20, 40 - MIN_SEGMENT]]);
  });
});

describe('snap', () => {
  it('goes to the nearest target in reach, else to the frame grid', () => {
    expect(snap(12.04, [12, 12.1], 0.2)).toBe(12);
    expect(snap(12.08, [12, 12.1], 0.2)).toBe(12.1);
    expect(snap(13.01, [12], 0.2)).toBeCloseTo(13);
    expect(snap(13.01, [12], 0.2) % FRAME).toBeCloseTo(0);
  });

  it('ignores the targets with Alt', () => {
    expect(snap(12.04, [12], 0.2, true)).toBeCloseTo(Math.round(12.04 / FRAME) * FRAME);
  });
});

describe('in and out points (#303)', () => {
  const clip: SegmentEdit = { start: 10, end: 40, removed: [[20, 25]], splits: [30] };

  it('sets the start at the playhead and drops what lies before', () => {
    expect(setIn(clip, 27, 0)).toEqual({ start: 27, end: 40, removed: [], splits: [30] });
    expect(setIn(clip, 15, 0)).toMatchObject({ start: 15, removed: [[20, 25]] });
    // In a cut-out range: the next segment is the start
    expect(setIn(clip, 22, 0)).toMatchObject({ start: 25, removed: [] });
    // Before the clip it grows, down to the limit
    expect(setIn(clip, 5, 8)).toMatchObject({ start: 8, end: 40 });
    // Too close to the end: unchanged
    expect(setIn(clip, 39.9, 0)).toBe(clip);
  });

  it('sets the end at the playhead and drops what lies after', () => {
    expect(setOut(clip, 18, 60)).toEqual({ start: 10, end: 18, removed: [], splits: [] });
    expect(setOut(clip, 35, 60)).toMatchObject({ end: 35, splits: [30] });
    expect(setOut(clip, 50, 45)).toMatchObject({ end: 45 });
    expect(setOut(clip, 10.1, 60)).toBe(clip);
  });
});

describe('looks', () => {
  const layouts = (e: SegmentEdit) => looksOf(e).map((l) => l.layout);
  // [10, 20], [25, 30], [30, 40]
  const three = setLook(edit({ splits: [30] }), [1], { layout: 'fullcam' });

  it('are chosen per segment and can go back to automatic', () => {
    expect(layouts(three)).toEqual([undefined, 'fullcam', undefined]);
    expect(layouts(setLook(three, [0, 2], { layout: 'blur' }))).toEqual([
      'blur',
      'fullcam',
      'blur',
    ]);
    expect(setLook(three, [1], {}).looks).toEqual([]);
  });

  it('stay with their segment through every edit', () => {
    expect(layouts(split(three, 27))).toEqual([undefined, 'fullcam', 'fullcam', undefined]);
    expect(layouts(remove(three, [0]))).toEqual(['fullcam', undefined]);
    // Into the gap before it, past the first segment's old end
    expect(layouts(trim(three, 1, 0, 20, [0, 60]))).toEqual([undefined, 'fullcam', undefined]);
    expect(layouts(setIn(three, 26, 0))).toEqual(['fullcam', undefined]);
    expect(layouts(setOut(three, 28, 60))).toEqual([undefined, 'fullcam']);
    // The start and end typed in the Clip tab
    const ends = setLook(three, [0, 2], { layout: 'crop' });
    expect(layouts({ ...ends, start: 2, end: 55 })).toEqual(['crop', 'fullcam', 'crop']);
  });

  it('are stored as segments and come back', () => {
    const crop = { facecam: { x: 0.75, y: 0, w: 0.25, h: 0.25 } };
    const e = setLook(split(three, 35), [0], { layout: 'split', crop });
    const stored = toStored(e);
    expect(stored).toEqual([
      { start: 10, end: 20, layout: 'split', crop },
      { start: 25, end: 30, layout: 'fullcam' },
      { start: 30, end: 40 },
    ]);
    const { splits, looks } = fromStored(stored);
    expect(splits).toEqual([30]);
    expect(looks).toEqual(e.looks);
    expect(fromStored([])).toEqual({ splits: [], looks: [] });
  });
});
