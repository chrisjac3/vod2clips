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
    expect(screen.queryByText('AI usage')).not.toBeInTheDocument();
    expect(summary).not.toHaveBeenCalled();
  });

  it('processes all open VODs, oldest first and without live ones', async () => {
    const user = userEvent.setup();
    let queued: unknown;
    commands.set('vods_refresh', () => ({
      channel: 'examplechannel',
      source: 'core',
      live: ['3'],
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

  describe('with AI edits (#554)', () => {
    const job = (vod_id: string, clips: number[] = [], source_file: string | null = null) => ({
      vod_id,
      reselect: false,
      select_only: false,
      clips,
      ai_cut: true,
      title: null,
      source_file,
    });
    const state = (active: ReturnType<typeof job>, pending: unknown[] = []) => ({
      state: { state: 'running', vod_id: active.vod_id },
      running: active,
      pending,
    });
    const bar = (name: string) => screen.findByRole('progressbar', { name });

    beforeEach(() => {
      commands.set('vods_list', () => ({
        channel: 'examplechannel',
        source: 'db',
        live: [],
        vods: [{ id: '7', title: 'Stream 7', status: 'done' }],
      }));
      commands.set('clips_list', () => [
        { vod_id: '7', index: 2, title: 'Boss fight' },
        { vod_id: 'clip:Funny', index: 1, title: 'Funny clip' },
      ]);
    });

    it('names the clip and its VOD, and shows the planning without a number', async () => {
      const user = userEvent.setup();
      const stop = vi.fn(() => ({
        ...state(job('7', [2])),
        state: { state: 'stopping', vod_id: '7' },
      }));
      commands.set('jobs_state', () => state(job('7', [2])));
      commands.set('jobs_stop', stop);
      render(App);
      expect(
        await screen.findByRole('heading', { name: 'The AI is cutting “Boss fight”' }),
      ).toBeInTheDocument();
      expect(await screen.findByText('AI edit of a clip from “Stream 7”')).toBeInTheDocument();
      emit('jobs://events', [
        { type: 'stage', vod: '7', name: 'render', state: 'start' },
        { type: 'progress', vod: '7', stage: 'render', pct: 0 },
      ]);
      expect(await bar('The AI is planning the edit')).not.toHaveAttribute('aria-valuenow');
      expect(screen.queryByText('0 %')).not.toBeInTheDocument();
      expect(screen.getByText('Step 3 of 4')).toBeInTheDocument();
      emit('jobs://events', [{ type: 'progress', vod: '7', stage: 'render', pct: 20 }]);
      expect(await bar('Rendering')).toHaveAttribute('aria-valuenow', '20');
      await user.click(screen.getByRole('button', { name: 'Stop' }));
      expect(stop).toHaveBeenCalled();
    });

    it('names an own video and the edits that wait', async () => {
      commands.set('jobs_state', () =>
        state(job('file:abc', [], 'D:/Videos/raid.mp4'), [
          job('clip:Funny'),
          job('7', [2, 5]),
          { ...job('8'), ai_cut: false },
        ]),
      );
      render(App);
      expect(
        await screen.findByRole('heading', { name: 'The AI is cutting “raid.mp4”' }),
      ).toBeInTheDocument();
      const waiting = await screen.findByRole('list', { name: 'Waiting AI edits' });
      await waitFor(() =>
        expect([...waiting.children].map((li) => li.textContent?.trim())).toEqual([
          'Waiting for the AI: Funny clip',
          'Waiting for the AI: Boss fight, clip 5',
        ]),
      );
      expect(screen.getByText('Waiting: 3')).toBeInTheDocument();
      emit('jobs://events', [{ type: 'stage', vod: 'file:abc', name: 'select', state: 'start' }]);
      expect(await bar('The AI is choosing the best passage')).toBeInTheDocument();
    });

    it('starts new steps when an AI edit follows another job of the same VOD', async () => {
      commands.set('jobs_state', () => state({ ...job('7'), ai_cut: false }));
      render(App);
      expect(await screen.findByText('Step 1 of 7')).toBeInTheDocument();
      emit('jobs://events', [{ type: 'stage', vod: '7', name: 'cleanup', state: 'start' }]);
      expect(await screen.findByText('Step 7 of 7')).toBeInTheDocument();
      emit('jobs://state', state(job('7', [2])));
      expect(await screen.findByText('Step 1 of 4')).toBeInTheDocument();
      emit('jobs://events', [{ type: 'stage', vod: '7', name: 'render', state: 'start' }]);
      emit('jobs://state', state(job('7', [2]), [job('8', [1])]));
      expect(await screen.findByText('Step 3 of 4')).toBeInTheDocument();
    });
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
