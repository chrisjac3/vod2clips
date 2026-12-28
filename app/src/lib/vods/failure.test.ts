import { beforeEach, describe, expect, it } from 'vitest';

import { i18n } from '../i18n/index.svelte';
import { failureText } from './failure';

describe('failureText', () => {
  beforeEach(() => {
    i18n.locale = 'en';
  });

  it.each([
    [
      'vod_failed: Command failed (1): ffmpeg.exe\nav_interleaved_write_frame(): No space left on device',
      'full',
    ],
    [
      'vod_failed: [WinError 112] Es steht nicht genug Speicherplatz auf dem Datenträger zur Verfügung',
      'full',
    ],
    [
      'vod_failed: System.NullReferenceException: Invalid VOD, deleted/expired VOD possibly?',
      'no longer',
    ],
    ['vod_failed: Insufficient access to VOD, OAuth may be required.', 'subscribers'],
    ['vod_failed: Der angegebene Host ist unbekannt. (gql.twitch.tv:443)', 'reached'],
    ['vod_failed: not enough disk space', 'full'],
    ['clip_failed: <urlopen error [Errno 11001] getaddrinfo failed>', 'reached'],
    ['vod_failed: ffmpeg not found (neither configured nor on PATH)', 'missing'],
  ])('names the cause of %s', (raw, word) => {
    expect(failureText(raw)).toContain(word);
  });

  it('names the drive and the missing space (#479)', () => {
    const raw = 'vod_failed: not enough disk space on D: - 3.2 GB free, about 21.5 GB needed';
    expect(failureText(raw)).toBe(
      'Not enough space on drive D: – 3.2 GB are free, about 21.5 GB are needed. Make some space and start again.',
    );
    i18n.locale = 'de';
    expect(failureText(raw)).toContain('3,2 GB');
  });

  it('shows anything else without the code of the core', () => {
    expect(failureText('vod_failed: no clip [9] in the selection')).toBe(
      'no clip [9] in the selection',
    );
    expect(failureText('the core was terminated')).toBe('the core was terminated');
  });
});
