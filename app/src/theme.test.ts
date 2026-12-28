import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Vitest stubs CSS imports, so the file is read directly (tests run from the repo root).
const css = readFileSync(resolve(process.cwd(), 'app/src/app.css'), 'utf8');

const tokens = Object.fromEntries(
  [...css.matchAll(/--color-([\w-]+):\s*(#[0-9a-f]{6})/gi)].map((m) => [m[1], m[2]]),
);

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

const surfaces = ['canvas', 'surface', 'surface-2', 'popup']; // from back to front
const textOnSurfaces = ['fg', 'fg-muted', 'accent-text', 'success', 'warning', 'danger'];
const pairs: [string, string][] = [
  ...textOnSurfaces.flatMap((fg) => surfaces.map((bg): [string, string] => [fg, bg])),
  ['accent-fg', 'accent'],
];

describe('design tokens', () => {
  it('computes known contrast ratios', () => {
    expect(contrast('#ffffff', '#000000')).toBeCloseTo(21, 5);
    expect(contrast('#767676', '#ffffff')).toBeCloseTo(4.54, 2);
  });

  it.each(pairs)('%s on %s meets WCAG AA (4.5:1)', (fg, bg) => {
    expect(tokens[fg], fg).toBeDefined();
    expect(tokens[bg], bg).toBeDefined();
    expect(contrast(tokens[fg] ?? '', tokens[bg] ?? '')).toBeGreaterThanOrEqual(4.5);
  });

  it('gets lighter from back to front', () => {
    const steps = surfaces.map((name) => luminance(tokens[name] ?? ''));
    expect(steps).toEqual([...steps].sort((a, b) => a - b));
    expect(new Set(steps).size).toBe(surfaces.length);
  });

  it('keeps exactly one accent hue', () => {
    expect(Object.keys(tokens).filter((k) => k.startsWith('accent') && k !== 'accent-fg')).toEqual([
      'accent',
      'accent-text',
    ]);
  });
});
