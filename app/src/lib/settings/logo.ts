// The logo (#221) as the core places it (`vod2clips_core.logo`), for the settings preview.
// Sizes and positions are in px of the 1080×1920 frame.

export const FRAME = { w: 1080, h: 1920 };
/** Distance from the frame edge the logo snaps to, and how close it has to come. */
export const MARGIN = 40;
export const SNAP = 20;
/** Allowed widths (as the settings check). */
export const WIDTH_RANGE: [number, number] = [16, 2160];

/** Size of the image and its visible rows; `line` is the most filled row in the left third. */
export type LogoInfo = { w: number; h: number; line: number; top: number; bottom: number };
/** Where the logo is drawn: left and top edge, drawn size. */
export type Placement = { left: number; top: number; w: number; h: number };
export type LogoSettings = {
  x?: number | null | undefined;
  y?: number | null | undefined;
  width?: number | null | undefined;
};

/** Python's `round`: halves go to the even neighbour. */
export function roundHalfEven(v: number): number {
  const r = Math.round(v);
  return Math.abs(v % 1) === 0.5 && r % 2 !== 0 ? r - 1 : r;
}

const even = (v: number) => Math.max(2, roundHalfEven(v / 2) * 2);

/** `image_info` of the core, from RGBA pixels. Null for a fully transparent image. */
export function analyse(rgba: ArrayLike<number>, w: number, h: number): LogoInfo | null {
  const third = Math.max(1, Math.floor(w / 3));
  let top = -1;
  let bottom = -1;
  let line = -1;
  let most = 0;
  for (let y = 0; y < h; y++) {
    let any = false;
    let left = 0;
    for (let x = 0; x < w; x++) {
      const a = rgba[(y * w + x) * 4 + 3] ?? 0;
      if (a > 0) any = true;
      if (x < third && a > 128) left++;
    }
    if (any) {
      if (top < 0) top = y;
      bottom = y;
    }
    if (left > most) [most, line] = [left, y];
  }
  if (top < 0) return null;
  return { w, h, line: most > 0 ? line : Math.floor((top + bottom) / 2), top, bottom };
}

export function hasPosition(s: LogoSettings): boolean {
  return s.x != null && s.y != null;
}

/** `logo.load` of the core: the drawn size and place for a layout with its seam at `seam`. */
export function place(info: LogoInfo, s: LogoSettings, seam: number): Placement {
  const w = s.width ? even(s.width) : Math.min(info.w, FRAME.w);
  const scale = w / info.w;
  const h = w === info.w ? info.h : even(info.h * scale);
  const { x, y } = s;
  if (x != null && y != null) {
    return { left: roundHalfEven(x - w / 2), top: roundHalfEven(y - h / 2), w, h };
  }
  const full = info.w === FRAME.w && info.h === FRAME.h;
  const line = full ? info.line : Math.floor((info.top + info.bottom) / 2);
  return { left: (FRAME.w - w) / 2, top: seam - roundHalfEven(line * scale), w, h };
}

/** Guides the logo snapped to while it is dragged. */
export type Guides = { x: number | null; y: number | null };

/**
 * Moves a logo centred at (`cx`, `cy`) onto a nearby guide: the frame's middle or a margin from
 * its edges across, the seam, the middle or a margin from the edges down.
 */
export function snap(
  cx: number,
  cy: number,
  w: number,
  h: number,
  seam: number,
): { cx: number; cy: number; guides: Guides } {
  const pick = (v: number, targets: [number, number][]) => {
    let best: [number, number] | null = null;
    for (const [centre, guide] of targets) {
      const d = Math.abs(v - centre);
      if (d <= SNAP && (!best || d < Math.abs(v - best[0]))) best = [centre, guide];
    }
    return best;
  };
  const sx = pick(cx, [
    [FRAME.w / 2, FRAME.w / 2],
    [MARGIN + w / 2, MARGIN],
    [FRAME.w - MARGIN - w / 2, FRAME.w - MARGIN],
  ]);
  const sy = pick(cy, [
    [seam, seam],
    [FRAME.h / 2, FRAME.h / 2],
    [MARGIN + h / 2, MARGIN],
    [FRAME.h - MARGIN - h / 2, FRAME.h - MARGIN],
  ]);
  return {
    cx: sx ? sx[0] : cx,
    cy: sy ? sy[0] : cy,
    guides: { x: sx ? sx[1] : null, y: sy ? sy[1] : null },
  };
}

