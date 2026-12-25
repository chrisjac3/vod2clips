import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { VodStatus } from './api';
import { i18n, t } from './i18n/index.svelte';
import { nav } from './nav.svelte';
import { listenForNotifications, notificationFor, resetNotifications } from './notify.svelte';
import { queue } from './vods/queue.svelte';

const invoked: [string, unknown][] = [];
const listeners = new Map<string, (event: { payload: unknown }) => void>();

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: unknown) => {
    invoked.push([cmd, args]);
    if (cmd === 'vods_list') {
      return Promise.resolve({ vods: [{ id: '8', title: 'Found by the daily check' }] });
    }
    return Promise.resolve(cmd === 'jobs_state' ? { state: { state: 'idle' }, pending: [] } : true);
  }),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((name: string, cb: (event: { payload: unknown }) => void) => {
    listeners.set(name, cb);
    return Promise.resolve(() => listeners.delete(name));
  }),
}));

const change = (status: VodStatus, error: string | null = null) => ({
  vod_id: '7',
  status,
  error,
  out_dir: null,
});

beforeEach(() => {
  queue.titles = { '7': 'Late night run' };
});

afterEach(() => {
  queue.reset();
  resetNotifications();
  i18n.locale = 'en';
  nav.go('dashboard');
  invoked.length = 0;
  vi.restoreAllMocks();
});

describe('notifications', () => {
  it('announces done and failed VODs and opens the matching view', () => {
    expect(notificationFor(change('done'))).toEqual({
      title: 'Clips ready',
      body: 'Late night run: the clips are in the gallery.',
      view: 'clips',
    });
    expect(notificationFor(change('error', 'download failed'))).toEqual({
      title: 'VOD failed',
      body: 'Late night run: download failed',
      view: 'vods',
    });
    expect(notificationFor(change('error'))?.body).toBe('Late night run: see the logs');
    expect(notificationFor(change('review'))).toEqual({
      title: 'Clips to review',
      body: 'Late night run: the selection is ready, check the clips before rendering.',
      view: 'review',
    });
    expect(notificationFor(change('running'))).toBeNull();
  });

  it('speaks German', () => {
    i18n.locale = 'de';
    expect(notificationFor(change('done'))?.title).toBe('Clips fertig');
    // The reason too, as in the VODs view
    expect(notificationFor(change('error', 'vod_failed: No space left on device'))?.body).toBe(
      `Late night run: ${t('vods.failure.disk')}`,
    );
  });

  it('notifies only while the window is in the background', async () => {
    listenForNotifications();
    await queue.start();
    const focus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    listeners.get('jobs://vods')?.({ payload: [change('done')] });
    expect(invoked.filter(([cmd]) => cmd === 'notify')).toEqual([]);

    focus.mockReturnValue(false);
    listeners.get('jobs://vods')?.({ payload: [change('running'), change('done')] });
    expect(invoked.filter(([cmd]) => cmd === 'notify')).toEqual([
      [
        'notify',
        {
          title: 'Clips ready',
          body: 'Late night run: the clips are in the gallery.',
          view: 'clips',
        },
      ],
    ]);
  });

  it('knows the title of a VOD that was found while the app was open', async () => {
    await queue.start();
    const run = { state: { state: 'running', vod_id: '8' }, pending: [] };
    listeners.get('jobs://state')?.({ payload: run });
    await vi.waitFor(() => expect(queue.statusJob?.title).toBe('Found by the daily check'));
    expect(queue.titles['7']).toBe('Late night run');
    listeners.get('jobs://state')?.({ payload: { ...run, pending: [] } });
    expect(invoked.filter(([cmd]) => cmd === 'vods_list')).toHaveLength(1);
  });

  it('opens the view a clicked notification names', () => {
    listenForNotifications();
    listeners.get('app://navigate')?.({ payload: 'clips' });
    expect(nav.view).toBe('clips');
    listeners.get('app://navigate')?.({ payload: 'nowhere' });
    expect(nav.view).toBe('clips');
  });
});
