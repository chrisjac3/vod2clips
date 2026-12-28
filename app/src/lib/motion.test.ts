import { afterEach, describe, expect, it, vi } from 'vitest';

import { slideX } from './motion';

const reduced = (matches: boolean) => vi.stubGlobal('matchMedia', () => ({ matches }));
const node = document.createElement('div');

afterEach(() => vi.unstubAllGlobals());

describe('slideX', () => {
  it('comes from the given side', () => {
    reduced(false);
    expect(slideX(node, { side: 1 }).css?.(0, 1)).toBe('transform: translateX(100%)');
    expect(slideX(node, { side: -1 }).css?.(0, 1)).toBe('transform: translateX(-100%)');
    expect(slideX(node, { side: 1 }).css?.(1, 0)).toBe('transform: translateX(0%)');
  });

  it('does not move with reduced motion', () => {
    reduced(true);
    expect(slideX(node, { side: 1 })).toEqual({ duration: 0 });
  });
});
