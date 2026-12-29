/**
 * Sends the pointer's further events to `el` while a handle is dragged. Capture is only a help:
 * it throws when the pointer is no longer active (a release before the handler runs, or a
 * synthetic pointer in tests), and the drag then still works while the pointer stays on `el`.
 */
export function capturePointer(el: Element | null | undefined, pointerId: number): void {
  try {
    el?.setPointerCapture?.(pointerId);
  } catch {
    // The pointer is gone; nothing to capture.
  }
}

/** Not the second click of a double click, for buttons that ask before they delete: it would
 *  confirm at once (#528). */
export const single = (e: MouseEvent) => e.detail < 2;
