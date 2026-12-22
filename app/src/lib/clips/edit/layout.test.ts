import { describe, expect, it } from 'vitest';

import cases from '../../../../../protocol/v1/layout-cases.json';
import { layoutDraws, type Layout } from './layout';

describe('layoutDraws', () => {
  it.each(cases.map((c) => [c.name, c] as const))('draws as the render does: %s', (_, c) => {
    const [width = 0, height = 0] = c.source;
    const found = layoutDraws(c.layout as Layout, c.params, c.config, width, height);
    expect(found).toHaveLength(c.draws.length);
    c.draws.forEach((want, i) => {
      const got = found[i];
      want.src.forEach((v, n) => expect(got?.src[n]).toBeCloseTo(v, 3));
      want.dst.forEach((v, n) => expect(got?.dst[n]).toBeCloseTo(v, 3));
      expect(got).toMatchObject({ blur: want.blur, brightness: want.brightness });
    });
  });
});
