import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';

import HookPreview from './HookPreview.svelte';

const base = {
  enabled: true,
  style: 'box',
  size: 80,
  radius: 26,
  pad_x: 30,
  pad_y: 14,
  position: 'above',
  gap: 14,
};
/** Every character is half the font size wide. */
const measure = (line: string, size: number) => line.length * size * 0.5;
const props = {
  splitHeight: 620,
  family: null,
  text: 'Nobody saw that coming',
  label: 'Hook preview',
  offLabel: 'The hook is off',
  measure,
};
const hook = () => screen.getByTestId('hook');
/** CSS lengths in px as numbers, e.g. `2.8px 6px` → [2.8, 6]. */
const px = (value: string) => value.split(' ').map((v) => parseFloat(v));
const close = (value: string, expected: number[]) =>
  px(value).forEach((v, i) => expect(v).toBeCloseTo(expected[i] ?? NaN));

describe('hook preview (#165)', () => {
  it('draws a box above the seam with the padding, corners and size of the settings', () => {
    render(HookPreview, { ...props, title: base });
    expect(hook()).toHaveTextContent('NOBODY SAW THAT COMING');
    // 22 characters × 40 px = 880 px fits into 1080 − 80 − 60 = 940 px
    close(hook().style.fontSize, [80 * 0.2]);
    close(hook().style.top, [(620 - 14) * 0.2]);
    expect(hook().className).toContain('-translate-y-full');
    close(hook().style.borderRadius, [26 * 0.2]);
    close(hook().style.padding, [14 * 0.2, 30 * 0.2]);
    expect(hook().style.background).toContain('rgb(255, 255, 255)');
  });

  it('puts the outline style below the seam without a box', () => {
    render(HookPreview, {
      ...props,
      title: { ...base, style: 'outline', position: 'below', gap: 30 },
    });
    close(hook().style.top, [(620 + 30) * 0.2]);
    expect(hook().className).not.toContain('-translate-y-full');
    expect(hook().style.background).not.toContain('rgb(255, 255, 255)');
    // the outline adds Pillow's 6 px stroke around the text
    close(hook().style.padding, [20 * 0.2, 36 * 0.2]);
  });

  it('shrinks a long hook first and breaks it into two lines at 80 % like the core', () => {
    render(HookPreview, {
      ...props,
      title: { ...base, size: 90 },
      text: 'Er kann die Uhr nicht lesen',
    });
    // 27 characters: at 70 px 945 px > 940, at 68 px it fits
    close(hook().style.fontSize, [68 * 0.2]);
    expect(hook().querySelectorAll('span')).toHaveLength(1);

    render(HookPreview, {
      ...props,
      title: base,
      text: 'Der Stream lief komplett aus dem Ruder und keiner hat es gemerkt',
    });
    const long = screen.getAllByTestId('hook')[1] as HTMLElement;
    close(long.style.fontSize, [64 * 0.2]);
    const lines = [...long.querySelectorAll('span')].map((l) => l.textContent);
    expect(lines).toEqual(['DER STREAM LIEF KOMPLETT AUS DEM', 'RUDER UND KEINER HAT ES GEMERKT']);
  });

  it('leaves out emojis like the core', () => {
    render(HookPreview, { ...props, title: base, text: '🎄Was gabs???🎅🏽Jeder❤️' });
    expect(hook()).toHaveTextContent(/^WAS GABS\?\?\? JEDER$/);
  });

  it('says when the hook is off', () => {
    render(HookPreview, { ...props, title: { ...base, enabled: false } });
    expect(screen.getByRole('img', { name: 'Hook preview: The hook is off' })).toHaveTextContent(
      'The hook is off',
    );
    expect(screen.queryByTestId('hook')).not.toBeInTheDocument();
  });
});
