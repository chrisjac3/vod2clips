import { Pause, Play } from '@lucide/svelte';
import { render } from '@testing-library/svelte';
import { expect, it } from 'vitest';

import IconSwap from './IconSwap.svelte';

it('ends on the right icon after rapid toggling', async () => {
  const { container, rerender } = render(IconSwap, { on: false, icon: Play, iconOn: Pause });
  const shown = () =>
    [...container.querySelectorAll('[data-shown=true] svg')].map((s) => s.classList.value);
  expect(shown()).toEqual([expect.stringContaining('play')]);
  for (const on of [true, false, true]) await rerender({ on });
  expect(shown()).toEqual([expect.stringContaining('pause')]);
});
