import '@testing-library/jest-dom/vitest';
import { cleanup } from '@testing-library/svelte';
import { afterEach } from 'vitest';

import { toasts } from './lib/toast.svelte';

afterEach(cleanup);
afterEach(() => toasts.clear()); // or the next test finds them

// jsdom has no modal dialogs.
HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
  this.open = true;
  this.querySelector<HTMLElement>('button, input')?.focus(); // browsers move the focus inside
};
HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) {
  this.open = false;
  this.dispatchEvent(new Event('close'));
};

// jsdom has no animations: Svelte's transitions finish at once.
Element.prototype.animate ??= () => {
  const animation = {
    currentTime: 0,
    playState: 'finished',
    onfinish: null as (() => void) | null,
    cancel: () => undefined,
  };
  queueMicrotask(() => animation.onfinish?.());
  return animation as unknown as Animation;
};
