import { render, screen, waitFor, within } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import App from '../../App.svelte';
import { i18n } from '../i18n/index.svelte';
import { nav } from '../nav.svelte';
import { wizard } from '../wizard/state.svelte';
import { queue } from './queue.svelte';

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

const vod = (id: string, status: string, extra: Record<string, unknown> = {}) => ({
  id,
  channel: 'examplechannel',
  title: `Stream ${id}`,
  created_at: Date.UTC(2026, 11, Number(id), 18),
  duration_s: 3 * 3600 + 120,
  status,
  error: null,
  out_dir: null,
  updated_at: 0,
  ...extra,
});

const idle = { state: { state: 'idle' }, pending: [] };

function emit(name: string, payload: unknown) {
  const listener = listeners.get(name);
  if (!listener) throw new Error(`nobody listens to ${name}`);
  listener({ payload });
}

beforeEach(() => {
  queue.reset();
  wizard.dismiss();
  i18n.locale = 'en';
  nav.go('vods');
  commands.clear();
  listeners.clear();
  const list = {
    channel: 'examplechannel',
    vods: [
      vod('3', 'open'),
      vod('2', 'error', { error: 'vod_failed: disk full' }),
      vod('1', 'done'),
    ],
    live: [] as string[],
    source: 'db',
  };
  commands.set('vods_list', () => list);
  commands.set('vods_refresh', () => ({ ...list, live: ['3'], source: 'helix' }));
  commands.set('jobs_state', () => idle);
});

async function rows() {
  const table = await screen.findByRole('table');
  return within(table).getAllByRole('row').slice(1);
}

