// Motion shared by the views. `prefers-reduced-motion` in app.css only covers CSS transitions and
// animations; Svelte transitions and `element.animate()` ask `still()`.
import { cubicOut, quartInOut } from 'svelte/easing';
import { slide, type TransitionConfig } from 'svelte/transition';

/** Nothing should move: asked for by the user, or an engine without media queries. */
export const still = () =>
  typeof matchMedia !== 'function' || matchMedia('(prefers-reduced-motion: reduce)').matches;

/** Shakes the refused fields inside `root`, once; for a confirmed value, not while typing (#525). */
export function shakeInvalid(root: ParentNode | null | undefined) {
  if (still()) return;
  const keyframes = [0, -10, 10, -6, 6, -3, 0].map((x) => ({ transform: `translateX(${x}px)` }));
  for (const field of root?.querySelectorAll('[aria-invalid="true"]') ?? [])
    field.animate(keyframes, { duration: 360, easing: 'ease-in-out' });
}

/** Slides an element by its own width: in from there, or out to there. 1 is right, -1 left. */
export function slideX(_node: Element, { side }: { side: 1 | -1 }): TransitionConfig {
  if (still()) return { duration: 0 };
  return {
    duration: 350,
    easing: quartInOut, // cubic-bezier(0.77, 0, 0.175, 1)
    css: (_t, u) => `transform: translateX(${u * side * 100}%)`,
  };
}

/** Opens and closes a section by its height, like `details` in app.css. */
export const unfold = (node: Element): TransitionConfig =>
  still() ? { duration: 0 } : slide(node, { duration: 250, easing: quartInOut });

/** A success check arrives. As a local `in:` it runs when its own block opens, i.e. when something
 *  succeeds on screen, and not when the list around it is loaded or filtered. */
export const pop: (node: Element) => TransitionConfig = () =>
  still()
    ? { duration: 0 }
    : {
        duration: 250,
        easing: cubicOut,
        css: (t, u) => `opacity: ${t}; transform: scale(${0.5 + t / 2}); filter: blur(${u * 8}px)`,
      };

/** Lays a copy of a text over it that screen readers skip; a new one replaces the last. */
function ghost(box: HTMLElement, content: (string | Node)[]) {
  box.querySelector('[data-ghost]')?.remove();
  const el = document.createElement('span');
  el.dataset['ghost'] = '';
  el.setAttribute('aria-hidden', 'true');
  el.append(...content);
  box.append(el);
  return el;
}

/** The old text blurs out, the new one in, and the width follows (see SwapText.svelte). */
export function swapText(box: HTMLElement, before: { text: string; width: number }) {
  const timing = { duration: 150, easing: 'ease-out' };
  const old = ghost(box, [before.text]);
  const away = { opacity: 0, filter: 'blur(4px)' };
  const here = { opacity: 1, filter: 'blur(0)' };
  old.animate([here, away], timing).onfinish = () => old.remove();
  box.firstElementChild?.animate([away, here], timing);
  // Not offsetWidth of the box: a swap that is still running holds its width
  const width = (box.firstElementChild as HTMLElement).offsetWidth;
  box.animate([{ width: `${before.width}px` }, { width: `${width}px` }], timing);
}

/** The digits that changed pop in, one after the other. */
export function popDigits(box: HTMLElement, before: { text: string }) {
  const text = box.firstElementChild?.textContent ?? '';
  const duration = 200;
  let changed = 0;
  // Numbers grow to the left, so compare from the right
  const chars = [...text].map((char, i) => {
    const span = document.createElement('span');
    span.textContent = char;
    if (/\d/.test(char) && char !== before.text.at(i - text.length))
      span.animate(
        [
          { opacity: 0, transform: 'translateY(40%)', filter: 'blur(2px)' },
          { opacity: 1, transform: 'none', filter: 'blur(0)' },
        ],
        { duration, delay: 30 * changed++, easing: 'ease-out', fill: 'backwards' },
      );
    return span;
  });
  if (!changed) return;
  const copy = ghost(box, chars);
  const total = duration + 30 * (changed - 1);
  const hidden = { opacity: 0 };
  // The plain text stays for screen readers and comes back when the copy goes
  const plain = box.firstElementChild?.animate([hidden, hidden], total);
  if (plain) plain.onfinish = () => copy.remove();
}
