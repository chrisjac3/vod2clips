import { afterEach, describe, expect, it, vi } from 'vitest';

import { shakeInvalid, slideX, unfold } from './motion';

const reduced = (matches: boolean) => vi.stubGlobal('matchMedia', () => ({ matches }));
const node = document.createElement('div');

afterEach(() => vi.unstubAllGlobals());

describe('shakeInvalid', () => {
  const form = document.createElement('form');
  form.innerHTML = '<input aria-invalid="true" /><input />';
  const shaken = () => {
    const spy = vi.spyOn(Element.prototype, 'animate');
    shakeInvalid(form);
    const moved = [...spy.mock.contexts];
    spy.mockRestore();
    return moved;
  };

  it('moves only the refused fields', () => {
    reduced(false);
    expect(shaken()).toEqual([form.firstElementChild]);
  });

  it('does not move with reduced motion', () => {
    reduced(true);
    expect(shaken()).toEqual([]);
  });
});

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

it('unfold opens at once with reduced motion', () => {
  reduced(true);
  expect(unfold(node)).toEqual({ duration: 0 });
  reduced(false);
  expect(unfold(node).duration).toBe(250);
});
