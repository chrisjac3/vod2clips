import { render } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import SwapText from './SwapText.svelte';

const animate = vi.fn(() => ({
  onfinish: null,
}));
const original = Element.prototype.animate;
beforeEach(() => {
  vi.stubGlobal('matchMedia', () => ({ matches: false }));
  Element.prototype.animate = animate as unknown as typeof original;
});
afterEach(() => {
  vi.unstubAllGlobals();
  Element.prototype.animate = original;
  animate.mockClear();
});

const parts = (box: Element) => ({
  read: [...box.querySelectorAll('.swap-text > :not([aria-hidden])')].map((e) => e.textContent),
  copies: [...box.querySelectorAll('.swap-text > [aria-hidden=true]')].map((e) => e.textContent),
});

it('keeps one readable text and one copy of the last one', async () => {
  const { container, rerender } = render(SwapText, { text: 'Remove' });
  expect(animate).not.toHaveBeenCalled();
  await rerender({ text: 'Really remove?' });
  expect(parts(container)).toEqual({ read: ['Really remove?'], copies: ['Remove'] });
  await rerender({ text: 'Remove' });
  expect(parts(container)).toEqual({ read: ['Remove'], copies: ['Really remove?'] });
});

it('moves only the digits that changed', async () => {
  const { container, rerender } = render(SwapText, { text: 'Marked: 19', digits: true });
  await rerender({ text: 'Marked: 119' });
  expect(parts(container)).toEqual({ read: ['Marked: 119'], copies: ['Marked: 119'] });
  const moved = animate.mock.contexts.map((el) => (el as unknown as Element).textContent);
  expect(moved).toEqual(['1', 'Marked: 119']); // the new digit, and the text under the copy
});

it('changes at once with reduced motion', async () => {
  vi.stubGlobal('matchMedia', () => ({ matches: true }));
  const { container, rerender } = render(SwapText, { text: 'a' });
  await rerender({ text: 'b' });
  expect(parts(container)).toEqual({ read: ['b'], copies: [] });
});
