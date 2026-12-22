import { describe, expect, it } from 'vitest';

import { areas, MIN_WIDTH, moveRect, resizeRect, withArea } from './crop';
import { layoutDraws } from './layout';
import { lookPixels } from './plan';
import type { Look } from './segments';

const config = { split_cam_height: 620, facecam: { x: 1440, y: 0, w: 480, h: 270 } };
/** The rectangles by part. */
function rects(look: Look) {
  const none = { x: 0, y: 0, w: 0, h: 0 };
  const found = Object.fromEntries(areas(look, config, 1920, 1080).map((a) => [a.part, a.rect]));
  return { facecam: found['facecam'] ?? none, game: found['game'] ?? none };
}
/** Width by height in pixels of a 1920×1080 source. */
const shape = (r: { w: number; h: number }) => (r.w * 1920) / (r.h * 1080);

describe('crop areas', () => {
  it('are the parts the layout draws, in the shape of their target', () => {
    const split = areas({ layout: 'split' }, config, 1920, 1080);
    expect(split.map((a) => a.part)).toEqual(['facecam', 'game']);
    const { facecam, game } = rects({ layout: 'split' });
    expect(shape(facecam)).toBeCloseTo(1080 / 620, 4);
    expect(shape(game)).toBeCloseTo(1080 / 1300, 4);
    for (const only of [rects({ layout: 'crop' }).game, rects({ layout: 'fullcam' }).facecam]) {
      expect(shape(only)).toBeCloseTo(9 / 16, 4);
      expect(only.h).toBeCloseTo(1, 5);
    }
    expect(areas({ layout: 'blur' }, config, 1920, 1080)).toEqual([]);
    expect(areas({}, config, 1920, 1080)).toEqual([]);
  });

  it('move inside the frame only', () => {
    const r = { x: 0.5, y: 0.5, w: 0.25, h: 0.25 };
    expect(moveRect(r, 0.1, -0.2)).toEqual({ ...r, x: 0.6, y: 0.3 });
    expect(moveRect(r, 5, 5)).toEqual({ ...r, x: 0.75, y: 0.75 });
    expect(moveRect(r, -5, -5)).toEqual({ ...r, x: 0, y: 0 });
  });

  it('keep their shape when resized, inside the frame and not too small', () => {
    const r = { x: 0.5, y: 0.5, w: 0.2, h: 0.4 };
    expect(resizeRect(r, 0.1)).toEqual({ ...r, w: 0.1, h: 0.2 });
    expect(resizeRect(r, 3)).toEqual({ ...r, w: 0.25, h: 0.5 });
    expect(resizeRect(r, 0)).toEqual({ ...r, w: MIN_WIDTH, h: MIN_WIDTH * 2 });
  });

  it('are what the monitor and the render draw afterwards', () => {
    const { facecam, game } = rects({ layout: 'split' });
    const moved = resizeRect(moveRect(game, -0.1, 0), 0.3);
    const look = withArea({ layout: 'split' }, 'game', moved);
    expect(look.crop?.facecam).toBeUndefined();
    const after = rects(look);
    expect(after.game.x).toBeCloseTo(moved.x, 3);
    expect(after.game.w).toBeCloseTo(0.3, 3);
    expect(after.facecam).toEqual(facecam);
    const [, drawn] = layoutDraws('split', lookPixels(look, 1920, 1080), config, 1920, 1080);
    expect((drawn?.src[0] ?? 0) / 1920).toBeCloseTo(moved.x, 3);
  });
});
