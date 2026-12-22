import { fireEvent, render, screen } from '@testing-library/svelte';
import { expect, test } from 'vitest';

import LayoutTab from './LayoutTab.svelte';

test('a drag stays on its segment while the playhead moves on (#310)', async () => {
  const props = {
    edit: {
      start: 0,
      end: 20,
      removed: [],
      splits: [10],
      looks: [
        { from: 0, layout: 'crop' as const },
        {
          from: 10,
          layout: 'crop' as const,
          crop: { game: { x: 0, y: 0, w: 0.31641, h: 1 } },
        },
      ],
    },
    looks: [],
    selected: [],
    playhead: 5,
    plan: [],
    pipeline: {},
    preview: null,
  };
  const { rerender } = render(LayoutTab, props);
  const area = () => screen.getByRole('button', { name: /area|bereich/i });
  const first = area().style.left;
  await fireEvent.pointerDown(area());
  await rerender({ ...props, playhead: 15 });
  expect(area().style.left).toBe(first);
  await fireEvent.pointerUp(area());
  expect(parseFloat(area().style.left)).toBeCloseTo(0, 2);
});
