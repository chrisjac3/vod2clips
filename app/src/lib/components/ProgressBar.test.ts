import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';

import ProgressBar from './ProgressBar.svelte';

const bar = () => screen.getByRole('progressbar', { name: 'Render' });
const fill = () => bar().firstElementChild as HTMLElement;

describe('ProgressBar', () => {
  it('moves the fill to the percentage', () => {
    render(ProgressBar, { label: 'Render', pct: 41.6 });
    expect(bar()).toHaveAttribute('aria-valuenow', '42');
    expect(fill().style.transform).toBe('translateX(-58.4%)');
  });

  it('keeps the fill inside the track', async () => {
    const { rerender } = render(ProgressBar, { label: 'Render', pct: 120 });
    expect(fill().style.transform).toBe('translateX(0%)');
    await rerender({ pct: -5 });
    expect(fill().style.transform).toBe('translateX(-100%)');
  });

  it('slides forward, but never back', async () => {
    const { rerender } = render(ProgressBar, { label: 'Render', pct: 50 });
    await rerender({ pct: 90 });
    expect(fill()).toHaveClass('transition-transform');
    await rerender({ pct: 10 });
    expect(fill()).not.toHaveClass('transition-transform');
    await rerender({ pct: 20 });
    expect(fill()).toHaveClass('transition-transform');
  });

  it('has no value without a percentage', () => {
    render(ProgressBar, { label: 'Render', pct: null });
    expect(bar()).not.toHaveAttribute('aria-valuenow');
    expect(fill()).toHaveClass('running');
  });
});
