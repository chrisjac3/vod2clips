// Motion shared by the views. `prefers-reduced-motion` in app.css only covers CSS transitions and
// animations; Svelte transitions and `element.animate()` ask `still()`.
import { quartInOut } from 'svelte/easing';
import { slide, type TransitionConfig } from 'svelte/transition';

/** Nothing should move: asked for by the user, or an engine without media queries (tests). */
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
