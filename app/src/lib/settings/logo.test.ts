import { describe, expect, it } from 'vitest';

import { analyse, clampCentre, clampWidth, place, roundHalfEven, snap } from './logo';

/** RGBA pixels with an opaque rectangle [left, top, right, bottom). */
function pixels(w: number, h: number, box: [number, number, number, number]) {
  const data = new Uint8ClampedArray(w * h * 4);
  for (let y = box[1]; y < box[3]; y++)
    for (let x = box[0]; x < box[2]; x++) data[(y * w + x) * 4 + 3] = 255;
  return data;
}

describe('logo placement as in the core (#221)', () => {
  it('finds the visible rows and the line', () => {
    expect(analyse(pixels(400, 120, [0, 20, 400, 100]), 400, 120)).toEqual({
      w: 400,
      h: 120,
      line: 20,
      top: 20,
      bottom: 99,
    });
    expect(analyse(new Uint8ClampedArray(4 * 4 * 4), 4, 4)).toBeNull();
  });

  it('puts the line of a full-frame overlay on the seam, as before', () => {
    const info = { w: 1080, h: 1920, line: 950, top: 900, bottom: 1000 };
    expect(place(info, {}, 620)).toEqual({ left: 0, top: -330, w: 1080, h: 1920 });
  });

  it('centres a small logo on the seam and places a moved one', () => {
    const small = { w: 400, h: 120, line: 20, top: 20, bottom: 99 };
    expect(place(small, {}, 620)).toEqual({ left: 340, top: 561, w: 400, h: 120 });
    const big = { w: 400, h: 200, line: 0, top: 0, bottom: 199 };
    expect(place(big, { x: 900, y: 200, width: 200 }, 620)).toEqual({
      left: 800,
      top: 150,
      w: 200,
      h: 100,
    });
  });

  it('rounds halves like Python', () => {
    expect([0.5, 1.5, 2.5, -0.5].map(roundHalfEven)).toEqual([0, 2, 2, -0]);
  });

  it('snaps to the middle, the seam and the margins', () => {
    expect(snap(530, 630, 200, 100, 620)).toEqual({ cx: 540, cy: 620, guides: { x: 540, y: 620 } });
    expect(snap(145, 95, 200, 100, 620)).toEqual({ cx: 140, cy: 90, guides: { x: 40, y: 40 } });
    expect(snap(300, 400, 200, 100, 620).guides).toEqual({ x: null, y: null });
  });

  it('keeps the centre in the frame and the width allowed', () => {
    expect(clampCentre(-5, 2000)).toEqual({ x: 0, y: 1920 });
    expect(clampCentre(1070, 5, 200, 100)).toEqual({ x: 980, y: 50 });
    expect(clampCentre(0, 0, 1500, 100)).toEqual({ x: 540, y: 50 });
    expect([clampWidth(3), clampWidth(5000)]).toEqual([16, 2160]);
  });
});
