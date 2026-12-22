// What a layout draws where, for the editor's monitor: the same function as `geometry.py` in the
// core, which the render's filter graph is built from (ADR 0012, #307). Both are tested against
// protocol/v1/layout-cases.json.

export const W = 1080;
export const H = 1920;

export type Layout = 'split' | 'blur' | 'crop' | 'fullcam';
/** x, y, w, h */
export type Box = [number, number, number, number];
/** One step: a part of the source in its pixels, drawn into a part of the 1080×1920 frame. */
export type Draw = {
  src: Box;
  dst: Box;
  /** Gaussian blur, sigma in px of the frame. */
  blur: number;
  /** Added to the brightness, -1 to 1. */
  brightness: number;
};
/** A part of the source: the camera, at full height without `y` and `h`; `game` is the part chosen
 * for the game area (#306). */
export type Params = {
  x?: number;
  y?: number;
  w?: number;
  h?: number;
  game?: { x: number; y: number; w: number; h: number };
};

/** The largest part of `src` in the shape of `dst`; `centerX` says which part of the width stays. */
function cover([x, y, w, h]: Box, dst: Box, centerX = 0.5): Draw {
  const [, , bw, bh] = dst;
  let src: Box;
  if (w / h > bw / bh) {
    const part = (h * bw) / bh;
    src = [x + Math.min(Math.max(w * centerX - part / 2, 0), w - part), y, part, h];
  } else {
    const part = (w * bh) / bw;
    src = [x, y + (h - part) / 2, w, part];
  }
  return { src, dst, blur: 0, brightness: 0 };
}

/** The drawing steps of a layout, bottom first, for a source of `width`×`height`. */
export function layoutDraws(
  layout: Layout,
  params: Params,
  config: Record<string, unknown>,
  width: number,
  height: number,
): Draw[] {
  const all: Box = [0, 0, width, height];
  const full: Box = [0, 0, W, H];
  const g = params.game;
  const game: Box | null = g ? [g.x, g.y, g.w, g.h] : null;
  if (layout === 'crop') {
    return [game ? cover(game, full) : cover(all, full, Number(config['crop_center_x'] ?? 0.5))];
  }
  if (layout === 'fullcam') {
    if (params.h) return [cover([params.x ?? 0, params.y ?? 0, params.w ?? width, params.h], full)];
    const src: Box = [params.x ?? 0, 0, params.w ?? width, height];
    return [{ src, dst: full, blur: 0, brightness: 0 }];
  }
  if (layout === 'split') {
    const cam = Number(config['split_cam_height'] ?? 620);
    const own = params.w ? params : ((config['facecam'] ?? {}) as Params);
    const face: Box = [own.x ?? 1440, own.y ?? 0, own.w ?? 480, own.h ?? 270];
    return [cover(face, [0, 0, W, cam]), cover(game ?? all, [0, cam, W, H - cam])];
  }
  const zoomed = Math.floor(Math.trunc(W * Number(config['blur_fg_zoom'] ?? 1.25)) / 2) * 2;
  const shown = Math.min(zoomed, W);
  const tall = (height * zoomed) / width;
  const part = (width * shown) / zoomed;
  return [
    { ...cover(all, full), blur: 30, brightness: -0.1 },
    {
      src: [(width - part) / 2, 0, part, height],
      dst: [(W - shown) / 2, (H - tall) / 2, shown, tall],
      blur: 0,
      brightness: 0,
    },
  ];
}
