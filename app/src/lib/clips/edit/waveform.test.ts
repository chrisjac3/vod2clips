import { describe, expect, it } from 'vitest';

import { peaks, wavePath } from './waveform';

describe('waveform', () => {
  it('reduces samples to the highest peak per bucket over all channels', () => {
    // 300 samples at 300 Hz: one second, ten buckets of 30 samples at 10 peaks per second
    const left = new Float32Array(300);
    const right = new Float32Array(300);
    left[5] = -0.5;
    right[40] = 0.25;
    left[299] = 0.1;
    const out = peaks([left, right], 300, 10);
    expect(out).toHaveLength(10);
    expect(out[0]).toBe(1); // scaled: the loudest is 1
    expect(out[1]).toBeCloseTo(0.5);
    expect(out[9]).toBeCloseTo(0.2);
    expect(out[4]).toBe(0);
  });

  it('copes with silence and no samples', () => {
    expect(Array.from(peaks([new Float32Array(60)], 30, 15))).toEqual(new Array(30).fill(0));
    expect(peaks([], 48000)).toHaveLength(0);
  });

  it('draws only the range asked for, skipping silence', () => {
    const wave = { peaks: new Float32Array([1, 0, 0.5, 1]), start: 100 };
    const d = wavePath(wave, 100, 100.03);
    expect(d).toBe('M100.017 0.000V1.000');
    expect(wavePath(wave, 100.05, 200)).toBe('M100.083 0.250V0.750M100.117 0.000V1.000');
    expect(wavePath(wave, 0, 50)).toBe('');
  });
});
