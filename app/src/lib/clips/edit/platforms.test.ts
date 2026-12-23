import { beforeEach, expect, test } from 'vitest';

import { PLATFORMS, safeZone, storedPlatform, storePlatform } from './platforms';

beforeEach(() => localStorage.clear());

test.each([
  ['tiktok', [60, 108, 900, 1492]],
  ['shorts', [48, 288, 840, 960]],
  ['reels', [65, 269, 950, 979]],
] as const)('the free part of the frame on %s', (id, zone) => {
  expect(safeZone(PLATFORMS[id].margins)).toEqual(zone);
});

test('the last choice is kept; an unknown one counts as none', () => {
  expect(storedPlatform()).toBe('');
  storePlatform('reels');
  expect(storedPlatform()).toBe('reels');
  localStorage.setItem('vod2clips.platform', 'vine');
  expect(storedPlatform()).toBe('');
});