describe('VODs view', () => {
  it('lists the VODs with status, length and errors, and marks live ones after a refresh', async () => {
    render(App);
    const [first, second, third] = await rows();
    expect(first).toHaveTextContent('Stream 3');
    expect(first).toHaveTextContent('3 h 02 min');
    expect(second).toHaveTextContent('Failed');
    expect(second).toHaveTextContent('The disk is full');
    expect(third).toHaveTextContent('Done');
    await waitFor(() => expect(first).toHaveTextContent('Live'));
    expect(screen.getByText('Channel: examplechannel')).toBeInTheDocument();
  });

  it('queues the selected VODs with the keyboard, without live ones', async () => {
    const user = userEvent.setup();
    let queued: unknown;
    commands.set('jobs_enqueue', (args) => {
      queued = args;
      return {
        state: { state: 'running', vod_id: '2' },
        pending: [{ vod_id: '1', reselect: true, select_only: false, clips: [] }],
      };
    });
    render(App);
    await waitFor(async () => expect((await rows())[0]).toHaveTextContent('Live'));

    const first = screen.getByRole('checkbox', { name: 'Stream 3' });
    first.focus();
    await user.keyboard('{Control>}a{/Control}');
    expect(screen.getByText('Selected: 3')).toBeInTheDocument();
    await user.keyboard('{ArrowDown}{ArrowDown}');
    expect(screen.getByRole('checkbox', { name: 'Stream 1' })).toHaveFocus();
    await user.click(screen.getByRole('button', { name: 'Choose clips again' }));
    expect(queued).toEqual({ vodIds: ['2', '1'], reselect: true });
    expect(screen.queryByText(/Selected:/)).not.toBeInTheDocument();
    expect(await screen.findByText('Processing: Stream 2')).toBeInTheDocument();
    expect(screen.getByText('Waiting: 1')).toBeInTheDocument();
  });

  it('selects a range with Shift', async () => {
    const user = userEvent.setup();
    render(App);
    await rows();
    await user.click(screen.getByRole('checkbox', { name: 'Stream 3' }));
    await user.keyboard('{Shift>}');
    await user.click(screen.getByRole('checkbox', { name: 'Stream 1' }));
    await user.keyboard('{/Shift}');
    expect(screen.getByText('Selected: 3')).toBeInTheDocument();
  });

  it('shows progress of the running VOD, updates statuses and stops', async () => {
    const user = userEvent.setup();
    commands.set('jobs_stop', () => ({ state: { state: 'stopping', vod_id: '3' }, pending: [] }));
    render(App);
    await waitFor(async () => expect((await rows())[0]).toHaveTextContent('Live'));
    emit('jobs://state', { state: { state: 'running', vod_id: '3' }, pending: [] });
    emit('jobs://vods', [{ vod_id: '3', status: 'running', error: null, out_dir: null }]);
    emit('jobs://events', [
      { type: 'stage', vod: '3', name: 'render', state: 'start' },
      { type: 'progress', vod: '3', stage: 'render', pct: 41.6 },
    ]);
    expect(await screen.findByText('Rendering · 42 %')).toBeInTheDocument();
    expect((await rows())[0]).toHaveTextContent('Running');

    await user.click(screen.getByRole('button', { name: 'Stop' }));
    expect(await screen.findByText('Stopping after the current step…')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Stop' })).toBeDisabled();

    emit('jobs://vods', [{ vod_id: '3', status: 'open', error: null, out_dir: null }]);
    emit('jobs://state', idle);
    await waitFor(async () => expect((await rows())[0]).toHaveTextContent('Live'));
    expect(screen.queryByText(/Rendering/)).not.toBeInTheDocument();
  });

  it('shows the time left and the speed of a download in the job bar (#170)', async () => {
    render(App);
    await rows();
    emit('jobs://state', { state: { state: 'running', vod_id: '3' }, pending: [] });
    emit('jobs://events', [
      { type: 'stage', vod: '3', name: 'download', state: 'start' },
      { type: 'progress', vod: '3', stage: 'download', pct: 12 },
    ]);
    expect(await screen.findByText('Downloading · 12 %')).toBeInTheDocument();
    emit('jobs://events', [
      {
        type: 'progress',
        vod: '3',
        stage: 'download',
        pct: 30.2,
        eta_s: 754,
        speed: 8.44,
        unit: 'MB/s',
      },
    ]);
    expect(
      await screen.findByText('Downloading · 30 % · 13 min left · 8.4 MB/s'),
    ).toBeInTheDocument();
  });

  it('shows the steps of the run with the done ones and how many are left (#171)', async () => {
    render(App);
    await rows();
    emit('jobs://state', {
      state: { state: 'running', vod_id: '3', select_only: true },
      pending: [],
    });
    emit('jobs://events', [
      { type: 'stage', vod: '3', name: 'download', state: 'start' },
      { type: 'stage', vod: '3', name: 'download', state: 'end' },
      { type: 'stage', vod: '3', name: 'audio', state: 'start' },
    ]);
    expect(await screen.findByText('Step 2 of 4')).toBeInTheDocument();
    expect(screen.getByText('Download: done')).toBeInTheDocument();
    expect(screen.getByText('Choose clips: still to come')).toBeInTheDocument();

    emit('jobs://state', idle);
    await waitFor(() => expect(screen.queryByText(/Step \d of/)).not.toBeInTheDocument());
  });

  it('keeps a VOD done when rendering one of its clips again fails', async () => {
    render(App);
    await waitFor(async () => expect((await rows())[0]).toHaveTextContent('Live'));
    const third = (await rows())[2];
    const change = { vod_id: '1', out_dir: null, partial: true };
    emit('jobs://vods', [{ ...change, status: 'running', error: null }]);
    emit('jobs://vods', [{ ...change, status: 'error', error: 'vod_failed: disk full' }]);
    await waitFor(() => expect(third).toHaveTextContent('The disk is full'));
    expect(third).toHaveTextContent('Done');
    expect(third).not.toHaveTextContent('Failed');
  });

  it('does not process VODs of a running stream', async () => {
    const user = userEvent.setup();
    let queued: unknown;
    commands.set('jobs_enqueue', (args) => {
      queued = args;
      return idle;
    });
    render(App);
    await waitFor(async () => expect((await rows())[0]).toHaveTextContent('Live'));
    await user.click(screen.getByRole('button', { name: 'Process all open' }));
    expect(queued).toEqual({ vodIds: ['2'], reselect: false });
  });

  it('explains a pause and continues', async () => {
    const user = userEvent.setup();
    commands.set('jobs_state', () => ({
      state: { state: 'paused', reason: 'rate limited' },
      pending: [],
    }));
    commands.set('jobs_resume', () => idle);
    render(App);
    expect(await screen.findByRole('alert')).toHaveTextContent('rate limited');
    expect(screen.getByRole('button', { name: 'Process all open' })).toBeDisabled();
    await user.click(screen.getByRole('button', { name: 'Continue' }));
    await waitFor(() => expect(screen.queryByRole('alert')).not.toBeInTheDocument());
  });

  it('processes all open VODs and reports refresh errors', async () => {
    const user = userEvent.setup();
    let queued: unknown;
    commands.set('jobs_enqueue', (args) => {
      queued = args;
      return idle;
    });
    commands.set('vods_refresh', () => {
      throw "Twitch channel 'examplechannel' not found";
    });
    const old = Date.now() - 3 * 86_400_000;
    let vods = [
      // Without an answer from Twitch, these two could still be live (#414)
      vod('5', 'open', { created_at: null }),
      vod('4', 'open', { created_at: Date.now() - 3_600_000 }),
      vod('3', 'open', { created_at: old }),
      vod('2', 'error', { created_at: old }),
    ];
    commands.set('vods_list', () => ({ channel: 'x', vods, live: [], source: 'db' }));
    render(App);
    expect(await screen.findByRole('alert')).toHaveTextContent('not found');
    const process = screen.getByRole('button', { name: 'Process all open' });
    await user.click(process);
    expect(await screen.findByText('Queued: 2')).toBeInTheDocument();
    expect(queued).toEqual({ vodIds: ['2', '3'], reselect: false });

    // Nothing left that is surely finished: the reason is shown instead of "Queued: 0"
    vods = vods.slice(0, 2);
    queued = undefined;
    await user.click(process);
    expect(await screen.findByRole('alert')).toHaveTextContent('not found');
    expect(queued).toBeUndefined();
  });

  it('asks Twitch for live VODs again before processing all open ones (#414)', async () => {
    const user = userEvent.setup();
    let queued: unknown;
    commands.set('jobs_enqueue', (args) => {
      queued = args;
      return idle;
    });
    queue.refreshed = true; // earlier in this session, when no stream was running
    render(App);
    expect((await rows())[0]).not.toHaveTextContent('Live');
    await user.click(screen.getByRole('button', { name: 'Process all open' }));
    await waitFor(() => expect(queued).toEqual({ vodIds: ['2'], reselect: false }));
    expect((await rows())[0]).toHaveTextContent('Live');
  });
});

describe('status bar', () => {
  it('shows the running VOD from any view', async () => {
    nav.go('dashboard');
    render(App);
    await waitFor(() => expect(listeners.has('jobs://state')).toBe(true));
    queue.titles = { '3': 'Stream 3' };
    emit('jobs://state', { state: { state: 'running', vod_id: '3' }, pending: [] });
    emit('jobs://events', [{ type: 'progress', vod: '3', stage: 'render', pct: 75 }]);
    const bar = await screen.findByRole('progressbar', { name: 'Stream 3' });
    expect(bar).toHaveAttribute('aria-valuenow', '75');
    emit('jobs://state', idle);
    expect(await screen.findByText('No job running')).toBeInTheDocument();
  });

  it('opens the clip review from the list and from a notification', async () => {
    const user = userEvent.setup();
    commands.set('review_load', () => []);
    commands.set('assets_list', () => ({ dir: '', active_overlay: '', files: [] }));
    render(App);
    const done = (await rows())[2];
    if (!done) throw new Error('no third row');
    await user.click(within(done).getByRole('button', { name: 'Edit' }));
    expect(await screen.findByRole('heading', { name: 'Clips of “Stream 1”' })).toBeInTheDocument();
    expect(await screen.findByText('This VOD has no clips.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Back to the list' }));
    expect(screen.queryByRole('heading', { name: /Clips of/ })).not.toBeInTheDocument();

    nav.openReview('2');
    expect(await screen.findByRole('heading', { name: 'Clips of “Stream 2”' })).toBeInTheDocument();
    expect(nav.review).toBeNull();
  });
});
