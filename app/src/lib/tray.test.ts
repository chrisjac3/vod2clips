import { flushSync } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { i18n } from './i18n/index.svelte';
import { listenToTray, trayState } from './tray.svelte';
import { queue } from './vods/queue.svelte';

const invoked: [string, unknown][] = [];
const listeners = new Map<string, () => void>();

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: unknown) => {
    invoked.push([cmd, args]);
    if (cmd === 'vods_refresh') {
      return Promise.resolve({
        channel: 'c',
        source: 'helix',
        live: ['4'],
        vods: [
          { id: '4', status: 'open' },
          { id: '3', status: 'open' },
          { id: '2', status: 'done' },
          { id: '1', status: 'error' },
        ],
      });
    }
    if (cmd === 'jobs_enqueue')
      return Promise.resolve({ state: { state: 'running', vod_id: '1' }, pending: [] });
    return Promise.resolve(null);
  }),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((name: string, cb: () => void) => {
    listeners.set(name, cb);
    return Promise.resolve(() => listeners.delete(name));
  }),
}));

afterEach(() => {
  queue.reset();
  i18n.locale = 'en';
  invoked.length = 0;
});

describe('tray', () => {
  it('shows the idle state and allows processing', () => {
    expect(trayState()).toEqual({
      labels: { open: 'Open VOD2Clips', process: 'Process open VODs', stop: 'Stop', quit: 'Quit' },
      tooltip: 'VOD2Clips: no job running',
      canProcess: true,
      canStop: false,
    });
  });

  it('shows the running VOD with its progress and allows stopping', () => {
    queue.jobs = { state: { state: 'running', vod_id: '7' }, pending: [] };
    queue.titles = { '7': 'Late night run' };
    queue.progress = { vod: '7', stage: 'render', pct: 41.6 };
    flushSync();
    const s = trayState();
    expect(s.tooltip).toBe('VOD2Clips: Late night run (42 %)');
    expect(s.canStop).toBe(true);
  });

  it('cannot stop twice or process while paused', () => {
    queue.jobs = { state: { state: 'stopping', vod_id: '7' }, pending: [] };
    expect(trayState()).toMatchObject({ tooltip: 'VOD2Clips: stopping 7', canStop: false });
    queue.jobs = { state: { state: 'paused', reason: 'claude' }, pending: [] };
    expect(trayState()).toMatchObject({ canProcess: false, canStop: false });
  });

  it('speaks German', () => {
    i18n.locale = 'de';
    expect(trayState().labels.quit).toBe('Beenden');
    expect(trayState().tooltip).toBe('VOD2Clips: kein Job aktiv');
  });

  it('queues the open and failed VODs, oldest first, from the tray menu', async () => {
    await listenToTray();
    listeners.get('tray://process')?.();
    await vi.waitFor(() =>
      expect(invoked).toContainEqual(['jobs_enqueue', { vodIds: ['1', '3'], reselect: false }]),
    );
  });
});
