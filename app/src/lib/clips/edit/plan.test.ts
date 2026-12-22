import { expect, test } from 'vitest';

import type { PlanSegment } from '../../api';
import { layoutAt, planPixels, plannedCuts } from './plan';

const plan: PlanSegment[] = [
  { start: 10, end: 20, layout: 'split', params: {} },
  { start: 25, end: 30, layout: 'fullcam', params: { x: 0.25, w: 0.5 } },
];

test('the layout at a time, and next to the plan the nearest one', () => {
  expect([5, 10, 22, 25, 40].map((at) => layoutAt(plan, at)?.layout)).toEqual([
    'split',
    'split',
    'split',
    'fullcam',
    'fullcam',
  ]);
  expect(layoutAt([], 5)).toBeUndefined();
});

test('parameters become pixels; missing ones stay missing', () => {
  expect(planPixels({ x: 0.25, w: 0.5 }, 1920, 1080)).toEqual({ x: 480, w: 960 });
  expect(
    planPixels({ x: 0, y: 0.5, w: 1, h: 0.5, game: { x: 0.5, y: 0, w: 0.5, h: 1 } }, 1920, 1080),
  ).toEqual({ x: 0, y: 540, w: 1920, h: 540, game: { x: 960, y: 0, w: 960, h: 1080 } });
});

test('a cut at the planned end goes when the times change', () => {
  const planned = { start: 10, end: 60 };
  const cuts: [number, number][] = [
    [20, 22],
    [55, 60],
  ];
  expect(plannedCuts(cuts, planned, 10, 60)).toEqual(cuts);
  expect(plannedCuts(cuts, planned, 10, 70)).toEqual([[20, 22]]);
});
