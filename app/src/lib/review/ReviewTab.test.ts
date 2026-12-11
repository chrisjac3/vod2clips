import { render, screen, waitFor, within } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import App from '../../App.svelte';
import { i18n } from '../i18n/index.svelte';
import { nav } from '../nav.svelte';
import { queue } from '../vods/queue.svelte';
import { waiting } from './waiting.svelte';
import { wizard } from '../wizard/state.svelte';

const commands = new Map<string, (args?: Record<string, unknown>) => unknown>();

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
  convertFileSrc: (path: string) => `asset://localhost/${encodeURIComponent(path)}`,
}));
const listeners = new Map<string, Set<(event: { payload: unknown }) => void>>();
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((name: string, cb: (event: { payload: unknown }) => void) => {
    const set = listeners.get(name) ?? new Set();
    set.add(cb);
    listeners.set(name, set);
    return Promise.resolve(() => set.delete(cb));
  }),
}));

function emit(name: string, payload: unknown) {
  for (const cb of listeners.get(name) ?? []) cb({ payload });
}

const vod = (id: string, status: string, title: string) => ({
  id,
  channel: 'c',
  title,
  created_at: Date.UTC(2026, 11, 10),
  duration_s: 3600,
  thumbnail: null,
  status,
  error: null,
  out_dir: null,
  updated_at: 0,
});

const reviewClip = (n: number, discarded = false) => ({
  start: n * 100,
  end: n * 100 + 30,
  title: `clip ${n}`,
  hook: `HOOK ${n}`,
  caption: '',
  reason: '',
  music: '',
  sfx: [],
  words: [],
  words_edited: false,
  discarded,
});

let statuses: Record<string, string>;

beforeEach(() => {
  wizard.dismiss();
  i18n.locale = 'en';
  commands.clear();
  listeners.clear();
  queue.reset();
  waiting.reset();
  statuses = { '5': 'review', '6': 'review', '7': 'done' };
  commands.set('jobs_state', () => ({ state: { state: 'idle' }, pending: [] }));
  commands.set('vods_list', () => ({
    channel: 'c',
    live: [],
    source: 'db',
    vods: Object.entries(statuses).map(([id, s]) => vod(id, s, `Stream ${id}`)),
  }));
  commands.set('review_load', (args) =>
    args?.['vodId'] === '5'
      ? [reviewClip(1), reviewClip(2), reviewClip(3, true)]
      : [reviewClip(1), reviewClip(2)],
  );
  commands.set('assets_list', () => ({ dir: 'D:/assets', active_overlay: '', files: [] }));
  nav.go('dashboard');
});

describe('review tab (#169)', () => {
  it('counts the waiting clips in the sidebar and lists the VODs to review', async () => {
    render(App);
    const navigation = screen.getByRole('navigation', { name: 'Main navigation' });
    expect(
      await within(navigation).findByLabelText('4 clips waiting for review'),
    ).toHaveTextContent('4');

    const user = userEvent.setup();
    await user.click(within(navigation).getByRole('button', { name: /Review/ }));
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Review');
    const list = await screen.findByRole('list', { name: 'VODs to review' });
    const items = within(list).getAllByRole('listitem');
    expect(items.map((i) => i.textContent?.replace(/\s+/g, ' ').trim())).toEqual([
      expect.stringMatching(/^Stream 5 .*2 clips Review$/),
      expect.stringMatching(/^Stream 6 .*2 clips Review$/),
    ]);

    await user.click(within(list).getByRole('button', { name: 'Review Stream 6' }));
    expect(await screen.findByRole('region', { name: 'Clip 2' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Back to the list' }));
    expect(await screen.findByRole('list', { name: 'VODs to review' })).toBeInTheDocument();
  });

  it('follows the queue: a VOD that is rendered leaves the list', async () => {
    render(App);
    nav.go('review');
    expect(await screen.findByRole('button', { name: 'Review Stream 5' })).toBeVisible();
    statuses = { '5': 'done', '6': 'done', '7': 'done' };
    emit('jobs://vods', [{ vod_id: '5', status: 'queued', error: null, out_dir: null }]);
    expect(await screen.findByText('Nothing to review')).toBeVisible();
    expect(screen.queryByLabelText(/clips waiting for review/)).toBeNull();
  });

  it('opens a VOD asked for from the VOD list, also a finished one', async () => {
    render(App);
    const user = userEvent.setup();
    nav.go('vods');
    const row = (await screen.findByText('Stream 7')).closest('tr') as HTMLElement;
    await user.click(within(row).getByRole('button', { name: 'Edit' }));
    expect(nav.view).toBe('review');
    expect(await screen.findByRole('region', { name: 'Clip 1' })).toBeInTheDocument();
    await waitFor(() =>
      expect(screen.getByRole('heading', { level: 2 })).toHaveTextContent('Stream 7'),
    );
  });
});
