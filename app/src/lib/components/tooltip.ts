// Tooltips (#526): `{@attach tooltip(text)}`. Only the first one waits; while the pointer moves
// along a toolbar, the next ones are there at once. One bubble serves the whole app, as a popover:
// in the top layer no dialog hides it and no scrolling container clips it.
import type { Attachment } from 'svelte/attachments';

const DELAY_MS = 600;
/** So soon after the last tooltip, the next one does not wait. */
const SKIP_MS = 300;
const GAP = 6;
const EDGE = 8;

let bubble: HTMLElement | null = null;
let owner: Element | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;
let hiddenAt = -Infinity;

function place(node: Element, el: HTMLElement) {
  const at = node.getBoundingClientRect();
  // Not getBoundingClientRect: the bubble may still be scaled down
  const [width, height] = [el.offsetWidth, el.offsetHeight];
  const left = at.left + (at.width - width) / 2;
  const above = at.top - GAP - height;
  el.style.left = `${Math.max(EDGE, Math.min(left, innerWidth - width - EDGE))}px`;
  el.style.top = `${above >= EDGE ? above : at.bottom + GAP}px`;
}

function show(node: Element, text: string, instant: boolean) {
  if (!bubble) {
    bubble = document.createElement('div');
    bubble.className = 'tooltip';
    bubble.setAttribute('role', 'tooltip');
    bubble.setAttribute('popover', 'manual');
  }
  if (!bubble.isConnected) document.body.append(bubble);
  bubble.textContent = text;
  bubble.toggleAttribute('data-instant', instant);
  bubble.showPopover?.();
  place(node, bubble);
  owner = node;
  addEventListener('scroll', hide, true);
}

function hide() {
  clearTimeout(timer);
  removeEventListener('keydown', key, true);
  if (!owner) return;
  owner = null;
  hiddenAt = Date.now();
  bubble?.hidePopover?.();
  bubble?.remove();
  removeEventListener('scroll', hide, true);
}

/** Any key closes the tooltip, and Escape then closes only it, not the dialog it is in. */
function key(e: KeyboardEvent) {
  if (owner && e.key === 'Escape') {
    e.preventDefault();
    e.stopPropagation();
  }
  hide();
}

/** Shows `text` on hover and keyboard focus; an empty text shows nothing. */
export function tooltip(text: string): Attachment<HTMLElement> {
  return (node) => {
    if (!text) return;
    // What `title` did for screen readers; pointless where it only repeats the name
    if (text !== node.getAttribute('aria-label')) node.setAttribute('aria-description', text);

    const open = () => {
      if (owner === node) return;
      hide();
      addEventListener('keydown', key, true); // from now on: typing also stops one still waiting
      const instant = Date.now() - hiddenAt < SKIP_MS;
      if (instant) show(node, text, true);
      else timer = setTimeout(() => show(node, text, false), DELAY_MS);
    };
    const enter = (e: PointerEvent) => {
      if (e.pointerType !== 'touch') open();
    };
    const focus = () => {
      if (node.matches(':focus-visible')) open();
    };

    node.addEventListener('pointerenter', enter);
    node.addEventListener('pointerleave', hide);
    node.addEventListener('pointerdown', hide);
    node.addEventListener('focus', focus);
    node.addEventListener('blur', hide);
    return () => {
      if (owner === node) hide();
      node.removeAttribute('aria-description');
      node.removeEventListener('pointerenter', enter);
      node.removeEventListener('pointerleave', hide);
      node.removeEventListener('pointerdown', hide);
      node.removeEventListener('focus', focus);
      node.removeEventListener('blur', hide);
    };
  };
}
