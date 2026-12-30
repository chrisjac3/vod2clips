import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import App from '../../App.svelte';
import { i18n } from '../i18n/index.svelte';
import { nav } from '../nav.svelte';
import { queue } from '../vods/queue.svelte';
import { wizard } from '../wizard/state.svelte';

/** Opens a tab of the editor's side panel (#297); Audio shows once the selection is loaded. */
async function openTab(user: ReturnType<typeof userEvent.setup>, name: 'Text' | 'Audio') {
  await user.click(await screen.findByRole('tab', { name }));
}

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

type Drop = { type: string; paths?: string[]; position?: { x: number; y: number } };
let dropHandler: ((e: { payload: Drop }) => void) | null = null;
vi.mock('@tauri-apps/api/webview', () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: (h: typeof dropHandler) => {
      dropHandler = h;
      return Promise.resolve(() => (dropHandler = null));
    },
  }),
}));

function emit(name: string, payload: unknown) {
  for (const cb of listeners.get(name) ?? []) cb({ payload });
}

const clip = (index: number, over: Record<string, unknown> = {}) => ({
  vod_id: '7',
  source: 'vod',
  index,
  title: `Clip title ${index}`,
  hook: `Hook ${index}`,
  caption: `Caption ${index} #twitch`,
  start: 3725,
  end: 3755,
  clean_file: `D:/out/7/ohne_musik/0${index}_a.mp4`,
  music_file: `D:/out/7/mit_musik/0${index}_a.mp4`,
  created_at: Date.UTC(2026, 11, 10),
  clean_exists: true,
  music_exists: true,
  resolve_dir: `D:/out/7/resolve/0${index}_a`,
  premiere: true,
  vod_title: 'Stream 7',
  posted: false,
  ai_file: null,
  ...over,
});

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

beforeEach(() => {
  wizard.dismiss();
  i18n.locale = 'en';
  nav.go('clips');
  commands.clear();
  listeners.clear();
  queue.reset();
  commands.set('jobs_state', () => ({ state: { state: 'idle' }, pending: [] }));
  commands.set('clips_list', () => [
    clip(1),
    clip(2, { music_exists: false, music_file: null, resolve_dir: null }),
    clip(3, { clean_exists: false, music_exists: false }),
  ]);
  commands.set('clip_thumbnail', (args) => `data:image/jpeg;base64,${String(args?.['path'])}`);
});

/** Files that the dialog returns; every one but a `.txt` is a video. */
function ownVideos(...files: string[]) {
  commands.set('own_videos_pick', () => files);
  commands.set('own_videos_check', (args) => {
    const all = args?.['files'] as string[];
    const rejected = all.filter((f) => f.endsWith('.txt')).map((f) => f.split('/').pop());
    return { videos: all.filter((f) => !f.endsWith('.txt')), rejected };
  });
}

