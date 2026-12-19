import { describe, expect, it } from 'vitest';

import { EditHistory } from './history';

describe('EditHistory', () => {
  it('undoes and redoes steps in order', () => {
    const h = new EditHistory({ start: 1 });
    expect(h.canUndo).toBe(false);
    h.record({ start: 2 });
    h.record({ start: 3 });
    expect(h.undo()).toEqual({ start: 2 });
    expect(h.undo()).toEqual({ start: 1 });
    expect(h.undo()).toBeNull();
    expect(h.redo()).toEqual({ start: 2 });
    expect(h.redo()).toEqual({ start: 3 });
    expect(h.redo()).toBeNull();
  });

  it('ignores a record without a change', () => {
    const h = new EditHistory({ start: 1 });
    expect(h.record({ start: 1 })).toBe(false);
    expect(h.canUndo).toBe(false);
  });

  it('joins records of the same group into one step', () => {
    const h = new EditHistory({ start: 1 });
    h.record({ start: 2 }, 'drag 1');
    h.record({ start: 3 }, 'drag 1');
    h.record({ start: 4 }, 'drag 2');
    expect(h.undo()).toEqual({ start: 3 });
    expect(h.undo()).toEqual({ start: 1 });
  });

  it('starts a new step after an undo, even in the same group', () => {
    const h = new EditHistory({ start: 1 });
    h.record({ start: 2 }, 'typing');
    h.undo();
    h.record({ start: 5 }, 'typing');
    expect(h.undo()).toEqual({ start: 1 });
  });

  it('drops the steps to redo when a new step is recorded', () => {
    const h = new EditHistory({ start: 1 });
    h.record({ start: 2 });
    h.undo();
    h.record({ start: 7 });
    expect(h.canRedo).toBe(false);
    expect(h.undo()).toEqual({ start: 1 });
  });

  it('keeps at most `limit` steps and can start again', () => {
    const h = new EditHistory({ n: 0 }, 2);
    for (let n = 1; n <= 4; n++) h.record({ n });
    expect(h.undo()).toEqual({ n: 3 });
    expect(h.undo()).toEqual({ n: 2 });
    expect(h.undo()).toBeNull();
    h.reset({ n: 9 });
    expect(h.canUndo || h.canRedo).toBe(false);
  });
});
