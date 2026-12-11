import { render, screen, waitFor } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { tick } from 'svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import App from '../../App.svelte';
import { i18n } from '../i18n/index.svelte';
import { nav } from '../nav.svelte';
import { queue } from '../vods/queue.svelte';
import { wizard } from '../wizard/state.svelte';

const commands = new Map<string, (args?: Record<string, unknown>) => unknown>();
const listeners = new Map<string, (event: { payload: unknown }) => void>();

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: Record<string, unknown>) => {
    const handler = commands.get(cmd);
    if (!handler) return Promise.reject(`unexpected command ${cmd}`);
    try {
      return Promise.resolve(handler(args));
    } catch (e) {
      return Promise.reject(e);
    }
  }),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((name: string, cb: (event: { payload: unknown }) => void) => {
    listeners.set(name, cb);
    return Promise.resolve(() => listeners.delete(name));
  }),
}));

const totals = (calls: number, cost: number) => ({
  calls,
  input: 1000 * calls,
  cache_write: 0,
  cache_read: 500 * calls,
  output: 200 * calls,
  cost_usd: cost,
  duration_s: 10,
});
const idle = { state: { state: 'idle' }, pending: [] };
const running = {
  state: { state: 'running', vod_id: '7' },
  pending: [{ vod_id: '8', reselect: false, select_only: false, clips: [] }],
};

function emit(name: string, payload: unknown) {
  const listener = listeners.get(name);
  if (!listener) throw new Error(`nobody listens to ${name}`);
  listener({ payload });
}

beforeEach(() => {
  queue.reset();
  wizard.dismiss();
  i18n.locale = 'en';
  nav.go('dashboard');
  commands.clear();
  listeners.clear();
  commands.set('jobs_state', () => idle);
  commands.set('vods_list', () => ({
    channel: 'examplechannel',
    source: 'db',
    live: [],
    vods: [],
  }));
  showUsage(true);
  commands.set('usage_summary', () => ({
    current_run: null,
    last_5h: totals(2, 0.42),
    today: totals(3, 0.61),
    last_7_days: totals(12, 2.5),
  }));
});

/** The usage cards are opt-in (#166). */
function showUsage(on: boolean) {
  commands.set('settings_load', () => ({
    config: { schema_version: 1, app: { show_usage: on }, pipeline: { channel: 'c' } },
    problems: [],
    exists: true,
    path: '',
  }));
}

describe('dashboard', () => {
  it('shows an empty state with usage cards when nothing runs', async () => {
    render(App);
    expect(await screen.findByText('Nothing is running')).toBeInTheDocument();
    expect(await screen.findByText('Last 7 days')).toBeInTheDocument();
    expect(screen.getByText('Calls: 12 · $2.50')).toBeInTheDocument();
    expect(screen.getByText('Current run').parentElement).toHaveTextContent('—');
  });

  it('hides the usage cards and loads no usage unless they are turned on (#166)', async () => {
    showUsage(false);
    const summary = vi.fn(() => null);
    commands.set('usage_summary', summary);
    commands.set('settings_load', () => ({
      config: { schema_version: 1, app: {}, pipeline: { channel: 'c' } }, // older settings file
      problems: [],
      exists: true,
      path: '',
    }));
    render(App);
    expect(await screen.findByText('Nothing is running')).toBeInTheDocument();
    emit('jobs://state', running);
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.queryByText('Claude Code usage')).not.toBeInTheDocument();
    expect(summary).not.toHaveBeenCalled();
  });

  it('processes all open VODs, oldest first and without live ones', async () => {
    const user = userEvent.setup();
    let queued: unknown;
    queue.live = ['3'];
    commands.set('vods_list', () => ({
      channel: 'examplechannel',
      source: 'db',
      live: [],
      vods: ['3', '2', '1'].map((id) => ({
        id,
        title: `Stream ${id}`,
        status: id === '1' ? 'done' : 'open',
      })),
    }));
    commands.set('jobs_enqueue', (args) => {
      queued = args;
      return running;
    });
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Process all open' }));
    expect(queued).toEqual({ vodIds: ['2'], reselect: false });
  });

  it('shows stage, progress, speed and remaining time of the running VOD and stops it', async () => {
    const user = userEvent.setup();
    commands.set('jobs_state', () => running);
    commands.set('jobs_stop', () => ({ state: { state: 'stopping', vod_id: '7' }, pending: [] }));
    commands.set('vods_list', () => ({
      channel: 'examplechannel',
      source: 'db',
      live: [],
      vods: [{ id: '7', title: 'Stream 7', status: 'running' }],
    }));
    render(App);
    expect(await screen.findByRole('heading', { name: 'Stream 7' })).toBeInTheDocument();
    expect(screen.getByText('Waiting: 1')).toBeInTheDocument();
    emit('jobs://events', [
      {
        type: 'progress',
        vod: '7',
        stage: 'download',
        pct: 30.4,
        eta_s: 750,
        speed: 12.34,
        unit: 'MB/s',
      },
    ]);
    const bar = await screen.findByRole('progressbar', { name: 'Downloading' });
    expect(bar).toHaveAttribute('aria-valuenow', '30');
    expect(screen.getByText('12.3 MB/s')).toBeInTheDocument();
    expect(screen.getByText('13 min left')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Stop' }));
    emit('jobs://state', { state: { state: 'stopping', vod_id: '7' }, pending: [] });
    expect(
      await screen.findByRole('button', { name: 'Stopping after the current step…' }),
    ).toBeDisabled();
  });

  it('keeps up with a minute of progress events at 10 per second', async () => {
    commands.set('jobs_state', () => running);
    render(App);
    await screen.findByRole('progressbar', { name: 'Starting…' });
    const started = performance.now();
    for (let i = 1; i <= 600; i++) {
      emit('jobs://events', [{ type: 'progress', vod: '7', stage: 'render', pct: i / 6 }]);
      if (i % 10 === 0) await tick(); // one UI batch per 100 ms
    }
    await tick();
    const elapsed = performance.now() - started;
    expect(screen.getByRole('progressbar', { name: 'Rendering' })).toHaveAttribute(
      'aria-valuenow',
      '100',
    );
    // 60 s of events must be handled far faster than real time (jsdom is slower than a browser).
    expect(elapsed).toBeLessThan(3000);
  });

  it('reloads usage when the queue changes', async () => {
    const summary = vi.fn(() => ({
      current_run: totals(1, 0.1),
      last_5h: totals(1, 0.1),
      today: totals(1, 0.1),
      last_7_days: totals(1, 0.1),
    }));
    commands.set('usage_summary', summary);
    render(App);
    await waitFor(() => expect(summary).toHaveBeenCalled());
    const before = summary.mock.calls.length;
    emit('jobs://state', running);
    await waitFor(() => expect(summary.mock.calls.length).toBeGreaterThan(before));
  });
});
