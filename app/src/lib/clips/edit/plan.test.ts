import { expect, test } from 'vitest';

import type { PlanSegment } from '../../api';
import { chooseLook, layoutAt, lookPixels, planPixels, plannedCuts, planShares } from './plan';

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

test('pixels become parameters again (#316)', () => {
  const params = { x: 0, y: 0.5, w: 1, h: 0.5, game: { x: 0.5, y: 0, w: 0.5, h: 1 } };
  expect(planShares(planPixels(params, 1920, 1080), 1920, 1080)).toEqual(params);
  expect(planShares({}, 1920, 1080)).toEqual({});
});

test('a cut at the planned end goes when the times change', () => {
  const planned = { start: 10, end: 60 };
  const cuts: [number, number][] = [
    [20, 22],
    [55, 60],
  ];
  expect(plannedCuts(cuts, planned, 10, 60)).toEqual(cuts);
  expect(plannedCuts(cuts, planned, 10, 70)).toEqual([[20, 22]]);
  expect(plannedCuts(cuts, planned, 25, 70)).toEqual([]); // before the new start
});

test('a chosen camera layout takes the camera the render found', () => {
  expect(chooseLook(undefined, plan, 12)).toEqual({});
  expect(chooseLook('blur', plan, 12)).toEqual({ layout: 'blur' });
  expect(chooseLook('split', plan, 12)).toEqual({ layout: 'split' }); // no camera known
  const look = chooseLook('fullcam', plan, 12);
  expect(look).toEqual({ layout: 'fullcam', crop: { facecam: { x: 0.25, y: 0, w: 0.5, h: 1 } } });
  expect(lookPixels(look, 1920, 1080)).toEqual({ x: 480, y: 0, w: 960, h: 1080 });
  expect(lookPixels({ layout: 'fullcam' }, 1920, 1080)).toEqual({ x: 656.25, w: 607.5 });
});
