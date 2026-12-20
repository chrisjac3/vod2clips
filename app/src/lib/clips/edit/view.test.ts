import { describe, expect, it } from 'vitest';

import { FRAME } from './segments';
import { fit, maxZoom, tickLabel, tickStep, ticksIn, visible, zoomScroll } from './view';

describe('ticks', () => {
  it('picks a step for about ten ticks, down to single frames', () => {
    expect(tickStep(180)).toBe(30);
    expect(tickStep(90)).toBe(10);
    expect(tickStep(8)).toBe(1);
    expect(tickStep(4)).toBe(0.5);
    expect(tickStep(1)).toBeCloseTo(5 * FRAME);
    expect(tickStep(0.3)).toBeCloseTo(FRAME);
    expect(tickStep(100_000)).toBe(600);
  });

  it('lists the ticks in a range only', () => {
    expect(ticksIn(3, 12, 5)).toEqual([5, 10]);
    expect(ticksIn(10, 10.1, FRAME)).toHaveLength(4);
    expect(ticksIn(5, 4, 1)).toEqual([]);
  });

  it('labels frames below a second', () => {
    expect(tickLabel(65, 5)).toBe('1:05');
    expect(tickLabel(3725, 30)).toBe('1:02:05');
    expect(tickLabel(65 + 12 * FRAME, FRAME)).toBe('1:05 f12');
    expect(tickLabel(66, FRAME)).toBe('1:06');
  });
});

describe('zoom', () => {
  it('reaches at least 100 px per second', () => {
    expect(maxZoom(180, 900)).toBe(24);
    expect(maxZoom(10, 900)).toBe(8);
    expect(maxZoom(180, 0)).toBe(8);
  });

  it('keeps the time under the pointer', () => {
    // 900 px view, 90 s timeline: at zoom 2, scrolled 300 px, the pointer at 150 px is at 450 of
    // 1800 px, a quarter in.
    const scroll = zoomScroll(2, 4, 150, 300, 900);
    expect((scroll + 150) / (900 * 4)).toBeCloseTo(0.25);
    expect(zoomScroll(4, 1, 0, 0, 900)).toBe(0);
  });

  it('fits the clip into the view', () => {
    const { zoom, scrollLeft } = fit(30, 60, 0, 90, 900, 24);
    const [a, b] = visible(0, 90, zoom, scrollLeft, 900);
    expect(a).toBeCloseTo(28.5);
    expect(b).toBeCloseTo(61.5);
    // Never below the whole timeline, never above the highest zoom
    expect(fit(0, 90, 0, 90, 900, 24).zoom).toBe(1);
    expect(fit(10, 10.01, 0, 90, 900, 24).zoom).toBe(24);
  });

  it('knows the seconds in view', () => {
    expect(visible(0, 90, 1, 0, 900)).toEqual([0, 90]);
    expect(visible(0, 90, 2, 900, 900)).toEqual([45, 90]);
    expect(visible(0, 90, 2, 0, 0)).toEqual([0, 90]);
  });
});
