import { afterEach, describe, expect, it, vi } from 'vitest';

import { isOver } from './file-drop';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('drop position (#514)', () => {
  const box = document.createElement('div');
  box.getBoundingClientRect = () => new DOMRect(100, 100, 200, 100);

  it('counts physical pixels on a scaled Windows display', () => {
    vi.stubGlobal('devicePixelRatio', 1.5);
    expect(isOver(box, { x: 160, y: 160 })).toBe(true);
    expect(isOver(box, { x: 440, y: 290 })).toBe(true);
    expect(isOver(box, { x: 120, y: 120 })).toBe(false);
    expect(isOver(undefined, { x: 160, y: 160 })).toBe(false);
  });

  it('takes the points of macOS as they are', () => {
    vi.stubGlobal('devicePixelRatio', 2);
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Macintosh; Intel Mac)');
    expect(isOver(box, { x: 120, y: 120 })).toBe(true);
    expect(isOver(box, { x: 440, y: 290 })).toBe(false);
  });
});
