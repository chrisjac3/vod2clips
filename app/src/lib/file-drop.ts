// Files dragged from the file manager onto the window. The webview's own drop events do not name
// the files' paths, so Tauri reports them for the whole window.
import type { DragDropEvent } from '@tauri-apps/api/webview';

/** Listen until the returned function is called; in a plain browser nothing ever arrives. */
export function onFileDrop(handler: (event: DragDropEvent) => void): () => void {
  let gone = false;
  let unlisten: (() => void) | undefined;
  void (async () => {
    try {
      const { getCurrentWebview } = await import('@tauri-apps/api/webview');
      if (gone) return;
      const off = await getCurrentWebview().onDragDropEvent((event) => handler(event.payload));
      // Left meanwhile: files dropped on another view must not land in this one
      if (gone) off();
      else unlisten = off;
    } catch {
      // not in the app (browser preview): no drag and drop
    }
  })();
  return () => {
    gone = true;
    unlisten?.();
  };
}

/** Whether a drop position lies on the element. */
export function isOver(element: Element | undefined, position: { x: number; y: number }): boolean {
  if (!element) return false;
  // Physical pixels on Windows and Linux; macOS reports points, which are CSS pixels already
  const scale = navigator.userAgent.includes('Mac') ? 1 : window.devicePixelRatio || 1;
  const [x, y] = [position.x / scale, position.y / scale];
  const r = element.getBoundingClientRect();
  return x >= r.left && x < r.right && y >= r.top && y < r.bottom;
}
