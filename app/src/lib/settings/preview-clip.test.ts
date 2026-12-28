import { describe, expect, it } from 'vitest';

import type { ClipItem } from '../api';
import { frameClips, framePath, NO_CLIP, previewClip } from './preview-clip';

const clip = (vod: string, index: number, created: number, resolve: string | null): ClipItem => ({
  vod_id: vod,
  source: 'vod',
  index,
  title: `${vod}-${index}`,
  hook: '',
  caption: '',
  start: 0,
  end: 30,
  clean_file: null,
  music_file: null,
  created_at: created,
  clean_exists: true,
  music_exists: false,
  resolve_dir: resolve,
  premiere: false,
  vod_title: null,
  posted: false,
  ai_file: null,
  ai_plan: false,
});

describe('preview clip (#165)', () => {
  const older = clip('7', 1, 100, 'D:\\out\\7\\resolve\\01_a');
  const newer = clip('8', 2, 200, '/Users/me/out/8/resolve/02_b/');
  const without = clip('9', 1, 300, null);

  it('offers clips with a Resolve package, newest first', () => {
    expect(frameClips([older, without, newer])).toEqual([newer, older]);
  });

  it('takes the chosen clip, else the newest, and none on request', () => {
    const clips = frameClips([older, newer]);
    expect(previewClip(clips, '7/1')).toBe(older);
    expect(previewClip(clips, '')).toBe(newer);
    expect(previewClip(clips, 'gone/3')).toBe(newer);
    expect(previewClip(clips, NO_CLIP)).toBeNull();
    expect(previewClip([], '')).toBeNull();
  });

  it('finds the video in the package with the folder’s separator', () => {
    expect(framePath(older)).toBe('D:\\out\\7\\resolve\\01_a\\video.mp4');
    expect(framePath(newer)).toBe('/Users/me/out/8/resolve/02_b/video.mp4');
    expect(framePath(without)).toBeNull();
  });
});
