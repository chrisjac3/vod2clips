import { render, screen, waitFor, within } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import App from '../../App.svelte';
import { i18n } from '../i18n/index.svelte';
import { nav } from '../nav.svelte';
import { wizard } from '../wizard/state.svelte';
import { queue } from './queue.svelte';
import { resetTwitchClips } from './TwitchClipsView.svelte';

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

const tclip = (slug: string, views: number, day: number, extra: Record<string, unknown> = {}) => ({
  slug,
  channel: 'examplechannel',
  title: `Clip ${slug}`,
  created_at: Date.UTC(2026, 11, day, 18),
  duration_s: 30.4,
  views,
  thumbnail: null,
  status: 'open',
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

const periods: number[] = [];

beforeEach(() => {
  queue.reset();
  resetTwitchClips();
  wizard.dismiss();
  i18n.locale = 'en';
  nav.go('vods');
  commands.clear();
  listeners.clear();
  periods.length = 0;
  const vods = { channel: 'examplechannel', vods: [], live: [], source: 'db' };
  commands.set('vods_list', () => vods);
  commands.set('vods_refresh', () => ({ ...vods, source: 'helix' }));
  commands.set('jobs_state', () => idle);
  commands.set('twitch_clips_list', (args) => {
    periods.push(args?.days as number);
    return {
      channel: 'examplechannel',
      clips: [
        tclip('Ab', 1200, 10),
        tclip('Cd', 40, 11, { status: 'error', error: 'clip_failed: gone' }),
        tclip('Ef', 300, 9, { status: 'done' }),
      ],
    };
  });
});

async function openTab() {
  const user = userEvent.setup();
  render(App);
  await user.click(await screen.findByRole('tab', { name: 'Twitch clips' }));
  const table = await screen.findByRole('table');
  return { user, rows: () => within(table).getAllByRole('row').slice(1) };
}

describe('Twitch clips tab', () => {
  it('lists the last 7 days most viewed first, with views, length and status', async () => {
    const { rows } = await openTab();
    expect(periods).toEqual([7]);
    const [first, second, third] = rows();
    expect(first).toHaveTextContent('Clip Ab');
    expect(first).toHaveTextContent('1,200');
    expect(first).toHaveTextContent('30 s');
    expect(first).toHaveTextContent('Open');
    expect(second).toHaveTextContent('Done');
    expect(third).toHaveTextContent('gone');
    expect(screen.getByRole('tab', { name: 'Twitch clips' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });

  it('sorts by date and asks Twitch again for another period, but not twice', async () => {
    const { user, rows } = await openTab();
    await user.selectOptions(screen.getByRole('combobox', { name: 'Sort by' }), 'Newest');
    expect(rows()[0]).toHaveTextContent('Clip Cd');

    await user.click(screen.getByRole('button', { name: '30 days' }));
    await waitFor(() => expect(periods).toEqual([7, 30]));
    await user.click(screen.getByRole('button', { name: '7 days' }));
    expect(periods).toEqual([7, 30]);
    await user.click(screen.getByRole('button', { name: 'Refresh' }));
    await waitFor(() => expect(periods).toEqual([7, 30, 7]));
  });

  it('shows only what belongs to the chosen period', async () => {
    const { user } = await openTab();
    await user.click(screen.getByRole('checkbox', { name: 'Clip Ab' }));
    let fail: (reason: string) => void = () => {};
    commands.set('twitch_clips_list', () => new Promise((_, reject) => (fail = reject)));
    await user.click(screen.getByRole('button', { name: '30 days' }));
    // Neither the 7 days' clips nor their selection while the 30 days load
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Render' })).not.toBeInTheDocument();
    const failThirty = fail;
    await user.click(screen.getByRole('button', { name: '24 h' }));
    failThirty('30 days failed');
    await new Promise((r) => setTimeout(r));
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    fail('24 hours failed');
    expect(await screen.findByRole('alert')).toHaveTextContent('24 hours failed');
    await user.click(screen.getByRole('button', { name: '7 days' }));
    expect(screen.getByRole('checkbox', { name: 'Clip Ab' })).toBeChecked();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('renders the selected clips and follows their status and progress', async () => {
    let queued: unknown;
    commands.set('jobs_enqueue_twitch_clips', (args) => {
      queued = args;
      return {
        state: { state: 'running', vod_id: 'clip:Ab' },
        pending: [
          { vod_id: 'clip:Ef', reselect: false, select_only: false, clips: [], title: null },
        ],
      };
    });
    const { user, rows } = await openTab();
    await user.click(screen.getByRole('checkbox', { name: 'Clip Ab' }));
    await user.click(screen.getByRole('checkbox', { name: 'Clip Ef' }));
    await user.click(screen.getByRole('button', { name: 'Render' }));
    expect(queued).toEqual({ slugs: ['Ab', 'Ef'] });
    expect(await screen.findByText('Processing: Clip Ab')).toBeInTheDocument();
    expect(screen.getByText('Waiting: 1')).toBeInTheDocument();

    emit('jobs://events', [
      { type: 'stage', clip: 'Ab', name: 'render', state: 'start' },
      { type: 'progress', clip: 'Ab', stage: 'render', pct: 41.6 },
    ]);
    expect(await screen.findByText('Rendering · 42 %')).toBeInTheDocument();

    emit('jobs://vods', [{ vod_id: 'clip:Ab', status: 'done', error: null, out_dir: 'D:/o' }]);
    await waitFor(() => expect(rows()[0]).toHaveTextContent('Done'));
  });
});
