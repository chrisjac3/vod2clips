// Dragging an element of a preview up and down (#225): hook or subtitles, in px of the 1920 px
// high frame. Arrow keys move 10 px, with Shift 50 px; the element stays inside its limits.

import { capturePointer } from '../pointer';

export type Drag = {
  frame: HTMLElement | undefined;
  down: (e: PointerEvent) => void;
  move: (e: PointerEvent) => void;
  up: () => void;
  key: (e: KeyboardEvent) => void;
};

export function createDrag(
  value: () => number,
  set: (v: number) => void,
  limits: () => [number, number],
  scale: number,
): Drag {
  let grab: number | null = null;
  const clamp = (v: number) => {
    const [lo, hi] = limits();
    return Math.round(Math.min(Math.max(v, lo), Math.max(lo, hi)));
  };
  /** Frame px of a pointer position; the monitor shows the frame larger than `scale` (#305). */
  const at = (clientY: number) => {
    const box = drag.frame?.getBoundingClientRect();
    return (clientY - (box?.top ?? 0)) / (box?.height ? box.height / 1920 : scale);
  };
  const drag: Drag = $state({
    frame: undefined,
    down(e) {
      e.preventDefault();
      grab = at(e.clientY) - value();
      capturePointer(e.currentTarget as HTMLElement, e.pointerId);
      (e.currentTarget as HTMLElement).focus();
    },
    move(e) {
      if (grab !== null) set(clamp(at(e.clientY) - grab));
    },
    up() {
      grab = null;
    },
    key(e) {
      const step = e.shiftKey ? 50 : 10;
      const by: Record<string, number> = { ArrowUp: -step, ArrowDown: step };
      if (!(e.key in by)) return;
      e.preventDefault();
      set(clamp(value() + (by[e.key] ?? 0)));
    },
  });
  return drag;
}
