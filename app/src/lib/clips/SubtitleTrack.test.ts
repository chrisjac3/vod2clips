import { fireEvent, render, screen } from '@testing-library/svelte';
import { expect, test } from 'vitest';

import type { ReviewWord } from '../api';
import SubtitleTrack from './SubtitleTrack.svelte';

test('a drag into the next word and back leaves that word as it was (#312)', async () => {
  const chunk = [
    { start: 1, end: 1.4, word: ' a' },
    { start: 1.5, end: 1.9, word: ' b' },
  ];
  let now: ReviewWord[] = [];
  const props = {
    chunks: [chunk],
    clip: { start: 0, end: 10 },
    playhead: 0,
    targets: [],
    tolerance: () => 0,
    pxPerSecond: 100,
    pct: (s: number) => s * 10,
    at: (x: number) => x / 100,
    inView: () => true,
    onwords: (words: ReviewWord[]) => {
      now = words;
      void rerender({ ...props, chunks: [words] });
    },
    onopen: () => {},
  };
  const { rerender } = render(SubtitleTrack, props);
  const end = screen.getByRole('slider', { name: /(end of|Ende von) .a/ });
  await fireEvent.pointerDown(end, { clientX: 140 });
  await fireEvent.pointerMove(end, { clientX: 170, altKey: true });
  expect(now[1]).toMatchObject({ start: 1.7 });
  await fireEvent.pointerMove(end, { clientX: 130, altKey: true });
  expect(now).toEqual([{ ...chunk[0], end: 1.3 }, chunk[1]]);
});