describe('combining clips in the gallery (#555)', () => {
  const part = (start: number, more = {}) => ({
    start,
    end: start + 30,
    words: [],
    sfx: [],
    ...more,
  });
  /** Ctrl-click: marks a clip, or takes the mark away. */
  const mark = async (user: ReturnType<typeof userEvent.setup>, ...numbers: number[]) => {
    await user.keyboard('{Control>}');
    for (const n of numbers) {
      const name = new RegExp(`^(?!Edit|Mark).*Clip title ${n}`);
      await user.click(await screen.findByRole('button', { name }));
    }
    await user.keyboard('{/Control}');
  };

  it('says what comes out, then combines and renders', async () => {
    const calls: [string, unknown][] = [];
    commands.set('settings_load', () => ({ config: { pipeline: { clip_max_seconds: 45 } } }));
    commands.set('review_load', () => [part(300), part(500), part(100)]);
    commands.set('review_combine', (args) => (calls.push(['combine', args]), 4));
    commands.set('jobs_render_clips', (args) => {
      calls.push(['render', args]);
      return { state: { state: 'idle' }, pending: [] };
    });
    const user = userEvent.setup();
    render(App);
    await mark(user, 1, 3);
    await user.click(await screen.findByRole('button', { name: 'Combine into one clip' }));
    const bar = screen.getByRole('toolbar', { name: 'Actions for the marked clips' });
    expect(await within(bar).findByText(/Length 1:00.0/)).toHaveTextContent('come from clip 3');
    expect(within(bar).getByText(/Longer than your longest clip/)).toBeInTheDocument();
    expect(calls).toEqual([]);
    await user.click(within(bar).getByRole('button', { name: 'Combine and render' }));
    await waitFor(() => expect(screen.queryByRole('toolbar')).toBeNull());
    expect(calls).toEqual([
      ['combine', { vodId: '7', numbers: [1, 3] }],
      ['render', { vodId: '7', clips: [4] }],
    ]);
  });

  it('only offers it for clips of one VOD, and says when the selection is gone', async () => {
    commands.set('clips_list', () => [clip(1), clip(2), clip(3, { vod_id: '8' })]);
    commands.set('review_load', () => [part(100)]);
    const user = userEvent.setup();
    render(App);
    await mark(user, 1, 3);
    await screen.findByRole('toolbar');
    expect(screen.queryByRole('button', { name: 'Combine into one clip' })).toBeNull();
    await mark(user, 3, 2);
    await user.click(await screen.findByRole('button', { name: 'Combine into one clip' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('no longer there');
  });
});

describe('clips gallery', () => {
  it('shows its shape while loading, then the clips (#530)', async () => {
    let release: (clips: unknown[]) => void = () => {};
    commands.set('clips_list', () => new Promise((resolve) => (release = resolve)));
    render(App);
    expect(await screen.findByText('Loading…')).toBeInTheDocument();
    await vi.waitFor(() => release([clip(1)]));
    expect(await screen.findByText('Clip title 1')).toBeInTheDocument();
    expect(screen.queryByText('Loading…')).toBeNull();
  });

  it('shows every clip with length and a thumbnail of the music version', async () => {
    const { container } = render(App);
    expect(await screen.findByText('Clip title 1')).toBeInTheDocument();
    expect(screen.getAllByText('30 s')).toHaveLength(3);
    expect(screen.getByText('File missing')).toBeInTheDocument();
    await waitFor(() => expect(container.querySelectorAll('img')).toHaveLength(2));
    const sources = [...container.querySelectorAll('img')].map((i) => i.getAttribute('src'));
    expect(sources).toEqual([
      'data:image/jpeg;base64,D:/out/7/mit_musik/01_a.mp4',
      'data:image/jpeg;base64,D:/out/7/ohne_musik/02_a.mp4',
    ]);
  });

  it('has the AI edit a clip on demand and shows the result as a version of its own', async () => {
    const calls: unknown[] = [];
    commands.set('clips_list', () => [
      clip(1),
      clip(2, { ai_file: 'D:/out/7/ki_schnitt/02_a.mp4' }),
    ]);
    commands.set('jobs_ai_cut', (args) => {
      calls.push(args);
      const job = { vod_id: '7', clips: [1], ai_cut: true };
      return { state: { state: 'idle' }, pending: [job] };
    });
    const user = userEvent.setup();
    const { container } = render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    expect(screen.queryByRole('button', { name: 'AI edit' })).toBeNull();
    const button = screen.getByRole('button', { name: 'Edit with AI' });
    await user.click(button);
    expect(calls).toEqual([{ vodId: '7', clips: [1] }]);
    await waitFor(() => expect(button).toBeDisabled());
    const change = { vod_id: '7', status: 'error', error: 'limit', out_dir: null, ai_cut: true };
    emit('jobs://vods', [change]);
    expect(await screen.findByText('The AI edit failed: limit')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Close' }));

    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 2”' }));
    // Its video takes the place of the live preview, so there is never more than one (#553)
    const live = screen.getByLabelText('Live preview of the edited clip');
    expect(live).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'AI edit' }));
    const video = () => container.querySelector('dialog video[controls]');
    expect(video()?.getAttribute('src')).toBe(
      `asset://localhost/${encodeURIComponent('D:/out/7/ki_schnitt/02_a.mp4')}`,
    );
    expect(live).not.toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Back to the live preview' }));
    expect(video()).toBeNull();
    expect(live).toBeVisible();
    expect(screen.getByRole('button', { name: 'With music' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    expect(calls).toHaveLength(1);
  });

  it('changes the AI edit by a wish or by hand (#474)', async () => {
    const part = { start: 0, end: 4, view: 'split', speed: 1, hold: 0, effect: 'none', text: '' };
    const rest = { subtitles: true, subtitles_y: null, hook: true, hook_y: null, sound: '' };
    const first = { ...part, ...rest, zoom: { part: 'game', x: 0.2, y: 0.5, factor: 2 } };
    const second = { ...part, ...rest, start: 4, end: 8, zoom: null };
    const plan = { hook: 'ALT', caption: '', bleep: [], segments: [first, second] };
    const calls: unknown[] = [];
    commands.set('clips_list', () => [
      clip(1, { ai_file: 'D:/out/7/ki_schnitt/01_a.mp4', ai_plan: true }),
    ]);
    commands.set('clip_ai_plan', () => structuredClone(plan));
    commands.set('jobs_ai_change', (args) => {
      calls.push(args);
      return { state: { state: 'idle' }, pending: [] };
    });
    const user = userEvent.setup();
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const send = screen.getByRole('button', { name: 'Send to the AI' });
    expect(send).toBeDisabled();
    await user.type(screen.getByLabelText('Change the AI edit'), ' no zoom ');
    await user.click(send);
    expect(calls).toEqual([{ vodId: '7', index: 1, wish: 'no zoom' }]);

    await user.click(screen.getByText(/Change it by hand/));
    const one = within(await screen.findByRole('group', { name: 'Part 1' }));
    const renderButton = screen.getByRole('button', { name: 'Render without AI' });
    expect(renderButton).toBeDisabled();
    await user.selectOptions(one.getByLabelText('Effect'), 'bw');
    await user.click(one.getByLabelText('Show subtitles'));
    await user.type(one.getByLabelText('Hook height (%)'), '25');
    await user.clear(one.getByLabelText('Zoom'));
    await user.tab();
    await user.click(screen.getByRole('button', { name: 'Remove part 2' }));
    await user.click(screen.getByRole('button', { name: 'Close' }));
    await user.click(screen.getByRole('button', { name: 'Keep editing' }));
    await user.click(renderButton);
    const changed = { ...first, effect: 'bw', subtitles: false, hook_y: 0.25, zoom: null };
    expect(calls[1]).toEqual({ vodId: '7', index: 1, plan: { ...plan, segments: [changed] } });
    expect(await screen.findByText(/^Queued. The new version/)).toBeInTheDocument();
    expect(renderButton).toBeDisabled();
    const failure = { vod_id: '7', status: 'error', error: 'limit', out_dir: null, ai_cut: true };
    emit('jobs://vods', [failure]);
    expect(await screen.findByText('The AI edit failed: limit')).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByText(/^Queued. The new version/)).toBeNull());
    await user.click(renderButton);
    expect(calls[2]).toEqual(calls[1]);
    await waitFor(() => expect(renderButton).toBeDisabled());

    // A wish that is done changed the plan: the old one must not be left to render
    plan.hook = 'NEU';
    emit('jobs://events', [{ type: 'clip_done', index: 1, title: 'Clip title 1' }]);
    await waitFor(() => expect(screen.getByDisplayValue('NEU')).toBeInTheDocument());
    expect(screen.getByRole('button', { name: 'Remove part 2' })).toBeInTheDocument();
  });

  it('shows TikTok numbers of posted clips and sorts by views (#325)', async () => {
    const numbers = (file: string, views: number) => ({
      file: `D:/out/7/${file}_a.mp4`,
      views,
      likes: 30,
      comments: 4,
      shares: 2,
    });
    const asked: unknown[] = [];
    commands.set('tiktok_stats', (args) => {
      asked.push(args?.['refresh']);
      return {
        stats: [
          numbers('ohne_musik/03', 900),
          numbers('mit_musik/03', 600),
          numbers('mit_musik/01', 5),
        ],
        reconnect: false,
      };
    });
    const user = userEvent.setup();
    render(App);
    const both = 'TikTok: 1,500 views, 60 likes, 8 comments, 4 shares';
    expect(await screen.findByText(both)).toBeInTheDocument();
    await waitFor(() => expect(asked).toEqual([false, true]));
    const titles = () => screen.getAllByText(/^Clip title \d$/).map((e) => e.textContent);
    expect(titles()).toEqual(['Clip title 1', 'Clip title 2', 'Clip title 3']);
    await user.selectOptions(screen.getByLabelText('Sort by'), 'TikTok views');
    expect(titles()).toEqual(['Clip title 3', 'Clip title 1', 'Clip title 2']);
  });

  it('finds clips by text, source, VOD and posted state (#477)', async () => {
    const all = [
      clip(1, { hook: 'Großer FAIL' }),
      clip(2, { posted: true }),
      clip(1, { vod_id: '8', title: 'Clip title 4', vod_title: 'Stream 8' }),
      clip(1, { vod_id: 'clip:x', title: 'Clip title 5', source: 'twitch_clip', vod_title: null }),
    ];
    commands.set('clips_list', () => all);
    const user = userEvent.setup();
    render(App);
    await screen.findByText('Clip title 1');
    const titles = () => screen.queryAllByText(/^Clip title \d$/).map((e) => e.textContent?.at(-1));
    const search = screen.getByRole('searchbox', { name: 'Search clips' });
    await user.type(search, 'fail  gross');
    expect(titles()).toEqual([]);
    expect(screen.getByText('No clip matches.')).toBeInTheDocument();
    await user.clear(search);
    await user.type(search, 'fail großer');
    expect(titles()).toEqual(['1']);
    await user.type(search, ' nothing');
    await user.click(screen.getByRole('button', { name: 'Show all' }));
    const from = screen.getByLabelText('From');
    await user.selectOptions(from, 'Stream 7');
    expect(titles()).toEqual(['1', '2']);
    await user.selectOptions(from, 'VODs');
    expect(titles()).toEqual(['1', '2', '4']);
    await user.selectOptions(screen.getByLabelText('Status'), 'Not posted');
    expect(titles()).toEqual(['1', '4']);
  });

  it('marks clips as posted, one by one or together, never hidden ones (#477)', async () => {
    const all = [clip(1), clip(2), clip(3)];
    const calls: unknown[] = [];
    commands.set('clips_list', () => all.map((c) => ({ ...c })));
    commands.set('clips_set_posted', (args) => {
      calls.push(args);
      const { clips, posted } = args as { clips: { index: number }[]; posted: boolean };
      for (const c of all) if (clips.some((r) => r.index === c.index)) c.posted = posted;
    });
    const user = userEvent.setup();
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Mark “Clip title 1” as posted' }));
    expect(calls).toEqual([{ clips: [{ vod_id: '7', index: 1 }], posted: true }]);
    expect(
      await screen.findByRole('button', { name: 'Mark “Clip title 1” as not posted' }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /^(?!Edit|Mark).*Clip title 1/ }));
    await user.keyboard('{Shift>}');
    await user.click(screen.getByRole('button', { name: /^(?!Edit|Mark).*Clip title 3/ }));
    await user.keyboard('{/Shift}');
    await user.selectOptions(screen.getByLabelText('Status'), 'Not posted');
    await user.click(screen.getByRole('button', { name: 'Mark as posted' }));
    expect(calls[1]).toEqual({
      clips: [
        { vod_id: '7', index: 2 },
        { vod_id: '7', index: 3 },
      ],
      posted: true,
    });
  });

  it('shows no sorting without TikTok numbers, and how to connect again (#325)', async () => {
    commands.set('tiktok_stats', () => ({ stats: [], reconnect: true }));
    render(App);
    expect(await screen.findByText(/connect TikTok again/)).toBeInTheDocument();
    expect(screen.queryByLabelText('Sort by')).toBeNull();
    commands.set('settings_load', () => Promise.reject('not in this test'));
    await userEvent.setup().click(screen.getByRole('button', { name: 'Open settings' }));
    expect(nav.view).toBe('settings');
  });

  it('shows only the live preview, takes the chosen version for the folder and copies the caption', async () => {
    const user = userEvent.setup();
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    const { container } = render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const panel = screen.getByRole('dialog', { name: 'Clip title 1' });
    expect(container.querySelector('video[controls]')).toBeNull();
    const revealed: unknown[] = [];
    commands.set('clip_reveal', (args) => void revealed.push(args?.['path']));
    const reveal = within(panel).getByRole('button', { name: 'Show in Explorer' });
    await user.click(reveal);
    await user.click(within(panel).getByRole('button', { name: 'Without music' }));
    await user.click(reveal);
    expect(revealed).toEqual(['D:/out/7/mit_musik/01_a.mp4', 'D:/out/7/ohne_musik/01_a.mp4']);
    expect(within(panel).getByText('1:02:05 – 1:02:35')).toBeInTheDocument();

    await user.click(within(panel).getByRole('button', { name: 'Copy caption' }));
    expect(writeText).toHaveBeenCalledWith('Caption 1 #twitch');
    expect(await within(panel).findByText('Caption copied')).toBeInTheDocument();
  });

  it('saves a changed caption without rendering, also when it is closed with Esc (#478)', async () => {
    const calls: unknown[] = [];
    let fails = false;
    commands.set('clip_set_caption', (args) => {
      if (fails) throw new Error('disk gone');
      calls.push(args);
    });
    const user = userEvent.setup();
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const field = screen.getByRole('textbox', { name: 'Caption' });
    await user.clear(field);
    await user.type(field, 'Neu #clip ');
    await user.tab();
    expect(calls).toEqual([{ vodId: '7', index: 1, caption: 'Neu #clip' }]);
    expect(await screen.findByText('Caption saved')).toBeInTheDocument();
    await user.type(field, '2');
    fails = true;
    await user.keyboard('{Escape}');
    expect(await screen.findByRole('alertdialog')).toHaveTextContent('disk gone');
    fails = false;
    await user.keyboard('{Escape}'); // keep editing
    expect(field).toHaveValue('Neu #clip 2');
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(calls).toHaveLength(2);
    await user.type(screen.getByRole('searchbox', { name: 'Search clips' }), 'neu');
    expect(screen.getAllByText(/^Clip title \d$/)).toHaveLength(1);
  });

  it('can be closed when the caption cannot be saved (#503)', async () => {
    commands.set('clip_set_caption', () => {
      throw new Error('disk gone');
    });
    const user = userEvent.setup();
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    await user.type(screen.getByRole('textbox', { name: 'Caption' }), ' neu');
    await user.click(screen.getByRole('button', { name: 'Close' }));
    const question = await screen.findByRole('alertdialog');
    expect(question).toHaveTextContent('The caption could not be saved: disk gone. Close anyway?');
    await user.click(within(question).getByRole('button', { name: 'Discard changes' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  });

  it('opens the editor with a double click or Enter, a click only marks the clip (#226)', async () => {
    const user = userEvent.setup();
    render(App);
    const card = await screen.findByRole('button', { name: /^Clip title 1|^30 s Clip title 1/ });
    await user.click(card);
    expect(card).toHaveAttribute('aria-pressed', 'true');
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

    await user.dblClick(card);
    expect(screen.getByRole('dialog', { name: 'Clip title 1' })).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    await waitFor(() => expect(card).toHaveFocus());

    await user.keyboard('{Enter}');
    expect(screen.getByRole('dialog', { name: 'Clip title 1' })).toBeInTheDocument();
  });

  it('lays the editor out as a workspace with monitor, timeline and tabs (#297)', async () => {
    const user = userEvent.setup();
    commands.set('settings_load', () => ({ config: { pipeline: {} } }));
    commands.set('review_load', () => [
      { start: 3725, end: 3755, hook: 'Hook 1', music: 'calm.mp3', words: [], sfx: [] },
    ]);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const trim = screen.getByRole('region', { name: 'Edit and render again' });
    const monitor = within(trim).getByLabelText('Live preview of the edited clip');
    const timeline = within(trim).getByRole('button', { name: 'Split' });
    const tabs = within(trim).getByRole('tablist', { name: 'Editor panels' });
    // Focus order: monitor, timeline, panel
    expect(
      monitor.compareDocumentPosition(timeline) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(timeline.compareDocumentPosition(tabs) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

    const clipTab = within(tabs).getByRole('tab', { name: 'Clip' });
    expect(clipTab).toHaveAttribute('aria-selected', 'true');
    expect(within(trim).getByRole('textbox', { name: 'Start in the VOD' })).toBeVisible();
    expect(within(trim).getByRole('button', { name: 'Copy caption' })).toBeVisible();
    await within(tabs).findByRole('tab', { name: 'Audio' });
    clipTab.focus();
    await user.keyboard('{ArrowRight}');
    expect(within(tabs).getByRole('tab', { name: 'Layout' })).toHaveFocus();
    await user.keyboard('{ArrowRight}');
    expect(within(tabs).getByRole('tab', { name: 'Transcript' })).toHaveFocus();
    await user.keyboard('{ArrowRight}');
    expect(within(tabs).getByRole('tab', { name: 'Text' })).toHaveFocus();
    expect(within(trim).getByLabelText('Hook')).toHaveValue('Hook 1');
    await user.keyboard('{ArrowRight}');
    expect(within(trim).getByLabelText('Music')).toHaveValue('calm.mp3');
    await user.keyboard('{ArrowRight}');
    expect(clipTab).toHaveFocus();
  });

  it('removes the music of a clip and renders it again (#223)', async () => {
    const user = userEvent.setup();
    const saved: unknown[] = [];
    commands.set('settings_load', () => ({ config: { pipeline: {} } }));
    commands.set('assets_list', () => ({
      dir: '',
      active_overlay: '',
      files: [{ kind: 'music', name: 'calm.mp3', path: '', size: 1, problem: null, family: null }],
    }));
    commands.set('review_load', () => [
      { start: 3725, end: 3755, hook: 'Hook 1', music: 'calm.mp3', words: [], sfx: [] },
    ]);
    commands.set('review_save', (args) => saved.push(args?.['clips']));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    await openTab(user, 'Audio');
    const select = screen.getByLabelText('Music');
    expect(select).toHaveValue('calm.mp3');
    const again = screen.getByRole('button', { name: 'Render again' });
    expect(again).toBeDisabled();
    await user.selectOptions(select, 'No music');
    await user.click(again);
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    expect(saved[0]).toMatchObject([{ music: '', no_music: true }]);
  });

  it('sets the music volume of one clip (#260)', async () => {
    const user = userEvent.setup();
    const saved: unknown[] = [];
    commands.set('settings_load', () => ({ config: { pipeline: { audio: { music_lufs: -30 } } } }));
    commands.set('assets_list', () => ({ dir: '', active_overlay: '', files: [] }));
    commands.set('review_load', () => [
      { start: 3725, end: 3755, hook: 'Hook 1', music: 'calm.mp3', words: [], sfx: [] },
    ]);
    commands.set('review_save', (args) => saved.push(args?.['clips']));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    await openTab(user, 'Audio');
    const slider = screen.getByLabelText('Music volume');
    expect(slider).toHaveValue('-30');
    expect(screen.getByText('-30 LUFS (default)')).toBeVisible();
    await fireEvent.input(slider, { target: { value: '-22' } });
    expect(screen.getByText('-22 LUFS')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Render again' }));
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    expect(saved[0]).toMatchObject([{ music: 'calm.mp3', music_lufs: -22 }]);
  });

  it('cuts a range out of a clip with segments on the timeline (#261, #301)', async () => {
    const user = userEvent.setup();
    const saved: unknown[] = [];
    commands.set('settings_load', () => ({ config: { pipeline: {} } }));
    commands.set('assets_list', () => ({ dir: '', active_overlay: '', files: [] }));
    commands.set('review_load', () => [
      { start: 3725, end: 3755, hook: 'Hook 1', music: '', words: [], sfx: [] },
    ]);
    commands.set('review_save', (args) => saved.push(args?.['clips']));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const trim = screen.getByRole('region', { name: 'Edit and render again' });
    await within(trim).findByRole('tab', { name: 'Audio' });
    // Split at 3739 and 3742 s, then delete the middle segment by keyboard (#301)
    const playhead = within(trim).getByRole('slider', { name: 'Playhead' });
    playhead.focus();
    await user.keyboard('{Shift>}' + '{ArrowRight}'.repeat(14) + '{/Shift}');
    expect(playhead).toHaveAttribute('aria-valuenow', '3739');
    await user.keyboard('s');
    playhead.focus();
    await user.keyboard('{Shift>}' + '{ArrowRight}'.repeat(3) + '{/Shift}{Control>}b{/Control}');
    expect(within(trim).getByRole('slider', { name: 'End of segment 2' })).toHaveAttribute(
      'aria-valuenow',
      '3742',
    );
    const middle = within(trim).getByRole('button', { name: /^Segment 2,/ });
    await user.click(middle);
    expect(middle).toHaveAttribute('aria-pressed', 'true');
    await user.keyboard('{Delete}');
    expect(within(trim).getAllByRole('button', { name: /^Segment \d,/ })).toHaveLength(2);
    expect(within(trim).getByText('Length 30 s, 27 s after the cuts')).toBeInTheDocument();

    // Undo brings the segment back, redo deletes it again
    await user.keyboard('{Control>}z{/Control}');
    expect(within(trim).getAllByRole('button', { name: /^Segment \d,/ })).toHaveLength(3);
    await user.keyboard('{Control>}y{/Control}');
    expect(within(trim).getAllByRole('button', { name: /^Segment \d,/ })).toHaveLength(2);

    await user.click(within(trim).getByRole('button', { name: 'Render again' }));
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    expect(saved[0]).toMatchObject([{ removed: [[3739, 3742]] }]);

    // It failed: the editor says why and the same edits can be sent again
    const failure = { vod_id: '7', status: 'error', error: 'no network', out_dir: null };
    emit('jobs://vods', [{ ...failure, partial: true }]);
    expect(await within(trim).findByRole('alert')).toHaveTextContent(
      'Rendering again failed: no network',
    );
    await waitFor(() => expect(screen.queryByText(/^Queued\./)).toBeNull());
    await user.click(within(trim).getByRole('button', { name: 'Render again' }));
    await waitFor(() => expect(saved).toHaveLength(2));
  });

  it('suggests the pause cuts and stores the decision (#315)', async () => {
    const user = userEvent.setup();
    const saved: Record<string, unknown>[][] = [];
    commands.set('settings_load', () => ({
      config: { pipeline: { cuts: { enabled: true }, clip_max_seconds: 25 } },
    }));
    commands.set('assets_list', () => ({ dir: '', active_overlay: '', files: [] }));
    const first = [
      {
        start: 3725,
        end: 3755,
        hook: 'Hook 1',
        music: '',
        words: [],
        sfx: [{ file: 'boom.wav', at: 10 }],
        pause_cuts: [
          [3725, 3726],
          [3730, 3732],
          [3740, 3743],
        ],
      },
    ];
    commands.set('review_load', () => structuredClone(saved.at(-1) ?? first));
    commands.set('review_save', (args) => saved.push(args?.['clips'] as Record<string, unknown>[]));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const edit = screen.getByRole('region', { name: 'Edit and render again' });
    const button = (name: string | RegExp) => within(edit).getByRole('button', { name });
    await within(edit).findByRole('button', { name: 'Remove pauses (−6.0 s)' });
    expect(button('Render again')).toBeDisabled(); // nothing decided, nothing to do
    // The open pauses are cut when rendering, so they count for the length and its limit
    expect(within(edit).getByText('Length 30 s, 24 s after the cuts')).toBeInTheDocument();
    expect(within(edit).queryByText(/^Longer than the maximum/)).not.toBeInTheDocument();

    // Of a pause the clip now starts in, only the rest is removed; one before the start is gone
    await user.click(button('Start in the VOD 5 s later'));
    await user.click(button('Start in the VOD 1 s later'));
    expect(button('Remove pauses (−4.0 s)')).toBeInTheDocument();
    await user.click(button('Start in the VOD 5 s earlier'));
    await user.click(button('Start in the VOD 1 s earlier'));
    expect(button('Remove pauses (−6.0 s)')).toBeInTheDocument();

    // Keep the second pause; the others stay cut out
    await user.click(button(/^Suggested pause cut, 1:02:10/));
    expect(button('Remove pause (−2.0 s)')).toBeInTheDocument();
    await user.click(button('Keep pause'));
    expect(button('Remove pauses (−4.0 s)')).toBeInTheDocument();
    expect(within(edit).getByText(/^Longer than the maximum/)).toBeInTheDocument();
    await user.keyboard('{Control>}z{/Control}');
    expect(button('Remove pauses (−6.0 s)')).toBeInTheDocument();
    await user.keyboard('{Control>}y{/Control}');

    await user.click(button('Render again'));
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    expect(saved[0]?.[0]).toMatchObject({
      start: 3726,
      end: 3755,
      cuts_decided: true,
      segments: [
        { start: 3726, end: 3740 },
        { start: 3743, end: 3755 },
      ],
      sfx: [{ file: 'boom.wav', at: 9 }], // still at the same moment
    });

    // All kept after all: the effect is back at its time although the file has it moved
    await user.click(button('Keep pauses'));
    await user.click(button('Render again'));
    await waitFor(() => expect(saved).toHaveLength(2));
    expect(saved[1]?.[0]).toMatchObject({
      start: 3725,
      cuts_decided: true,
      segments: [{ start: 3725, end: 3755 }],
      sfx: [{ file: 'boom.wav', at: 10 }],
    });
  });

  it('edits by keyboard anywhere in the editor, but not in a field (#303)', async () => {
    const user = userEvent.setup();
    commands.set('settings_load', () => ({ config: { pipeline: {} } }));
    commands.set('assets_list', () => ({ dir: '', active_overlay: '', files: [] }));
    commands.set('review_load', () => [
      { start: 3725, end: 3755, hook: 'Hook 1', music: '', words: [], sfx: [] },
    ]);
    commands.set('review_proxy', () => ({
      file: 'D:/data/7/proxy/01_3695_3785.mp4',
      start: 0,
      end: 90,
    }));
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const trim = screen.getByRole('region', { name: 'Edit and render again' });
    await within(trim).findByRole('tab', { name: 'Audio' });
    const playhead = within(trim).getByRole('slider', { name: 'Playhead' });
    const now = () => Number(playhead.getAttribute('aria-valuenow'));
    const segmentCount = () => within(trim).getAllByRole('button', { name: /^Segment \d,/ }).length;
    // The keys work with the focus on any control of the editor
    within(trim).getByRole('button', { name: 'Split' }).focus();

    // Moving: a frame, a second, edges, start and end
    await user.keyboard('{ArrowRight}');
    expect(now()).toBeCloseTo(3725 + 1 / 30);
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}{ArrowLeft}');
    expect(now()).toBeCloseTo(3726);
    await user.keyboard('{End}');
    expect(now()).toBe(3755);
    await user.keyboard('{Home}');
    expect(now()).toBe(3725);

    // Editing: split twice, jump between the edges, set in and out
    await user.keyboard('{Shift>}' + '{ArrowRight}'.repeat(10) + '{/Shift}s');
    await user.keyboard('{Shift>}' + '{ArrowRight}'.repeat(10) + '{/Shift}{Control>}b{/Control}');
    expect(segmentCount()).toBe(3);
    await user.keyboard('{ArrowUp}');
    expect(now()).toBe(3735);
    await user.keyboard('{ArrowDown}{ArrowDown}');
    expect(now()).toBe(3755);
    await user.keyboard('{ArrowUp}{ArrowUp}{Shift>}{ArrowRight}{/Shift}i');
    expect(within(trim).getByRole('slider', { name: 'Start in the VOD' })).toHaveAttribute(
      'aria-valuenow',
      '3736',
    );
    expect(segmentCount()).toBe(2);
    await user.keyboard('{Control>}z{/Control}');
    expect(segmentCount()).toBe(3);
    await user.keyboard('{End}{Shift>}{ArrowLeft}{/Shift}o');
    expect(within(trim).getByRole('slider', { name: 'End in the VOD' })).toHaveAttribute(
      'aria-valuenow',
      '3754',
    );

    // Playback: Space and L play, K stops
    await user.click(within(trim).getByRole('button', { name: 'Load preview' }));
    within(trim).getByRole('button', { name: 'Split' }).focus();
    await user.keyboard(' ');
    expect(await within(trim).findByRole('button', { name: 'Pause' })).toBeInTheDocument();
    await user.keyboard('k');
    expect(await within(trim).findByRole('button', { name: 'Play' })).toBeInTheDocument();
    await user.keyboard('l');
    expect(await within(trim).findByRole('button', { name: 'Pause' })).toBeInTheDocument();
    await user.keyboard('j');
    expect(await within(trim).findByRole('button', { name: 'Play' })).toBeInTheDocument();

    // L while playing is faster; the play button starts at normal speed again, as Space does
    const speeds = () =>
      [...trim.querySelectorAll<HTMLVideoElement>('video[playsinline]')].map((v) => v.playbackRate);
    await user.keyboard(' ');
    await within(trim).findByRole('button', { name: 'Pause' });
    await user.keyboard('l');
    expect(speeds()).toEqual([2, 2]);
    await user.click(within(trim).getByRole('button', { name: 'Pause' }));
    await user.click(await within(trim).findByRole('button', { name: 'Play' }));
    await within(trim).findByRole('button', { name: 'Pause' });
    expect(speeds()).toEqual([1, 1]);
    await user.click(within(trim).getByRole('button', { name: 'Pause' }));

    // Not while typing: the letters go into the field
    await openTab(user, 'Text');
    const hook = screen.getByLabelText('Hook');
    await user.type(hook, ' sio?');
    expect(hook).toHaveValue('Hook 1 sio?');
    expect(segmentCount()).toBe(3);

    // ? opens the overview
    within(trim).getByRole('button', { name: 'Split' }).focus();
    await user.keyboard('?');
    const overview = screen.getByRole('dialog', { name: 'Keyboard shortcuts' });
    expect(within(overview).getByText('Split at the playhead')).toBeInTheDocument();
  });

  it('shows the safe zone of a platform and warns above its length (#326)', async () => {
    localStorage.clear();
    const user = userEvent.setup();
    commands.set('settings_load', () => ({ config: { pipeline: {} } }));
    commands.set('assets_list', () => ({ dir: '', active_overlay: '', files: [] }));
    commands.set('review_load', () => [
      { start: 3725, end: 3755, hook: 'Hook 1', music: '', words: [], sfx: [] },
    ]);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const trim = screen.getByRole('region', { name: 'Edit and render again' });
    await within(trim).findByRole('tab', { name: 'Audio' });
    const zone = 'Area YouTube Shorts leaves free';
    expect(within(trim).queryByRole('img', { name: zone })).toBeNull();
    await user.selectOptions(within(trim).getByLabelText('Post on'), 'YouTube Shorts');
    expect(within(trim).getByRole('img', { name: zone })).toBeInTheDocument();
    expect(localStorage.getItem('vod2clips.platform')).toBe('shorts');
    expect(
      within(trim).queryByText('Longer than recommended for YouTube Shorts (180 s).'),
    ).toBeNull();

    const end = within(trim).getByLabelText('End in the VOD', { selector: 'input' });
    await user.clear(end);
    await user.type(end, '1:06:00');
    await user.tab();
    expect(
      await within(trim).findByText('Longer than recommended for YouTube Shorts (180 s).'),
    ).toBeVisible();
    await user.selectOptions(within(trim).getByLabelText('Post on'), 'No guide');
    expect(
      within(trim).queryByText('Longer than recommended for YouTube Shorts (180 s).'),
    ).toBeNull();
    localStorage.clear();
  });

  it('splits at the playhead and loads the live preview (#292)', async () => {
    const user = userEvent.setup();
    const asked: unknown[] = [];
    commands.set('settings_load', () => ({ config: { pipeline: {} } }));
    commands.set('assets_list', () => ({ dir: '', active_overlay: '', files: [] }));
    commands.set('review_load', () => [
      { start: 3725, end: 3755, hook: 'Hook 1', music: '', words: [], sfx: [] },
    ]);
    commands.set('review_proxy', (args) => {
      asked.push(args);
      return { file: 'D:/data/7/proxy/01_3695_3785.mp4', start: 0, end: 90 };
    });
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const trim = screen.getByRole('region', { name: 'Edit and render again' });
    await within(trim).findByRole('tab', { name: 'Audio' });

    const playhead = within(trim).getByRole('slider', { name: 'Playhead' });
    expect(playhead).toHaveAttribute('aria-valuenow', '3725');
    playhead.focus();
    await user.keyboard('{Shift>}' + '{ArrowRight}'.repeat(5) + '{/Shift}');
    expect(playhead).toHaveAttribute('aria-valuenow', '3730');
    await user.click(within(trim).getByRole('button', { name: 'Split' }));
    expect(within(trim).getByRole('slider', { name: 'Start of segment 2' })).toHaveAttribute(
      'aria-valuenow',
      '3730',
    );

    const monitor = within(trim).getByLabelText('Live preview of the edited clip');
    expect(within(trim).getByRole('button', { name: 'Play' })).toBeDisabled();
    await user.click(within(monitor).getByRole('button', { name: 'Load preview' }));
    expect(asked).toEqual([{ vodId: '7', number: 1, start: 3695, end: 3785 }]);
    expect(monitor.querySelector('video')).toHaveAttribute(
      'src',
      `asset://localhost/${encodeURIComponent('D:/data/7/proxy/01_3695_3785.mp4')}`,
    );
    expect(within(trim).getByRole('button', { name: 'Play' })).toBeEnabled();
    expect(within(trim).getByText('0:05.0 / 0:30.0')).toBeInTheDocument();

    // The same moment as the render makes it, until the playhead moves (#316)
    const stills: unknown[] = [];
    commands.set('review_still', (args) => (stills.push(args), 'data:image/png;base64,AA=='));
    for (const v of monitor.querySelectorAll('video'))
      Object.defineProperties(v, { videoWidth: { value: 854 }, videoHeight: { value: 480 } });
    await user.click(within(trim).getByRole('button', { name: 'Compare with render' }));
    expect(await within(monitor).findByAltText('This frame as it is rendered')).toBeInTheDocument();
    expect(stills).toMatchObject([
      {
        vodId: '7',
        number: 1,
        at: 3730,
        request: { out: 5, duration: 30, layout: 'split', params: {}, clip: { overlay: 'Hook 1' } },
      },
    ]);
    playhead.focus();
    await user.keyboard('{ArrowRight}');
    expect(within(monitor).queryByAltText('This frame as it is rendered')).toBeNull();

    // Also while it plays: the playback stops for it
    const play = vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue();
    const pause = vi.spyOn(HTMLMediaElement.prototype, 'pause').mockReturnValue();
    await user.click(within(trim).getByRole('button', { name: 'Play' }));
    await within(trim).findByRole('button', { name: 'Pause' });
    await user.click(within(trim).getByRole('button', { name: 'Compare with render' }));
    expect(await within(monitor).findByAltText('This frame as it is rendered')).toBeInTheDocument();
    expect(within(trim).getByRole('button', { name: 'Play' })).toBeInTheDocument();
    play.mockRestore();
    pause.mockRestore();
  });

  it('warns when the track of the clip is gone from the music folder', async () => {
    const user = userEvent.setup();
    commands.set('settings_load', () => ({ config: { pipeline: {} } }));
    commands.set('assets_list', () => ({
      dir: '',
      active_overlay: '',
      files: [{ kind: 'music', name: 'other.mp3', path: '', size: 1, problem: null, family: null }],
    }));
    commands.set('review_load', () => [
      { start: 3725, end: 3755, hook: 'Hook 1', music: 'calm.mp3', words: [], sfx: [] },
    ]);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    await openTab(user, 'Audio');
    expect(await screen.findByText(/^“calm.mp3” is no longer in the music folder/)).toBeVisible();
    await user.selectOptions(screen.getByLabelText('Music'), 'other.mp3');
    expect(screen.queryByText(/is no longer in the music folder/)).toBeNull();
  });

  it('edits the sound effects and plays a track before choosing it (#223)', async () => {
    const user = userEvent.setup();
    const saved: unknown[] = [];
    const played: string[] = [];
    const players: { volume: number }[] = [];
    class FakeAudio {
      onended: (() => void) | null = null;
      volume = 1;
      constructor(public src: string) {
        players.push(this);
      }
      play() {
        played.push(this.src);
        return Promise.resolve();
      }
      pause() {
        played.push('pause');
      }
    }
    vi.stubGlobal('Audio', FakeAudio);
    commands.set('settings_load', () => ({ config: { pipeline: {} } }));
    const file = (kind: string, name: string) => ({
      kind,
      name,
      path: `D:/assets/${kind}/${name}`,
      size: 1,
      problem: null,
      family: null,
    });
    commands.set('assets_list', () => ({
      dir: 'D:/assets',
      active_overlay: '',
      files: [file('music', 'calm.mp3'), file('sfx', 'boom.wav'), file('sfx', 'ding.wav')],
    }));
    commands.set('review_load', () => [
      {
        start: 3725,
        end: 3755,
        hook: 'Hook 1',
        music: 'calm.mp3',
        words: [],
        sfx: [{ file: 'boom.wav', at: 2 }],
      },
    ]);
    commands.set('review_save', (args) => saved.push(args?.['clips']));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const trim = screen.getByRole('region', { name: 'Edit and render again' });

    await openTab(user, 'Audio');
    const listen = within(trim).getByRole('button', { name: 'Listen to calm.mp3' });
    await user.click(listen);
    expect(played).toEqual([`asset://localhost/${encodeURIComponent('D:/assets/music/calm.mp3')}`]);
    // The track plays at the clip's loudness and follows the slider (#321)
    expect(players[0]?.volume).toBeCloseTo(10 ** (-16 / 20));
    await fireEvent.input(within(trim).getByLabelText('Music volume'), {
      target: { value: '-20' },
    });
    expect(players[0]?.volume).toBeCloseTo(10 ** (-6 / 20));
    await user.click(within(trim).getByRole('button', { name: 'Stop calm.mp3' }));
    expect(played.at(-1)).toBe('pause');
    // Leaving the Audio tab stops the track (#297)
    await user.click(within(trim).getByRole('button', { name: 'Listen to calm.mp3' }));
    await openTab(user, 'Text');
    expect(played.at(-1)).toBe('pause');
    await openTab(user, 'Audio');

    await user.selectOptions(within(trim).getByLabelText('Sound effect'), 'ding.wav');
    await user.click(within(trim).getByRole('button', { name: 'Add sound effect' }));
    const [, at] = within(trim).getAllByLabelText('Seconds after the clip start');
    if (!at) throw new Error('no second effect');
    await user.clear(at);
    await user.type(at, '40');
    expect(within(trim).getByText('A sound effect lies after the end of the clip.')).toBeVisible();
    await user.clear(at);
    await user.type(at, '7.5');
    await user.click(within(trim).getByRole('button', { name: 'Render again' }));
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    expect(saved[0]).toMatchObject([
      {
        sfx: [
          { file: 'ding.wav', at: 2 },
          { file: 'boom.wav', at: 7.5 },
        ],
      },
    ]);
    vi.unstubAllGlobals();
  });

  it('asks before closing with edits that were not rendered (#226)', async () => {
    const user = userEvent.setup();
    commands.set('settings_load', () => ({ config: { pipeline: {} } }));
    commands.set('review_load', () => [{ start: 3725, end: 3755, hook: 'Hook 1', words: [] }]);
    commands.set('review_save', () => null);
    commands.set('jobs_render_clips', () => null);
    render(App);
    const open = await screen.findByRole('button', { name: 'Edit “Clip title 1”' });
    await user.click(open);
    await openTab(user, 'Text');
    await user.type(screen.getByLabelText('Hook'), '!');
    await user.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.getByRole('alertdialog')).toHaveTextContent('have not been rendered');
    await user.click(screen.getByRole('button', { name: 'Keep editing' }));
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
    expect(screen.getByLabelText('Hook')).toHaveValue('Hook 1!');

    await user.click(screen.getByRole('button', { name: 'Close' }));
    await user.click(screen.getByRole('button', { name: 'Discard changes' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());

    // Edits that are queued are not lost: no question.
    await user.click(open);
    await openTab(user, 'Text');
    await user.type(screen.getByLabelText('Hook'), '?');
    await user.click(screen.getByRole('button', { name: 'Render again' }));
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Close' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  });

  it('marks several clips and runs batch actions on them (#329)', async () => {
    const user = userEvent.setup();
    const rendered: unknown[] = [];
    const sent: unknown[] = [];
    const revealed: unknown[] = [];
    commands.set('jobs_render_clips', (args) => {
      rendered.push([args?.['vodId'], args?.['clips']]);
      return { state: { state: 'idle' }, pending: [] };
    });
    commands.set('tiktok_upload_draft', (args) => sent.push(args?.['path']) && 'id');
    commands.set('clip_reveal', (args) => revealed.push(args?.['path']));
    render(App);
    const card = async (n: number) =>
      screen.findByRole('button', { name: new RegExp(`^(?!Edit|Mark).*Clip title ${n}`) });
    await user.click(await card(1));
    expect(screen.queryByRole('toolbar')).not.toBeInTheDocument();
    await user.keyboard('{Shift>}');
    await user.click(await card(3));
    await user.keyboard('{/Shift}');
    const bar = screen.getByRole('toolbar', { name: 'Actions for the marked clips' });
    expect(within(bar).getByText('3 clips marked')).toBeInTheDocument();
    await user.keyboard('{Control>}');
    await user.click(await card(2));
    await user.keyboard('{/Control}');
    expect(await card(2)).toHaveAttribute('aria-pressed', 'false');

    await user.click(within(bar).getByRole('button', { name: 'Render again' }));
    expect(rendered).toEqual([['7', [1, 3]]]);
    expect(await screen.findByText('Queued to render again: 2.')).toBeInTheDocument();
    const change = { vod_id: '7', status: 'error', out_dir: null, partial: true };
    emit('jobs://vods', [{ ...change, error: 'vod_failed: no network' }]);
    expect(await screen.findByText('Rendering again failed: no network')).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByText('Queued to render again: 2.')).toBeNull());

    // clip 3 has no file left: it is skipped
    await user.click(within(bar).getByRole('button', { name: 'Send as TikTok drafts' }));
    await waitFor(() => expect(sent).toEqual(['D:/out/7/mit_musik/01_a.mp4']));
    await user.click(within(bar).getByRole('button', { name: 'Show in folder' }));
    expect(revealed).toEqual(['D:/out/7/mit_musik/01_a.mp4']);

    await user.click(within(bar).getByRole('button', { name: 'Clear marks' }));
    expect(screen.queryByRole('toolbar')).not.toBeInTheDocument();
  });

  it('sends at most five TikTok drafts at once and says where a refusal stopped (#329)', async () => {
    const user = userEvent.setup();
    commands.set('clips_list', () => [1, 2, 3, 4, 5, 6, 7].map((n) => clip(n)));
    const sent: unknown[] = [];
    let refuseAfter = Infinity;
    commands.set('tiktok_upload_draft', (args) => {
      if (sent.length >= refuseAfter) throw 'TikTok allows at most 5 drafts in 24 hours';
      sent.push(args?.['path']);
      return 'id';
    });
    render(App);
    const card = async (n: number) =>
      screen.findByRole('button', { name: new RegExp(`^(?!Edit|Mark).*Clip title ${n}`) });
    await user.click(await card(1));
    await user.keyboard('{Shift>}');
    await user.click(await card(7));
    await user.keyboard('{/Shift}');
    const send = within(screen.getByRole('toolbar')).getByRole('button', {
      name: 'Send as TikTok drafts',
    });

    await user.click(send);
    await waitFor(() => expect(sent).toHaveLength(5));
    expect(
      await screen.findByText(/Sent to your TikTok inbox: 5\..*so 2 were not sent/),
    ).toBeInTheDocument();

    sent.length = 0;
    refuseAfter = 2;
    await user.click(send);
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Stopped after 2 of 5: TikTok allows at most 5 drafts in 24 hours',
    );
  });

  it('deletes marked clips for good only after a second click (#329)', async () => {
    const user = userEvent.setup();
    const deleted: unknown[] = [];
    commands.set('clips_delete', (args) => {
      deleted.push(args?.['clips']);
      return 1; // one of the two has files outside the output folder
    });
    render(App);
    const card = async (n: number) =>
      screen.findByRole('button', { name: new RegExp(`^(?!Edit|Mark).*Clip title ${n}`) });
    await user.click(await card(1));
    await user.keyboard('{Control>}');
    await user.click(await card(2));
    await user.keyboard('{/Control}');
    const bar = screen.getByRole('toolbar');
    await user.click(within(bar).getByRole('button', { name: 'Delete' }));
    expect(deleted).toEqual([]);
    await user.click(within(bar).getByRole('button', { name: 'Delete 2 clips for good?' }));
    expect(deleted).toEqual([
      [
        { vod_id: '7', index: 1 },
        { vod_id: '7', index: 2 },
      ],
    ]);
    expect(
      await screen.findByText(
        'Deleted: 1. 1 kept because their files are outside the output folder.',
      ),
    ).toBeInTheDocument();
  });

  it('opens the file and the Resolve package in Explorer', async () => {
    const user = userEvent.setup();
    const revealed: unknown[] = [];
    commands.set('clip_reveal', (args) => revealed.push(args?.['path']));
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    await user.click(screen.getByRole('button', { name: 'Show in Explorer' }));
    await user.click(screen.getByRole('button', { name: 'Open Resolve package' }));
    expect(revealed).toEqual(['D:/out/7/mit_musik/01_a.mp4', 'D:/out/7/resolve/01_a']);
  });

  it('opens a clip in the installed editors (#129)', async () => {
    const user = userEvent.setup();
    const opened: unknown[] = [];
    commands.set('clip_editors', () => ['resolve', 'premiere']);
    commands.set('clips_list', () => [clip(1), clip(2, { premiere: false })]);
    commands.set('clip_open_in', (args) => {
      opened.push(args);
      if (args?.['editor'] === 'premiere') throw 'could not start the program';
    });
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    await user.click(await screen.findByRole('button', { name: 'Open in DaVinci Resolve' }));
    expect(await screen.findByText(/Workspace > Scripts > VOD2Clips Import/)).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Open in Premiere Pro' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('could not start the program');
    const clipArgs = { package: 'D:/out/7/resolve/01_a', vodId: '7' };
    expect(opened).toEqual([
      { editor: 'resolve', ...clipArgs },
      { editor: 'premiere', ...clipArgs },
    ]);
    // A package from before the Premiere export.
    await user.click(screen.getByRole('button', { name: 'Close' }));
    await user.click(screen.getByRole('button', { name: 'Edit “Clip title 2”' }));
    expect(screen.getByRole('button', { name: 'Open in DaVinci Resolve' })).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Open in Premiere Pro' })).toBeNull();
  });

  it('offers no button for editors that are not installed (#129)', async () => {
    commands.set('clip_editors', () => []);
    render(App);
    await userEvent
      .setup()
      .click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    expect(screen.getByRole('button', { name: 'Open Resolve package' })).toBeVisible();
    expect(screen.queryByRole('button', { name: /Open in/ })).toBeNull();
  });

  it('offers no version switch or Resolve button when there is only one file', async () => {
    const user = userEvent.setup();
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 2”' }));
    expect(screen.queryByRole('button', { name: 'With music' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Open Resolve package' })).not.toBeInTheDocument();
  });

  it('explains a clip whose files are gone', async () => {
    const user = userEvent.setup();
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 3”' }));
    expect(screen.getByText('The video file was moved or deleted.')).toBeInTheDocument();
  });

  it('extends a clip, saves the new times and renders only this clip again', async () => {
    const user = userEvent.setup();
    const selection = [1, 2, 3].map((n) => ({
      start: 3725,
      end: 3755,
      title: `t${n}`,
      cut_seconds: 20,
    }));
    const saved: unknown[] = [];
    const rendered: unknown[] = [];
    commands.set('settings_load', () => ({
      config: { pipeline: { clip_min_seconds: 15, clip_max_seconds: 40 } },
    }));
    commands.set('review_load', () => structuredClone(selection));
    commands.set('review_save', (args) => saved.push(args?.['clips']));
    commands.set('jobs_render_clips', (args) => rendered.push([args?.['vodId'], args?.['clips']]));
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 2”' }));
    const trim = screen.getByRole('region', { name: 'Edit and render again' });
    const again = within(trim).getByRole('button', { name: 'Render again' });
    expect(again).toBeDisabled(); // nothing changed yet

    await user.click(within(trim).getByRole('button', { name: 'Start in the VOD 5 s earlier' }));
    await user.click(within(trim).getByRole('button', { name: 'End in the VOD 1 s later' }));
    expect(within(trim).getByText('Length 36 s')).toBeInTheDocument();
    await user.click(within(trim).getByRole('button', { name: 'End in the VOD 5 s later' }));
    // Longer than the automatic limit is only a note (#227)
    expect(
      await within(trim).findByText(/^Longer than the maximum clip length \(40 s\)\./),
    ).toBeVisible();
    expect(again).toBeEnabled();
    await user.click(within(trim).getByRole('button', { name: 'End in the VOD 5 s earlier' }));

    await user.click(again);
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    const clips = saved[0] as { start: number; end: number; cut_seconds: unknown }[];
    expect(clips[1]).toMatchObject({ start: 3720, end: 3756, cut_seconds: null });
    expect(clips[0]).toMatchObject({ start: 3725, end: 3755 });
    expect(rendered).toEqual([['7', [2]]]);
  });

  it('edits hook and subtitles with a live preview and renders the clip again (#131)', async () => {
    const user = userEvent.setup();
    const word = (t: number, w: string) => ({ start: t, end: t + 0.4, word: ` ${w}` });
    const selection = [1, 2].map((n) => ({
      start: 3725,
      end: 3755,
      title: `t${n}`,
      hook: `Hook ${n}`,
      caption: '',
      reason: '',
      music: '',
      sfx: [],
      words: [word(3726, 'hello'), word(3727, 'there'), word(3728, 'chat'), word(3729, 'friends')],
      words_edited: false,
    }));
    const saved: unknown[] = [];
    commands.set('settings_load', () => ({
      config: {
        pipeline: {
          clip_min_seconds: 15,
          clip_max_seconds: 40,
          subtitles: { enabled: true, words_per_chunk: 2, uppercase: true },
          title_overlay: { enabled: true, style: 'box', size: 80, position: 'above', gap: 14 },
        },
      },
    }));
    commands.set('review_load', () => structuredClone(selection));
    commands.set('review_save', (args) => saved.push(args?.['clips']));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 2”' }));
    const edit = screen.getByRole('region', { name: 'Edit and render again' });
    await within(edit).findByRole('tab', { name: 'Audio' });
    await openTab(user, 'Text');
    const subtitles = within(edit).getByLabelText('Subtitles');
    expect(subtitles).toHaveValue('hello there chat friends');
    const words = within(edit).getByRole('group', { name: 'Subtitle preview' });
    expect(words).toHaveTextContent('HELLO THERE');
    await user.click(within(edit).getByRole('button', { name: 'Next part of the subtitles' }));
    expect(words).toHaveTextContent('CHAT FRIENDS');
    expect(within(edit).getByText('Part 2 of 2')).toBeVisible();

    const hook = within(edit).getByLabelText('Hook');
    expect(hook).toHaveValue('Hook 2');
    await user.clear(hook);
    await user.type(hook, 'NOBODY SAW THAT');
    expect(within(edit).getByRole('group', { name: 'Hook preview' })).toHaveTextContent(
      'NOBODY SAW THAT',
    );
    await user.clear(subtitles);
    await user.type(subtitles, 'hello there everyone');
    expect(within(edit).getByText('Part 2 of 2')).toBeVisible();

    // Hook and subtitles moved up and down by hand (#225)
    const hookHeight = within(edit).getByRole('slider', {
      name: 'Hook height (drag or arrow keys)',
    });
    expect(hookHeight).toHaveAttribute('aria-valuenow', '560'); // above the seam at 620
    hookHeight.focus();
    await user.keyboard('{ArrowDown}');
    expect(hookHeight).toHaveAttribute('aria-valuenow', '570');
    const subHeight = within(edit).getByRole('slider', {
      name: 'Subtitle height (drag or arrow keys)',
    });
    subHeight.focus();
    await user.keyboard('{Shift>}{ArrowUp}{/Shift}');
    expect(subHeight).toHaveAttribute('aria-valuenow', '1100');
    await user.click(
      within(edit).getByRole('button', { name: 'Subtitles back to the default height' }),
    );
    expect(subHeight).toHaveAttribute('aria-valuenow', '1150');
    subHeight.focus();
    await user.keyboard('{Shift>}{ArrowUp}{/Shift}');

    await user.click(within(edit).getByRole('button', { name: 'Render again' }));
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    const clip = (saved[0] as Record<string, unknown>[])[1];
    expect(clip).toMatchObject({
      hook: 'NOBODY SAW THAT',
      words_edited: true,
      start: 3725,
      hook_y: 570,
      subtitle_y: 1100,
    });
    expect((clip?.['words'] as { word: string }[]).map((w) => w.word)).toEqual([
      ' hello',
      ' there',
      ' everyone',
    ]);
    expect(clip).not.toHaveProperty('cut_seconds', null);
    expect((saved[0] as Record<string, unknown>[])[0]).toMatchObject({ hook: 'Hook 1' });
  });

  it('chooses a layout for two selected segments (#309)', async () => {
    const user = userEvent.setup();
    const saved: Record<string, unknown>[][] = [];
    commands.set('settings_load', () => ({ config: { pipeline: { clip_min_seconds: 15 } } }));
    commands.set('review_load', () => [
      { start: 3725, end: 3755, title: 't1' },
      { start: 3725, end: 3755, title: 't2', removed: [[3735, 3740]] },
    ]);
    commands.set('review_save', (args) => saved.push(args?.['clips'] as Record<string, unknown>[]));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 2”' }));
    const edit = screen.getByRole('region', { name: 'Edit and render again' });
    await user.click(await within(edit).findByRole('tab', { name: 'Layout' }));
    expect(within(edit).getByText('Layout of segment 1')).toBeVisible();
    const first = within(edit).getByRole('button', { name: /^Segment 1/ });
    const second = within(edit).getByRole('button', { name: /^Segment 2/ });
    await user.click(first);
    await user.keyboard('{Shift>}');
    await user.click(second);
    await user.keyboard('{/Shift}');
    expect(within(edit).getByText('Layout of segments 1, 2')).toBeVisible();
    await user.click(within(edit).getByRole('button', { name: 'Blurred background' }));
    // Still selected: only the second one becomes the full camera
    expect(first).toHaveAttribute('aria-pressed', 'true');
    expect(first).toHaveAccessibleName(/Blurred background$/);
    await user.click(second);
    await user.click(within(edit).getByRole('button', { name: 'Full camera' }));
    await user.click(within(edit).getByRole('button', { name: 'Undo' }));
    expect(second).toHaveAccessibleName(/Blurred background$/);
    await user.click(within(edit).getByRole('button', { name: 'Redo' }));
    await user.click(within(edit).getByRole('button', { name: 'Render again' }));
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    expect(saved[0]?.[1]?.['segments']).toEqual([
      { start: 3725, end: 3735, layout: 'blur' },
      { start: 3740, end: 3755, layout: 'fullcam' },
    ]);
  });

  it('cuts words out of the video, undoes it and removes filler words (#311)', async () => {
    const user = userEvent.setup();
    const saved: Record<string, unknown>[][] = [];
    const word = (n: number, w: string) => ({ start: 3726 + n, end: 3727 + n, word: ` ${w}` });
    const words = ['so', 'ähm', 'das', 'war', 'gut'].map((w, n) => word(n, w));
    const clip = { start: 3725, end: 3755, title: 't', words };
    commands.set('settings_load', () => ({
      config: { pipeline: { clip_min_seconds: 15, language: 'de' } },
    }));
    commands.set('review_load', () => structuredClone([clip, clip]));
    commands.set('review_save', (args) => saved.push(args?.['clips'] as Record<string, unknown>[]));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 2”' }));
    const edit = screen.getByRole('region', { name: 'Edit and render again' });
    await user.click(await within(edit).findByRole('tab', { name: 'Transcript' }));
    const transcript = within(edit).getByRole('toolbar', { name: 'Transcript' });

    await user.click(within(transcript).getByRole('button', { name: 'das' }));
    expect(within(edit).getByRole('slider', { name: 'Playhead' })).toHaveAttribute(
      'aria-valuenow',
      '3728',
    );
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}{Delete}');
    expect(within(transcript).getByRole('button', { name: 'das (cut)' })).toBeVisible();
    expect(within(transcript).getByRole('button', { name: 'war (cut)' })).toBeVisible();
    await user.click(within(edit).getByRole('button', { name: 'Undo' }));
    expect(within(transcript).getByRole('button', { name: 'war' })).toBeVisible();

    await user.click(within(edit).getByRole('button', { name: 'Find filler words' }));
    expect(within(transcript).queryByRole('button', { name: /cut/ })).toBeNull(); // only marked
    await user.click(
      within(edit).getByRole('button', { name: 'Remove marked filler words: 1 (1.0 s)' }),
    );
    expect(within(transcript).getByRole('button', { name: 'ähm (cut)' })).toBeVisible();
    await user.click(within(edit).getByRole('button', { name: 'Render again' }));
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    expect(saved[0]?.[1]).toMatchObject({ removed: [[3727, 3728]], words, segments: [] });
  });

  it('moves the game area and applies it to all segments with the layout (#310)', async () => {
    const user = userEvent.setup();
    const saved: Record<string, unknown>[][] = [];
    const segment = (start: number, end: number) => ({ start, end, layout: 'crop' });
    commands.set('settings_load', () => ({ config: { pipeline: { clip_min_seconds: 15 } } }));
    commands.set('review_load', () => [
      { start: 3725, end: 3755, title: 't1' },
      {
        start: 3725,
        end: 3755,
        title: 't2',
        removed: [[3735, 3740]],
        segments: [segment(3725, 3735), segment(3740, 3755)],
      },
    ]);
    commands.set('review_save', (args) => saved.push(args?.['clips'] as Record<string, unknown>[]));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 2”' }));
    const edit = screen.getByRole('region', { name: 'Edit and render again' });
    await user.click(await within(edit).findByRole('tab', { name: 'Layout' }));
    expect(within(edit).getByRole('button', { name: 'Render again' })).toBeDisabled();
    const area = within(edit).getByRole('button', { name: /^Game area/ });
    area.focus();
    await user.keyboard('{ArrowLeft}{Shift>}{ArrowLeft}{/Shift}');
    expect(area).toHaveFocus();
    await user.click(
      within(edit).getByRole('button', { name: 'Apply to all segments with this layout' }),
    );
    await user.click(within(edit).getByRole('button', { name: 'Render again' }));
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    const [first, second] = saved[0]?.[1]?.['segments'] as { crop: { game: { x: number } } }[];
    expect(first?.crop.game).toMatchObject({ x: 0.3318, y: 0, w: 0.30641 });
    expect(second?.crop).toEqual(first?.crop);
  });

  it('drags the hook in the monitor, before the preview is loaded, as one step (#305)', async () => {
    const user = userEvent.setup();
    commands.set('settings_load', () => ({
      config: { pipeline: { title_overlay: { enabled: true, size: 80, gap: 14 } } },
    }));
    commands.set('review_load', () => [
      {
        start: 3725,
        end: 3755,
        hook: 'Hook 1',
        words: [{ start: 3726, end: 3726.4, word: ' hello' }],
      },
    ]);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const edit = screen.getByRole('region', { name: 'Edit and render again' });
    await within(edit).findByRole('tab', { name: 'Audio' });
    const monitor = within(edit).getByLabelText('Live preview of the edited clip');
    const hook = within(monitor).getByRole('slider', { name: 'Hook height (drag or arrow keys)' });
    // Shown twice as large as 216×384: 1 px on the screen is 2.5 px of the 1920 px frame.
    const frame = within(monitor).getByRole('group', { name: 'Hook preview' });
    vi.spyOn(frame, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 100, 432, 768));
    const now = () => Number(hook.getAttribute('aria-valuenow'));
    const before = now();
    await fireEvent.pointerDown(hook, { pointerId: 1, clientY: 300 });
    await fireEvent.pointerMove(hook, { pointerId: 1, clientY: 320 });
    await fireEvent.pointerMove(hook, { pointerId: 1, clientY: 340 });
    await fireEvent.pointerUp(hook, { pointerId: 1 });
    expect(now()).toBe(before + 100);
    await user.click(within(edit).getByRole('button', { name: 'Undo' }));
    expect(now()).toBe(before);
    expect(within(edit).getByRole('button', { name: 'Undo' })).toBeDisabled();

    // No words are spoken at the start: the Text tab shows the subtitles to place them.
    const subtitles = () => within(monitor).queryByRole('group', { name: 'Subtitle preview' });
    expect(subtitles()).toBeNull();
    await openTab(user, 'Text');
    expect(subtitles()).toHaveTextContent('HELLO');
  });

  it('shows the subtitles as the render groups them after a cut', async () => {
    const user = userEvent.setup();
    const word = (t: number, w: string) => ({ start: t, end: t + 0.5, word: ` ${w}` });
    commands.set('settings_load', () => ({
      config: {
        pipeline: {
          subtitles: { enabled: true, words_per_chunk: 2, highlight_color: '&H00D84FFF' },
        },
      },
    }));
    commands.set('review_load', () => [
      {
        start: 3725,
        end: 3755,
        hook: 'Hook 1',
        words: [
          word(3725, 'hello'),
          word(3725.5, 'there'),
          { ...word(3726, 'chat'), end: 3726.95 },
          word(3726.95, 'now'),
        ],
        removed: [[3725.5, 3726]],
      },
    ]);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const edit = screen.getByRole('region', { name: 'Edit and render again' });
    await within(edit).findByRole('tab', { name: 'Audio' });
    const shown = within(edit).getByRole('group', { name: 'Subtitle preview' });
    expect(shown).toHaveTextContent(/^HELLO CHAT$/);

    // The word spoken at the playhead is highlighted, as in the render
    const highlighted = () =>
      [...shown.querySelectorAll<HTMLElement>('span > span')]
        .filter((w) => w.style.color === 'rgb(255, 79, 216)')
        .map((w) => w.textContent.trim());
    expect(highlighted()).toEqual(['HELLO']);
    within(edit).getByRole('slider', { name: 'Playhead' }).focus();
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}');
    expect(highlighted()).toEqual(['CHAT']);

    // The next part takes over as soon as it starts, though a part stays a little after its end
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}');
    expect(shown).toHaveTextContent(/^NOW$/);
    expect(highlighted()).toEqual(['NOW']);
  });

  it('moves the time of a single word and renders the clip again (#131)', async () => {
    const user = userEvent.setup();
    const word = (t: number, w: string) => ({ start: t, end: t + 0.4, word: ` ${w}` });
    const words = [word(3726, 'hello'), word(3726.5, 'there'), word(3728, 'chat')];
    const saved: unknown[] = [];
    commands.set('settings_load', () => ({
      config: { pipeline: { subtitles: { enabled: true, words_per_chunk: 2 } } },
    }));
    commands.set('review_load', () => [
      { start: 3725, end: 3755, hook: 'Hook 1', words: structuredClone(words) },
    ]);
    commands.set('review_save', (args) => saved.push(args?.['clips']));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const edit = screen.getByRole('region', { name: 'Edit and render again' });
    await within(edit).findByRole('tab', { name: 'Audio' });
    await openTab(user, 'Text');
    const start = within(edit).getByLabelText('Start of “there”');
    expect(start).toHaveValue(1.5);
    expect(within(edit).queryByLabelText('Start of “chat”')).toBeNull(); // the next part
    const again = within(edit).getByRole('button', { name: 'Render again' });
    expect(again).toBeDisabled();

    await fireEvent.change(start, { target: { value: '1.2' } });
    expect(within(edit).getByLabelText('End of “hello”')).toHaveValue(1.2);
    // Not past the end of the word: the field shows the time the word got.
    await fireEvent.change(start, { target: { value: '9' } });
    expect(start).toHaveValue(1.85);
    // The pause before it is now long enough for a part of its own, which is the one shown.
    expect(within(edit).getByText('Part 2 of 3')).toBeVisible();
    expect(start).toBeInTheDocument();
    await fireEvent.change(start, { target: { value: '1.2' } });

    // Editing the text afterwards keeps the new time.
    const text = within(edit).getByLabelText('Subtitles');
    await user.type(text, '!');
    await user.click(again);
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    expect((saved[0] as Record<string, unknown>[])[0]).toMatchObject({
      words_edited: true,
      words: [
        { start: 3726, end: 3726.2, word: ' hello' },
        { start: 3726.2, end: 3726.9, word: ' there' },
        { start: 3728, end: 3728.4, word: ' chat!' },
      ],
    });
  });

  it('moves word times on the subtitle track and opens a word from there (#312)', async () => {
    const user = userEvent.setup();
    const word = (t: number, w: string) => ({ start: t, end: t + 0.4, word: ` ${w}` });
    const words = [word(3726, 'hello'), word(3726.5, 'there'), word(3728, 'chat')];
    const saved: unknown[] = [];
    commands.set('settings_load', () => ({
      config: { pipeline: { subtitles: { enabled: true, words_per_chunk: 2 } } },
    }));
    commands.set('review_load', () => [
      { start: 3725, end: 3755, hook: 'Hook 1', words: structuredClone(words) },
    ]);
    commands.set('review_save', (args) => saved.push(args?.['clips']));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const edit = screen.getByRole('region', { name: 'Edit and render again' });
    const end = await within(edit).findByRole('slider', { name: 'Subtitle end of “there”' });
    end.focus();
    await user.keyboard('{ArrowRight}{ArrowRight}');
    expect(end).toHaveAttribute('aria-valuenow', '3726.96');
    expect(end).toHaveFocus();
    // A second further it stops at the next word and shortens it
    await user.keyboard('{Shift>}{ArrowRight}{ArrowRight}{/Shift}');
    expect(within(edit).getByRole('slider', { name: 'Subtitle end of “there”' })).toHaveFocus();
    await user.click(within(edit).getByRole('button', { name: 'Undo' }));

    const block = within(edit).getByRole('button', { name: 'hello there' });
    block.focus();
    await user.keyboard('{Enter}');
    expect(within(edit).getByLabelText('Start of “hello”')).toHaveFocus();

    await user.click(within(edit).getByRole('button', { name: 'Render again' }));
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    expect((saved[0] as Record<string, unknown>[])[0]).toMatchObject({ words_edited: true });
  });

  it('shows the hook only for part of the clip (#313)', async () => {
    const user = userEvent.setup();
    const saved: unknown[] = [];
    commands.set('review_load', () => [{ start: 3725, end: 3755, hook: 'Hook 1', words: [] }]);
    commands.set('review_save', (args) => saved.push(args?.['clips']));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const edit = screen.getByRole('region', { name: 'Edit and render again' });
    const monitor = within(edit).getByLabelText('Live preview of the edited clip');
    const hook = () => within(monitor).queryByRole('group', { name: 'Hook preview' });
    const start = await within(edit).findByRole('slider', { name: 'Start of the hook' });
    expect(hook()).not.toBeNull();
    start.focus();
    await user.keyboard('{Shift>}{ArrowRight}{ArrowRight}{/Shift}');
    expect(start).toHaveAttribute('aria-valuenow', '2');
    expect(hook()).toBeNull(); // the playhead is at the start
    within(edit)
      .getByRole('button', { name: /^Hook from/ })
      .focus();
    await user.keyboard('{Shift>}{ArrowLeft}{/Shift}');
    expect(start).toHaveAttribute('aria-valuenow', '1');
    await user.click(within(edit).getByRole('button', { name: 'Render again' }));
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    expect((saved[0] as Record<string, unknown>[])[0]).toMatchObject({
      hook_start: 1,
      hook_end: 29,
    });

    await openTab(user, 'Text');
    await user.click(
      within(edit).getByRole('button', { name: 'Show the hook for the whole clip' }),
    );
    expect(hook()).not.toBeNull();
  });

  it('places the music and the effects on the audio track (#314)', async () => {
    const user = userEvent.setup();
    const saved: unknown[] = [];
    const file = (kind: string, name: string) => ({ kind, name, path: `D:\\${name}`, size: 1 });
    commands.set('assets_list', () => ({
      dir: 'D:',
      active_overlay: '',
      files: [file('music', 'calm.mp3'), file('music', 'fast.mp3'), file('sfx', 'boom.wav')],
    }));
    commands.set('review_load', () => [
      {
        start: 3725,
        end: 3755,
        hook: 'Hook 1',
        music: 'calm.mp3',
        words: [],
        sfx: [
          { file: 'boom.wav', at: 2 },
          { file: 'boom.wav', at: 9 },
        ],
      },
    ]);
    commands.set('review_save', (args) => saved.push(args?.['clips']));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const edit = screen.getByRole('region', { name: 'Edit and render again' });
    const music = await within(edit).findByRole('slider', { name: 'Start in the track' });
    music.focus();
    await user.keyboard('{Shift>}{ArrowRight}{ArrowRight}{/Shift}{ArrowRight}');
    expect(music).toHaveAttribute('aria-valuenow', '2.1');

    const effects = () => within(edit).getAllByRole('slider', { name: 'Sound effect boom.wav' });
    effects()[0]?.focus();
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}');
    expect(effects()[0]).toHaveAttribute('aria-valuenow', '3');
    effects()[1]?.focus();
    await user.keyboard('{Delete}');
    expect(effects()).toHaveLength(1);

    await user.click(within(edit).getByRole('button', { name: 'Render again' }));
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    expect((saved[0] as Record<string, unknown>[])[0]).toMatchObject({
      music_offset: 2.1,
      sfx: [{ file: 'boom.wav', at: 3 }],
    });

    // A reset brings back the stored music and effects too.
    await user.click(within(edit).getByRole('button', { name: 'Reset' }));
    expect(music).toHaveAttribute('aria-valuenow', '0');
    expect(effects().map((e) => e.getAttribute('aria-valuenow'))).toEqual(['2', '9']);
    expect(within(edit).queryByRole('button', { name: 'Reset' })).toBeNull();
  });

  it('keeps the effects on their moment when the start moves (#440)', async () => {
    const user = userEvent.setup();
    const saved: unknown[] = [];
    commands.set('review_load', () => [
      {
        start: 3725,
        end: 3755,
        hook: 'Hook 1',
        music: '',
        words: [],
        sfx: [
          { file: 'boom.wav', at: 2 },
          { file: 'boom.wav', at: 9 },
        ],
      },
    ]);
    commands.set('review_save', (args) => saved.push(args?.['clips']));
    commands.set('jobs_render_clips', () => null);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const edit = screen.getByRole('region', { name: 'Edit and render again' });
    const times = () =>
      within(edit)
        .getAllByRole('slider', { name: 'Sound effect boom.wav' })
        .map((e) => e.getAttribute('aria-valuenow'));
    await waitFor(() => expect(times()).toEqual(['2', '9']));
    const start = (by: string) =>
      user.click(within(edit).getByRole('button', { name: new RegExp(`^Start.* ${by}`) }));

    await start('5 s earlier');
    expect(times()).toEqual(['7', '14']);
    await start('5 s later');
    await start('5 s later');
    expect(times()).toEqual(['4']); // the first lies before the start
    await user.click(within(edit).getByRole('button', { name: 'Undo' }));
    expect(times()).toEqual(['2', '9']);
    expect(within(edit).queryByRole('button', { name: 'Reset' })).toBeNull();
    await start('1 s later');

    await user.click(within(edit).getByRole('button', { name: 'Render again' }));
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    expect(saved[0]).toMatchObject([
      {
        start: 3726,
        sfx: [
          { file: 'boom.wav', at: 1 },
          { file: 'boom.wav', at: 8 },
        ],
      },
    ]);
  });

  it('drags the start and end of a clip on the timeline and moves them with the keys (#172)', async () => {
    const user = userEvent.setup();
    commands.set('settings_load', () => ({
      config: { pipeline: { clip_min_seconds: 15, clip_max_seconds: 40 } },
    }));
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 2”' }));
    const trim = screen.getByRole('region', { name: 'Edit and render again' });
    const start = within(trim).getByRole('slider', { name: 'Start in the VOD' });
    const end = within(trim).getByRole('slider', { name: 'End in the VOD' });
    expect(start).toHaveAttribute('aria-valuetext', '1:02:05.0');

    // The strip shows 30 s around the clip (3695–3785 s) on 900 px: 10 px per second.
    const strip = start.parentElement as HTMLElement;
    vi.spyOn(strip, 'getBoundingClientRect').mockReturnValue({
      left: 100,
      width: 900,
      top: 0,
      height: 40,
      right: 1000,
      bottom: 40,
      x: 100,
      y: 0,
      toJSON: () => ({}),
    });
    await fireEvent.pointerDown(end, { pointerId: 1, clientX: 700 });
    await fireEvent.pointerMove(strip, { pointerId: 1, clientX: 803 }); // 3765.3 s, on a frame
    await fireEvent.pointerUp(strip, { pointerId: 1 });
    const now = (el: HTMLElement) => Number(el.getAttribute('aria-valuenow'));
    expect(now(end)).toBeCloseTo(3765.3);
    expect(
      await within(trim).findByText(/^Longer than the maximum clip length \(40 s\)\./),
    ).toBeVisible();

    // An edge cannot pass the other one: a segment stays 0.2 s long.
    await fireEvent.pointerDown(start, { pointerId: 2, clientX: 400 });
    await fireEvent.pointerMove(strip, { pointerId: 2, clientX: 990 });
    await fireEvent.pointerUp(strip, { pointerId: 2 });
    expect(now(start)).toBeCloseTo(3765.1);

    // Near the playhead, an edge snaps to it; with Alt it does not (#301).
    await fireEvent.pointerDown(start, { pointerId: 3, clientX: 900 });
    await fireEvent.pointerMove(strip, { pointerId: 3, clientX: 403 }); // 3725.3 s
    await fireEvent.pointerUp(strip, { pointerId: 3 });
    expect(now(start)).toBe(3725);
    await fireEvent.pointerDown(start, { pointerId: 4, clientX: 400 });
    await fireEvent.pointerMove(strip, { pointerId: 4, clientX: 403, altKey: true });
    await fireEvent.pointerUp(strip, { pointerId: 4 });
    expect(now(start)).toBeCloseTo(3725.3);

    // A press on the strip moves the playhead.
    await fireEvent.pointerDown(strip, { pointerId: 5, clientX: 300 });
    await fireEvent.pointerUp(strip, { pointerId: 5 });
    expect(within(trim).getByRole('slider', { name: 'Playhead' })).toHaveAttribute(
      'aria-valuenow',
      '3715',
    );

    await user.click(within(trim).getByRole('button', { name: 'Reset' }));
    start.focus();
    // A frame, then a second
    await user.keyboard('{ArrowRight}{Shift>}{ArrowRight}{/Shift}');
    expect(now(start)).toBeCloseTo(3726 + 1 / 30);

    // Undo and redo (#296): each key press is a step, a drag is one step however far it goes,
    // and the reset can be undone too.
    await user.keyboard('{Control>}z{/Control}');
    expect(now(start)).toBeCloseTo(3725 + 1 / 30);
    await user.keyboard('{Control>}z{/Control}{Control>}z{/Control}');
    expect(now(start)).toBeCloseTo(3725.3);
    expect(now(end)).toBeCloseTo(3765.3);
    await user.click(within(trim).getByRole('button', { name: 'Undo' }));
    expect(now(start)).toBe(3725);
    await user.keyboard('{Control>}y{/Control}');
    expect(now(start)).toBeCloseTo(3725.3);
    await user.keyboard('{Control>}{Shift>}z{/Shift}{/Control}');
    expect(now(start)).toBe(3725);
    expect(now(end)).toBe(3755);
  });

  it('keeps the native undo in text fields and joins typing into one step (#296)', async () => {
    const user = userEvent.setup();
    commands.set('settings_load', () => ({ config: { pipeline: {} } }));
    commands.set('assets_list', () => ({ dir: '', active_overlay: '', files: [] }));
    commands.set('review_load', () => [
      { start: 3725, end: 3755, hook: 'Hook 1', music: '', words: [], sfx: [] },
    ]);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    const trim = screen.getByRole('region', { name: 'Edit and render again' });
    await within(trim).findByRole('tab', { name: 'Audio' });
    const undo = within(trim).getByRole('button', { name: 'Undo' });
    expect(undo).toBeDisabled();
    await openTab(user, 'Text');

    const hook = within(trim).getByLabelText('Hook');
    await user.type(hook, ' wow');
    await user.keyboard('{Control>}z{/Control}'); // the field's own undo, not the editor's
    expect(hook).toHaveValue('Hook 1 wow');
    await user.click(undo);
    expect(hook).toHaveValue('Hook 1');
    expect(undo).toBeDisabled();
    await user.click(within(trim).getByRole('button', { name: 'Redo' }));
    expect(hook).toHaveValue('Hook 1 wow');
  });

  it('says why there are no clips yet when a VOD waits for its review (#168)', async () => {
    commands.set('clips_list', () => []);
    commands.set('vods_list', () => ({
      channel: 'c',
      live: [],
      source: 'db',
      vods: [vod('5', 'review', 'Turnier'), vod('6', 'done', 'Alt')],
    }));
    render(App);
    expect(
      await screen.findByRole('heading', { name: '“Turnier” is waiting for your review' }),
    ).toBeInTheDocument();
    expect(screen.queryByText('No clips yet')).not.toBeInTheDocument();
    let opened: unknown;
    commands.set('review_load', (args) => {
      opened = args?.['vodId'];
      return [];
    });
    await userEvent.setup().click(screen.getByRole('button', { name: 'Review now' }));
    expect(nav.view).toBe('review');
    await waitFor(() => expect(opened).toBe('5'));
  });

  it('shows the review hint next to clips until no VOD waits any more (#168)', async () => {
    let statuses = ['review', 'review'];
    commands.set('vods_list', () => ({
      channel: 'c',
      live: [],
      source: 'db',
      vods: statuses.map((s, i) => vod(String(i + 5), s, `VOD ${i + 5}`)),
    }));
    render(App);
    expect(await screen.findByText('Clip title 1')).toBeInTheDocument();
    const hint = await screen.findByText('2 VODs are waiting for your review');
    expect(hint).toBeVisible();
    await userEvent.setup().click(screen.getByRole('button', { name: 'Review now' }));
    expect(nav.view).toBe('review');
    nav.go('clips');

    statuses = ['done', 'open'];
    emit('jobs://vods', [
      { vod_id: '5', status: 'queued', error: null, out_dir: null },
      { vod_id: '6', status: 'open', error: null, out_dir: null },
    ]);
    await waitFor(() =>
      expect(screen.queryByText(/waiting for your review/)).not.toBeInTheDocument(),
    );
  });

  it('shows a clip rendered again without leaving the view (#150)', async () => {
    const user = userEvent.setup();
    commands.set('settings_load', () => ({ config: { pipeline: {} } }));
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    expect(screen.getByText('1:02:05 – 1:02:35')).toBeInTheDocument();
    const thumbs = { count: 0 };
    commands.set('clip_thumbnail', () => `data:image/jpeg;base64,${++thumbs.count}`);
    commands.set('clips_list', () => [
      clip(1, { start: 3730, end: 3750, created_at: Date.UTC(2026, 11, 11) }),
    ]);

    emit('jobs://events', [{ type: 'clip_done', index: 1, title: 'Clip title 1' }]);

    expect(await screen.findByText('1:02:10 – 1:02:30')).toBeInTheDocument();
    expect(screen.getByText('20 s')).toBeInTheDocument();
    const trim = screen.getByRole('region', { name: 'Edit and render again' });
    expect(within(trim).getByText('Length 20 s')).toBeInTheDocument();
    await waitFor(() => expect(thumbs.count).toBe(1)); // the old thumbnail is not kept
  });

  it('shortens a clip made from a Twitch clip, but not past its end (#237)', async () => {
    const user = userEvent.setup();
    const saved: unknown[] = [];
    const rendered: unknown[] = [];
    commands.set('settings_load', () => ({
      config: { pipeline: { clip_min_seconds: 40, clip_max_seconds: 60 } },
    }));
    commands.set('clips_list', () => [
      clip(1, { vod_id: 'clip:Funny-Ab1', source: 'twitch_clip', start: 0, end: 31 }),
    ]);
    commands.set('review_load', () => [
      { start: 0, end: 31, hook: 'Hook 1', words: [], sfx: [], source_seconds: 31 },
    ]);
    commands.set('review_save', (args) => saved.push(args?.['clips']));
    commands.set('jobs_render_clips', (args) => rendered.push([args?.['vodId'], args?.['clips']]));
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Edit “Clip title 1”' }));
    expect(screen.getByText('Hook 1', { selector: 'dd' })).toBeInTheDocument();
    expect(screen.getByText('Twitch clip')).toBeInTheDocument();
    expect(screen.getByText('31 s', { selector: 'dd' })).toBeInTheDocument();
    expect(screen.queryByText('In the VOD')).toBeNull();
    const trim = screen.getByRole('region', { name: 'Edit and render again' });
    const again = within(trim).getByRole('button', { name: 'Render again' });

    await user.click(
      within(trim).getByRole('button', { name: 'End in the Twitch clip 1 s later' }),
    );
    expect(
      await within(trim).findByText('The Twitch clip ends at 31 s; it can only be shortened.'),
    ).toBeVisible();
    expect(again).toBeDisabled();
    await user.click(
      within(trim).getByRole('button', { name: 'End in the Twitch clip 5 s earlier' }),
    );
    // Shorter than the minimum clip length is fine for a Twitch clip
    await user.click(
      within(trim).getByRole('button', { name: 'Start in the Twitch clip 5 s later' }),
    );
    expect(within(trim).getByText('Length 22 s')).toBeInTheDocument();
    await user.click(again);
    expect(await screen.findByText(/^Queued\./)).toBeVisible();
    expect(saved[0]).toMatchObject([{ start: 5, end: 27 }]);
    expect(rendered).toEqual([['clip:Funny-Ab1', [1]]]);
  });

  it('queues own videos for subtitles and marks their clips (#230)', async () => {
    const user = userEvent.setup();
    commands.set('settings_load', () => ({ config: { pipeline: {} } }));
    const job = (id: string, file: string) => ({
      vod_id: id,
      reselect: false,
      select_only: false,
      clips: [],
      title: null,
      source_file: file,
    });
    const picked = [job('file:aaaa', 'D:\\Videos\\My edit.mp4'), job('file:bbbb', '/home/x/b.mov')];
    ownVideos('D:\\Videos\\My edit.mp4', '/home/x/b.mov');
    commands.set('jobs_add_own_videos', () => ({
      snapshot: {
        state: { state: 'running', vod_id: 'file:aaaa', select_only: false },
        running: picked[0],
        pending: [picked[1]],
      },
      added: picked,
    }));
    commands.set('clips_list', () => [
      clip(1, {
        vod_id: 'file:cccc',
        source: 'own_video',
        hook: '',
        caption: '',
        start: 0,
        end: 52,
      }),
    ]);
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Add subtitles to a video' }));
    expect(await screen.findByText('“My edit.mp4” is getting subtitles')).toBeInTheDocument();
    expect(screen.getByText('Waiting for subtitles: b.mov')).toBeInTheDocument();
    expect(queue.titles['file:aaaa']).toBe('My edit.mp4');
    expect(queue.titles['file:bbbb']).toBe('b.mov');
    expect(queue.jobs.pending).toHaveLength(1);

    expect(screen.getByText('Own video')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Edit “Clip title 1”' }));
    expect(screen.getByText('52 s', { selector: 'dd' })).toBeInTheDocument();
    // No live preview for these: the finished video plays
    expect(screen.getByLabelText('Finished video')).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Shorten or extend' })).toBeNull();
  });

  it('lets the AI make a clip from an own video and says why it failed (#473)', async () => {
    commands.set('clips_list', () => []);
    const seen: unknown[] = [];
    ownVideos('D:\\a\\raid.mp4');
    commands.set('jobs_add_own_videos', (args) => {
      seen.push(args);
      const added = [
        { vod_id: 'file:dddd', ai_cut: true, clips: [], source_file: 'D:\\a\\raid.mp4' },
      ];
      return { snapshot: { state: { state: 'idle' }, pending: [] }, added };
    });
    const user = userEvent.setup();
    render(App);
    const button = await screen.findByRole('button', { name: 'AI clip from a video' });
    expect(button).toHaveAccessibleDescription(/25,000 tokens/);
    await user.click(button);
    // Nothing is queued before the prompt was offered (#513)
    expect(await screen.findByRole('dialog', { name: 'AI clip from “raid.mp4”' })).toBeVisible();
    expect(seen).toEqual([]);
    await user.click(screen.getByRole('button', { name: 'Let the AI cut' }));
    const videos = [{ file: 'D:\\a\\raid.mp4', prompt: '' }];
    await waitFor(() => expect(seen).toEqual([{ videos, cut: true, prompt: '' }]));
    await waitFor(() => expect(queue.titles['file:dddd']).toBe('raid.mp4'));
    const change = {
      vod_id: 'file:dddd',
      status: 'error',
      error: 'clip_failed: raid.mp4 has no sound',
    };
    emit('jobs://vods', [{ ...change, out_dir: null, ai_cut: true, partial: false }]);
    expect(await screen.findByText('raid.mp4 failed: raid.mp4 has no sound')).toBeInTheDocument();
  });

  it('offers subtitles for an own video without any clips (#230)', async () => {
    commands.set('clips_list', () => []);
    ownVideos();
    const user = userEvent.setup();
    render(App);
    expect(await screen.findByText('No clips yet')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Add subtitles to a video' }));
    expect(screen.queryByRole('region', { name: 'Own videos in progress' })).toBeNull();
  });

  it('shows that the AI is cutting an own video until it is done (#515)', async () => {
    const own = (id: string, name: string) => ({
      vod_id: `file:${id}`,
      ai_cut: true,
      clips: [],
      source_file: `D:\\a\\${name}`,
    });
    const run = (state: string) => ({
      state: { state, vod_id: 'file:dddd', select_only: false },
      running: own('dddd', 'raid.mp4'),
      pending: state === 'running' ? [own('eeee', 'boss.mp4')] : [],
    });
    const stage = (name: string) =>
      emit('jobs://events', [{ type: 'stage', vod: 'file:dddd', name, state: 'start' }]);
    // As after a restart of the window: nothing but the queue's state names the videos
    commands.set('jobs_state', () => run('running'));
    commands.set('jobs_stop', () => run('stopping'));
    const user = userEvent.setup();
    render(App);
    const jobs = within(await screen.findByRole('region', { name: 'Own videos in progress' }));
    expect(jobs.getByRole('status')).toHaveTextContent('The AI is cutting “raid.mp4”');
    expect(jobs.getByText('Waiting for the AI: boss.mp4')).toBeInTheDocument();
    expect(jobs.getByText('Choose clips')).toBeInTheDocument();

    stage('select');
    expect(await jobs.findByText('The AI is choosing the best passage')).toBeInTheDocument();
    stage('render');
    expect(await jobs.findByText('The AI is planning the edit')).toBeInTheDocument();
    emit('jobs://events', [{ type: 'progress', vod: 'file:dddd', stage: 'render', pct: 40 }]);
    expect(await jobs.findByText('40 %')).toBeInTheDocument();
    expect(jobs.getByText('Rendering')).toBeInTheDocument();

    await user.click(jobs.getByRole('button', { name: 'Stop' }));
    expect(await jobs.findByText('Stopping after the current step…')).toBeInTheDocument();
    emit('jobs://state', { state: { state: 'idle' }, running: null, pending: [] });
    await waitFor(() =>
      expect(screen.queryByRole('region', { name: 'Own videos in progress' })).toBeNull(),
    );
  });

  it('says why a waiting own video does not run yet (#515)', async () => {
    const waiting = { vod_id: 'file:eeee', ai_cut: true, clips: [], source_file: 'D:/boss.mp4' };
    commands.set('jobs_state', () => ({
      state: { state: 'running', vod_id: '7', select_only: false },
      running: { vod_id: '7', ai_cut: false, clips: [], source_file: null },
      pending: [waiting],
    }));
    commands.set('vods_list', () => ({
      channel: 'c',
      vods: [vod('7', 'running', 'Stream 7')],
      live: [],
      source: 'db',
    }));
    render(App);
    const jobs = within(await screen.findByRole('region', { name: 'Own videos in progress' }));
    expect(await jobs.findByText('Processing: Stream 7')).toBeInTheDocument();
    expect(jobs.getByText('Waiting for the AI: boss.mp4')).toBeInTheDocument();

    emit('jobs://state', { state: { state: 'paused', reason: 'no login' }, pending: [] });
    expect(await jobs.findByText(/not reachable \(no login\)/)).toBeInTheDocument();
  });

  it('sends a prompt for all videos and one for a single video to the AI (#513)', async () => {
    const calls: unknown[] = [];
    let fail = true;
    commands.set('jobs_add_own_videos', (args) => {
      if (fail) throw 'not a video file: D:/b.mp4';
      calls.push(args);
      return { snapshot: { state: { state: 'idle' }, pending: [] }, added: [] };
    });
    ownVideos('D:/a.mp4', 'D:/b.mp4');
    const user = userEvent.setup();
    render(App);
    await user.click(await screen.findByRole('button', { name: 'AI clip from a video' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'AI clips from 2 videos' }));
    const all = dialog.getByLabelText(/for all videos/);
    expect(all).toHaveAttribute('maxlength', '1000');
    expect(all).toHaveFocus();
    await user.type(all, 'Cut fast');
    expect(dialog.getByText('8 of 1000 characters')).toBeInTheDocument();
    expect(dialog.queryByLabelText('Prompt for b.mp4')).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'Add a prompt for b.mp4' }));
    expect(dialog.getByLabelText('Prompt for b.mp4')).toHaveFocus();
    await user.keyboard('No zoom');

    // What was typed stays when it fails
    const start = dialog.getByRole('button', { name: 'Let the AI cut' });
    await user.click(start);
    expect(await dialog.findByRole('alert')).toHaveTextContent('not a video file');
    fail = false;
    await user.click(start);
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    const videos = [
      { file: 'D:/a.mp4', prompt: '' },
      { file: 'D:/b.mp4', prompt: 'No zoom' },
    ];
    expect(calls).toEqual([{ videos, cut: true, prompt: 'Cut fast' }]);
  });

  it('takes dropped videos on two targets (#514)', async () => {
    const calls: unknown[] = [];
    commands.set('jobs_add_own_videos', (args) => {
      calls.push(args);
      return { snapshot: { state: { state: 'idle' }, pending: [] }, added: [] };
    });
    ownVideos();
    // Subtitles on the left, the AI on the right
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (
      this: HTMLElement,
    ) {
      const right = this.textContent?.includes('Let the AI cut it');
      return new DOMRect(right ? 500 : 0, 100, 400, 400);
    });
    const user = userEvent.setup();
    render(App);
    await screen.findByText('Clip title 1');
    await waitFor(() => expect(dropHandler).not.toBeNull());
    const drag = (type: string, x: number, paths = ['D:/a.mp4', 'D:/notes.txt']) =>
      dropHandler?.({ payload: { type, paths, position: { x, y: 200 } } });

    drag('enter', 450);
    const target = async (name: string) => (await screen.findByText(name)).parentElement;
    expect(await target('Add subtitles')).not.toHaveAttribute('data-over');
    drag('over', 100);
    await waitFor(async () => expect(await target('Add subtitles')).toHaveAttribute('data-over'));
    expect(await target('Let the AI cut it')).not.toHaveAttribute('data-over');
    drag('drop', 100);
    expect(await screen.findByText(/^Not added: notes\.txt\./)).toBeInTheDocument();
    expect(screen.queryByText('Let the AI cut it')).toBeNull();

    // Between the targets nothing starts
    drag('enter', 450);
    await target('Add subtitles');
    drag('drop', 450);
    drag('enter', 600);
    await target('Let the AI cut it');
    drag('over', 600);
    drag('drop', 600);
    const videos = [{ file: 'D:/a.mp4', prompt: '' }];
    expect(await screen.findByRole('dialog', { name: 'AI clip from “a.mp4”' })).toBeVisible();
    expect(calls).toEqual([{ videos, cut: false, prompt: '' }]);
    // While the prompt is written, no other files are taken
    drag('enter', 100);
    drag('drop', 100);
    await user.click(screen.getAllByRole('button', { name: 'Cancel' })[0] as HTMLElement);
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(calls).toHaveLength(1);

    // Leaving the window hides the targets, and an open editor takes no files
    drag('enter', 100);
    await target('Add subtitles');
    dropHandler?.({ payload: { type: 'leave' } });
    await waitFor(() => expect(screen.queryByText('Add subtitles')).toBeNull());
    await user.click(screen.getByRole('button', { name: 'Edit “Clip title 1”' }));
    drag('enter', 100);
    drag('drop', 100);
    expect(calls).toHaveLength(1);
    vi.restoreAllMocks();
  });

  it('shows an empty state without clips', async () => {
    commands.set('clips_list', () => []);
    render(App);
    expect(await screen.findByText('No clips yet')).toBeInTheDocument();
  });
});
