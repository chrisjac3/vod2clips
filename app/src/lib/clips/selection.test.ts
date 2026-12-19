import { describe, expect, it } from 'vitest';

import { select } from './selection';

const keys = ['a', 'b', 'c', 'd'];
const plain = { toggle: false, range: false };

describe('gallery selection', () => {
  it('marks one card on a plain click', () => {
    expect(select(keys, new Set(['a', 'b']), 'a', 'c', plain)).toEqual({
      marked: new Set(['c']),
      anchor: 'c',
    });
  });

  it('toggles with Ctrl/Cmd and moves the anchor', () => {
    const on = select(keys, new Set(['a']), 'a', 'c', { toggle: true, range: false });
    expect(on).toEqual({ marked: new Set(['a', 'c']), anchor: 'c' });
    const off = select(keys, on.marked, 'c', 'a', { toggle: true, range: false });
    expect(off.marked).toEqual(new Set(['c']));
  });

  it('marks the range from the anchor with Shift, in both directions', () => {
    const shift = { toggle: false, range: true };
    expect(select(keys, new Set(['b']), 'b', 'd', shift).marked).toEqual(new Set(['b', 'c', 'd']));
    expect(select(keys, new Set(['c']), 'c', 'a', shift)).toEqual({
      marked: new Set(['a', 'b', 'c']),
      anchor: 'c',
    });
    const add = select(keys, new Set(['a']), 'c', 'd', { toggle: true, range: true });
    expect(add.marked).toEqual(new Set(['a', 'c', 'd']));
  });

  it('treats Shift without an anchor as a plain click', () => {
    expect(select(keys, new Set(), null, 'b', { toggle: false, range: true }).marked).toEqual(
      new Set(['b']),
    );
  });
});
