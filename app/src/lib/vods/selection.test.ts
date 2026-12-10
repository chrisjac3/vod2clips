import { describe, expect, it } from 'vitest';

import { Selection } from './selection';

const order = ['a', 'b', 'c', 'd'];

describe('Selection', () => {
  it('toggles single items and extends ranges from the anchor', () => {
    const s = new Selection();
    expect([...s.toggle(order, 'b')]).toEqual(['b']);
    expect([...s.toggle(order, 'd', true)].sort()).toEqual(['b', 'c', 'd']);
    // A range from the new anchor that ends on a selected item clears it.
    expect([...s.toggle(order, 'c', true)].sort()).toEqual(['b']);
    expect([...s.toggle(order, 'b')]).toEqual([]);
  });

  it('selects all, or none when all are selected', () => {
    const s = new Selection();
    expect(s.toggleAll(order).size).toBe(4);
    expect(s.toggleAll(order).size).toBe(0);
    expect(s.toggleAll([]).size).toBe(0);
  });

  it('forgets items that are no longer listed', () => {
    const s = new Selection();
    s.toggle(order, 'a');
    s.toggle(order, 'c');
    expect([...s.keep(['b', 'c'])]).toEqual(['c']);
    expect(s.anchor).toBe('c');
    s.keep(['b']);
    expect(s.anchor).toBeNull();
  });
});