/**
 * A centre that keeps a logo of `w`×`h` inside the frame (one larger than the frame stays
 * centred on it), rounded to whole px.
 */
export function clampCentre(cx: number, cy: number, w = 0, h = 0): { x: number; y: number } {
  const c = (v: number, size: number, max: number) => {
    const lo = Math.min(size / 2, max / 2);
    return Math.round(Math.min(Math.max(v, lo), max - lo));
  };
  return { x: c(cx, w, FRAME.w), y: c(cy, h, FRAME.h) };
}

export function clampWidth(w: number): number {
  return Math.round(Math.min(Math.max(w, WIDTH_RANGE[0]), WIDTH_RANGE[1]));
}

/** Size and visible rows of an image at `url`; null when it cannot be read or is empty. */
export async function loadInfo(url: string): Promise<LogoInfo | null> {
  try {
    const blob = await (await fetch(url)).blob();
    const bitmap = await createImageBitmap(blob);
    const canvas = document.createElement('canvas');
    [canvas.width, canvas.height] = [bitmap.width, bitmap.height];
    const ctx = canvas.getContext('2d');
    if (!ctx) return null;
    ctx.drawImage(bitmap, 0, 0);
    const { data } = ctx.getImageData(0, 0, bitmap.width, bitmap.height);
    return analyse(data, bitmap.width, bitmap.height);
  } catch {
    return null;
  }
}

// The channel name as a logo (`vod2clips_core.logo.draw_name`): white text with an outline, on a
// half-transparent dark box, or as `@name` with a shadow.
export const NAME_STYLES = ['outline', 'box', 'handle'] as const;
const NAME = { size: 80, stroke: 8, pad: [32, 14], shadow: 5 } as const;

/** The name to draw: the display name for the prompt, else the channel's login name. */
export function channelName(channel: unknown, display: unknown): string {
  return String(display ?? '').trim() || String(channel ?? '').trim();
}

/** The name logo as a PNG `data:` URL with its size and rows; null where canvas is missing. */
export function drawName(
  name: string,
  style: string,
  family: string | null,
): { src: string; info: LogoInfo } | null {
  const canvas = document.createElement('canvas');
  const ctx = canvas.getContext('2d');
  if (!ctx || !name) return null;
  const font = `${NAME.size}px ${family ? `'${family}', ` : ''}Impact, sans-serif`;
  const text = style === 'handle' ? `@${name}` : name;
  ctx.font = font;
  const m = ctx.measureText(text);
  const stroke = style === 'outline' ? NAME.stroke : 0;
  const [padX, padY] = style === 'box' ? NAME.pad : [0, 0];
  const shadow = style === 'handle' ? NAME.shadow : 0;
  const textW = Math.ceil(m.actualBoundingBoxLeft + m.actualBoundingBoxRight) + 2 * stroke;
  const textH = Math.ceil(m.actualBoundingBoxAscent + m.actualBoundingBoxDescent) + 2 * stroke;
  [canvas.width, canvas.height] = [textW + 2 * padX + shadow, textH + 2 * padY + shadow];
  const [w, h] = [canvas.width, canvas.height];
  if (style === 'box') {
    ctx.fillStyle = 'rgb(0 0 0 / 0.706)';
    ctx.beginPath();
    ctx.roundRect(0, 0, w, h, Math.floor(h / 2));
    ctx.fill();
  }
  ctx.font = font;
  ctx.textBaseline = 'alphabetic';
  const x = padX + stroke + m.actualBoundingBoxLeft;
  const y = padY + stroke + m.actualBoundingBoxAscent;
  if (shadow) {
    ctx.fillStyle = 'rgb(0 0 0 / 0.59)';
    ctx.fillText(text, x + shadow, y + shadow);
  }
  if (stroke) {
    ctx.lineWidth = 2 * stroke;
    ctx.lineJoin = 'round';
    ctx.strokeStyle = '#000';
    ctx.strokeText(text, x, y);
  }
  ctx.fillStyle = '#fff';
  ctx.fillText(text, x, y);
  const info = analyse(ctx.getImageData(0, 0, w, h).data, w, h);
  return info ? { src: canvas.toDataURL('image/png'), info } : null;
}
