import { render, screen, waitFor, within } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { ReviewClip, Vod } from '../api';
import { i18n } from '../i18n/index.svelte';
import { nav } from '../nav.svelte';
import { toasts } from '../toast.svelte';
import { queue } from './queue.svelte';
import ReviewView from './ReviewView.svelte';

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

const vod = (status: Vod['status']): Vod => ({
  id: '42',
  channel: 'examplechannel',
  title: 'Stream 42',
  created_at: 0,
  duration_s: 3600,
  status,
  error: null,
  out_dir: null,
  updated_at: 0,
});

const clip = (n: number): ReviewClip => ({
  start: n * 100,
  end: n * 100 + 30,
  title: `clip ${n}`,
  hook: `HOOK ${n}`,
  caption: '',
  reason: 'loud',
  music: '',
  sfx: [],
  words: [
    { start: n * 100 + 1, end: n * 100 + 1.4, word: ' hello' },
    { start: n * 100 + 2, end: n * 100 + 2.4, word: ' chat' },
  ],
  words_edited: false,
});

const snapshot = { state: { state: 'idle' }, pending: [] };
let stored: ReviewClip[];
let saved: ReviewClip[][];
let calls: [string, unknown][];

beforeEach(() => {
  queue.reset();
  i18n.locale = 'en';
  commands.clear();
  stored = [clip(1), clip(2)];
  saved = [];
  calls = [];
  commands.set('review_load', () => structuredClone(stored));
  commands.set('review_save', (args) => {
    stored = structuredClone(args?.clips as ReviewClip[]);
    saved.push(stored);
    return null;
  });
  commands.set('review_twitch_moments', () => []);
  commands.set('assets_list', () => ({
    dir: 'D:/assets',
    active_overlay: '',
    files: [
      { kind: 'music', name: 'calm.mp3', path: '', size: 1, problem: null, family: null },
      { kind: 'sfx', name: 'boom.wav', path: '', size: 1, problem: null, family: null },
    ],
  }));
  commands.set('jobs_enqueue', (args) => (calls.push(['jobs_enqueue', args]), snapshot));
  commands.set('jobs_render_clips', (args) => (calls.push(['jobs_render_clips', args]), snapshot));
  commands.set('review_preview', () => new Promise(() => {})); // still loading
});

describe('ReviewView', () => {
  it('saves the edits and renders all clips of a VOD in review', async () => {
    const onclose = vi.fn();
    render(ReviewView, { vod: vod('review'), onclose });
    const first = await screen.findByRole('region', { name: 'Clip 1' });
    const user = userEvent.setup();

    const hook = within(first).getByLabelText('Hook');
    await user.clear(hook);
    await user.type(hook, 'NEW HOOK');
    const start = within(first).getByLabelText('Start');
    await user.clear(start);
    await user.type(start, '1:35');
    const subtitles = within(first).getByLabelText(/Subtitles/);
    await user.clear(subtitles);
    await user.type(subtitles, 'hello there chat');
    await user.selectOptions(within(first).getByLabelText('Music'), 'calm.mp3');
    await user.click(within(first).getByRole('button', { name: 'Add sound effect' }));

    await user.click(screen.getByRole('button', { name: 'Render clips' }));
    await waitFor(() => expect(onclose).toHaveBeenCalledWith('The clips are in the queue.'));
    const edited = saved[0]?.[0];
    expect(edited).toMatchObject({
      hook: 'NEW HOOK',
      start: 95,
      music: 'calm.mp3',
      sfx: [{ file: 'boom.wav', at: 0 }],
      words_edited: true,
    });
    expect(edited?.words.map((w) => w.word)).toEqual([' hello', ' there', ' chat']);
    expect(saved[0]?.[1]).toEqual(clip(2));
    expect(calls).toEqual([['jobs_enqueue', { vodIds: ['42'], reselect: false }]]);
  });

  it('keeps the effects on their moment while the start is typed (#440)', async () => {
    const user = userEvent.setup();
    stored = [
      {
        ...clip(1),
        sfx: [
          { file: 'boom.wav', at: 2 },
          { file: 'boom.wav', at: 9 },
        ],
      },
    ];
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    const first = await screen.findByRole('region', { name: 'Clip 1' });
    const times = () =>
      within(first)
        .getAllByRole<HTMLInputElement>('spinbutton')
        .map((e) => e.value);
    const start = within(first).getByLabelText('Start');
    await user.clear(start);
    await user.type(start, '1:45');
    expect(times()).toEqual(['4']); // the first lies before the start
    await user.clear(start);
    await user.type(start, '1:35');
    expect(times()).toEqual(['7', '14']);
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(saved).toHaveLength(1));
    expect(saved[0]?.[0]).toMatchObject({ start: 95, sfx: [{ at: 7 }, { at: 14 }] });
  });

  it('keeps the time of a word that is deleted and typed again', async () => {
    const user = userEvent.setup();
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    const first = await screen.findByRole('region', { name: 'Clip 1' });
    const subtitles = within(first).getByLabelText(/Subtitles/);
    await user.clear(subtitles);
    await user.type(subtitles, 'hello');
    await user.type(subtitles, ' streamers');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(saved).toHaveLength(1));
    expect(saved[0]?.[0]?.words).toEqual([
      { start: 101, end: 101.4, word: ' hello' },
      { start: 102, end: 102.4, word: ' streamers' },
    ]);
  });

  it('tells "No music" from automatic (#223)', async () => {
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    const first = await screen.findByRole('region', { name: 'Clip 1' });
    const user = userEvent.setup();
    const select = within(first).getByLabelText('Music');
    expect(select).toHaveValue('');
    expect(within(select).getByRole('option', { name: 'Automatic' })).toBeInTheDocument();
    await user.selectOptions(select, 'No music');
    await user.click(screen.getByRole('button', { name: 'Render clips' }));
    await waitFor(() => expect(saved[0]?.[0]).toMatchObject({ music: '', no_music: true }));
  });

  it('drops the music start of the old track when another is chosen (#314)', async () => {
    stored = [{ ...clip(1), music: 'old.mp3', music_offset: 60 }, clip(2)];
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    const first = await screen.findByRole('region', { name: 'Clip 1' });
    const user = userEvent.setup();
    await user.selectOptions(within(first).getByLabelText('Music'), 'calm.mp3');
    await user.click(screen.getByRole('button', { name: 'Render clips' }));
    await waitFor(() =>
      expect(saved[0]?.[0]).toMatchObject({ music: 'calm.mp3', music_offset: null }),
    );
  });

  it('discards a clip, renders the others and can take it back (#169)', async () => {
    const onclose = vi.fn();
    render(ReviewView, { vod: vod('review'), onclose });
    const first = await screen.findByRole('region', { name: 'Clip 1' });
    const user = userEvent.setup();

    await user.click(within(first).getByRole('button', { name: 'Discard' }));
    expect(within(first).queryByLabelText('Hook')).toBeNull();
    expect(within(first).getByText(/Discarded: this clip is not rendered/)).toBeVisible();
    const take = within(first).getByRole('button', { name: 'Take back' });
    expect(take).toHaveAttribute('aria-pressed', 'true');
    await user.click(take);
    expect(within(first).getByLabelText('Hook')).toBeInTheDocument();
    await user.click(within(first).getByRole('button', { name: 'Discard' }));

    await user.click(screen.getByRole('button', { name: 'Render kept clips (1)' }));
    await waitFor(() => expect(onclose).toHaveBeenCalled());
    expect(saved[0]?.map((c) => !!c.discarded)).toEqual([true, false]);
    expect(calls).toEqual([['jobs_enqueue', { vodIds: ['42'], reselect: false }]]);
  });

  it('takes one optional reason for a discarded clip (#475)', async () => {
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    const first = within(await screen.findByRole('region', { name: 'Clip 1' }));
    const second = within(screen.getByRole('region', { name: 'Clip 2' }));
    const user = userEvent.setup();
    const press = (area: typeof first, name: string) =>
      user.click(area.getByRole('button', { name }));

    expect(first.queryByRole('group', { name: /Why/ })).toBeNull();
    await press(first, 'Discard');
    await press(first, 'Boring');
    await press(first, 'Too long');
    expect(first.getByRole('button', { name: 'Too long' })).toHaveAttribute('aria-pressed', 'true');
    expect(first.getByRole('button', { name: 'Boring' })).toHaveAttribute('aria-pressed', 'false');
    await press(second, 'Discard');
    await press(second, 'Boring');
    await press(second, 'Take back');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(toasts.list.map((x) => x.text)).toContain('Saved.'));
    expect(saved[0]?.map((c) => c.discard_reason)).toEqual(['too_long', null]);
  });

  it('hides a moment already made from a Twitch clip until it is taken back (#328)', async () => {
    commands.set('review_twitch_moments', () => [{ title: 'Viewers clip', start: 105, end: 135 }]);
    const onclose = vi.fn();
    const user = userEvent.setup();
    const { unmount } = render(ReviewView, { vod: vod('review'), onclose });
    await user.click(await screen.findByRole('button', { name: 'Render kept clips (1)' }));
    await waitFor(() => expect(onclose).toHaveBeenCalled());
    expect(saved[0]?.map((c) => [!!c.discarded, c.duplicate])).toEqual([
      [true, true],
      [false, undefined],
    ]);
    unmount();

    render(ReviewView, { vod: vod('review'), onclose });
    await user.click(await screen.findByRole('button', { name: 'Show duplicates' }));
    const first = screen.getByRole('region', { name: 'Clip 1' });
    expect(within(first).getByText(/from the Twitch clip “Viewers clip”/)).toBeVisible();
    await user.click(within(first).getByRole('button', { name: 'Take back' }));
    expect(screen.queryByRole('button', { name: 'Hide duplicates' })).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(toasts.list.map((x) => x.text)).toContain('Saved.'));
    // The clips were loaded again: the user's decision stays
    expect(saved[1]?.[0]).toMatchObject({ discarded: false, duplicate: false });
    expect(screen.getByRole('button', { name: 'Render clips' })).toBeEnabled();
  });

  it('brings a duplicate back when its Twitch clip is gone (#328)', async () => {
    stored = [{ ...clip(1), discarded: true, duplicate: true }, clip(2)];
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    await waitFor(() => expect(screen.getByRole('button', { name: 'Render clips' })).toBeEnabled());
    expect(screen.queryByRole('button', { name: 'Show duplicates' })).toBeNull();
  });

  it('keeps a duplicate when the Twitch clips cannot be loaded (#328)', async () => {
    commands.set('review_twitch_moments', () => Promise.reject(new Error('locked')));
    stored = [{ ...clip(1), discarded: true, duplicate: true }, clip(2)];
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    expect(await screen.findByRole('button', { name: 'Show duplicates' })).toBeVisible();
    expect(screen.getByRole('button', { name: 'Render kept clips (1)' })).toBeEnabled();
  });

  it('leaves a clip alone that was edited before the Twitch clips are known (#328)', async () => {
    let answer: (v: unknown) => void = () => {};
    commands.set('review_twitch_moments', () => new Promise((r) => (answer = r)));
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    const first = await screen.findByRole('region', { name: 'Clip 1' });
    const user = userEvent.setup();
    await user.type(within(first).getByLabelText('Hook'), '!');
    answer([
      { title: 'a', start: 100, end: 130 },
      { title: 'b', start: 200, end: 230 },
    ]);
    expect(await screen.findByRole('button', { name: 'Render kept clips (1)' })).toBeEnabled();
    expect(within(first).getByLabelText('Hook')).toHaveValue('HOOK 1!');

    // Saving loads the clips again: the edited one still stays
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(toasts.list.map((x) => x.text)).toContain('Saved.'));
    expect(saved[0]?.map((c) => !!c.discarded)).toEqual([false, true]);
    expect(screen.getByRole('button', { name: 'Render kept clips (1)' })).toBeEnabled();
    expect(within(first).getByLabelText('Hook')).toHaveValue('HOOK 1!');
  });

  it('cannot render when every clip is discarded', async () => {
    stored = [{ ...clip(1), discarded: true }];
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    expect(await screen.findByRole('button', { name: 'Render kept clips (0)' })).toBeDisabled();
  });

  it('prepares the previews without a click, two at a time (#219)', async () => {
    stored = [clip(1), { ...clip(2), discarded: true }, clip(3), clip(4)];
    const asked: number[] = [];
    const release = new Map<number, (v: unknown) => void>();
    commands.set('review_preview', (args) => {
      const n = args?.['number'] as number;
      asked.push(n);
      return new Promise((r) => release.set(n, r));
    });
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    const first = await screen.findByRole('region', { name: 'Clip 1' });
    await waitFor(() => expect(asked).toEqual([1, 3])); // the discarded clip is skipped
    expect(within(first).getByRole('status')).toHaveTextContent(/fetched from Twitch in 480p/);

    release.get(1)?.({ file: 'D:/data/42/preview/01_92_133.mp4', start: 8, end: 38 });
    const video = await within(first).findByLabelText('Preview of clip 1');
    expect(video.getAttribute('src')).toBe(
      `asset://localhost/${encodeURIComponent('D:/data/42/preview/01_92_133.mp4')}#t=8,38`,
    );
    expect(video).not.toHaveAttribute('autoplay');
    await waitFor(() => expect(asked).toEqual([1, 3, 4]));
  });

  it('plays the preview of the clip as it is set now (#169)', async () => {
    const asked: unknown[] = [];
    commands.set('review_preview', (args) => {
      asked.push(args);
      return { file: 'D:/data/42/vod.mp4', start: args?.['start'], end: args?.['end'] };
    });
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    const first = await screen.findByRole('region', { name: 'Clip 1' });
    expect(await within(first).findByLabelText('Preview of clip 1')).toBeInTheDocument();
    const user = userEvent.setup();
    const start = within(first).getByLabelText('Start');
    await user.clear(start);
    await user.type(start, '1:35');
    expect(within(first).queryByLabelText('Preview of clip 1')).toBeNull(); // old range

    await user.click(within(first).getByRole('button', { name: 'Preview' }));
    expect(asked.at(-1)).toEqual({ vodId: '42', number: 1, start: 95, end: 130 });
    expect((await within(first).findByLabelText('Preview of clip 1')).getAttribute('src')).toMatch(
      /#t=95,130$/,
    );
  });

  it('says why a preview could not be loaded and tries again (#219)', async () => {
    let fail = true;
    commands.set('review_preview', (args) => {
      if (fail) throw 'the preview could not be downloaded: 404';
      return { file: 'D:/data/42/vod.mp4', start: args?.['start'], end: args?.['end'] };
    });
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    const second = await screen.findByRole('region', { name: 'Clip 2' });
    expect(await within(second).findByRole('alert')).toHaveTextContent('404');
    fail = false;
    await userEvent.setup().click(within(second).getByRole('button', { name: 'Try again' }));
    expect(await within(second).findByLabelText('Preview of clip 2')).toBeInTheDocument();
  });

  it('decides keep or discard right at the preview, by keyboard (#219)', async () => {
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    const first = await screen.findByRole('region', { name: 'Clip 1' });
    const user = userEvent.setup();
    const discard = within(first).getByRole('button', { name: 'Discard' });
    discard.focus();
    await user.keyboard('{Enter}');
    expect(within(first).getByRole('button', { name: 'Take back' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    const edit = within(screen.getByRole('region', { name: 'Clip 2' })).getByText(
      'Edit times, subtitles, music and effects',
    );
    expect(edit.closest('details')).not.toHaveAttribute('open');
  });

  it('renders only the changed clips of a finished VOD again', async () => {
    const onclose = vi.fn();
    render(ReviewView, { vod: vod('done'), onclose });
    const second = await screen.findByRole('region', { name: 'Clip 2' });
    const user = userEvent.setup();
    const changed = screen.getByRole('button', { name: 'Render changed clips (0)' });
    expect(changed).toBeDisabled();

    await user.type(within(second).getByLabelText('Caption'), 'new caption');
    await user.click(screen.getByRole('button', { name: 'Render changed clips (1)' }));
    await waitFor(() => expect(onclose).toHaveBeenCalledWith('Clips in the queue: 1'));
    expect(calls).toEqual([['jobs_render_clips', { vodId: '42', clips: [2] }]]);
  });

  it('still renders the changed clips after they were saved (#410)', async () => {
    const onclose = vi.fn();
    render(ReviewView, { vod: vod('done'), onclose });
    const second = await screen.findByRole('region', { name: 'Clip 2' });
    const user = userEvent.setup();
    await user.type(within(second).getByLabelText('Caption'), 'new caption');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(toasts.list.map((x) => x.text)).toContain('Saved.'));
    await user.click(screen.getByRole('button', { name: 'Render changed clips (1)' }));
    await waitFor(() => expect(onclose).toHaveBeenCalled());
    expect(calls).toEqual([['jobs_render_clips', { vodId: '42', clips: [2] }]]);
  });

  it('asks before unsaved edits are lost (#410)', async () => {
    nav.go('review');
    const onclose = vi.fn();
    const { unmount } = render(ReviewView, { vod: vod('review'), onclose });
    const first = await screen.findByRole('region', { name: 'Clip 1' });
    const user = userEvent.setup();
    const back = screen.getByRole('button', { name: 'Back to the list' });
    await user.type(within(first).getByLabelText('Caption'), 'x');

    await user.click(back);
    const ask = screen.getByRole('alertdialog', { name: 'Your changes have not been saved.' });
    const keep = within(ask).getByRole('button', { name: 'Keep editing' });
    expect(keep).toHaveFocus();
    await user.click(keep);
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(onclose).not.toHaveBeenCalled();

    nav.go('clips');
    expect(nav.view).toBe('review');
    await user.click(
      within(await screen.findByRole('alertdialog')).getByRole('button', { name: 'Save' }),
    );
    await waitFor(() => expect(nav.view).toBe('clips'));
    expect(saved[0]?.[0]?.caption).toBe('x');

    nav.go('review'); // saved: nothing to ask
    await user.type(within(first).getByLabelText('Caption'), 'y');
    expect(screen.queryByRole('alertdialog')).toBeNull();
    await user.click(back);
    await user.click(screen.getByRole('button', { name: 'Discard changes' }));
    expect(onclose).toHaveBeenCalledOnce();
    expect(saved).toHaveLength(1);

    unmount();
    nav.go('dashboard');
    expect(nav.view).toBe('dashboard');
  });

  it('shows the length after cutting until the times change', async () => {
    stored = [{ ...clip(1), cut_seconds: 21.6 }, clip(2)];
    render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
    const first = await screen.findByRole('region', { name: 'Clip 1' });
    expect(
      within(first).getByText('About 22 s after cutting pauses (window 30 s)'),
    ).toBeInTheDocument();
    const user = userEvent.setup();
    const end = within(first).getByLabelText('End');
    await user.clear(end);
    await user.type(end, '2:20');
    expect(within(first).queryByText(/after cutting pauses/)).not.toBeInTheDocument();
  });

  it('blocks invalid times and shows save errors', async () => {
    render(ReviewView, { vod: vod('done'), onclose: vi.fn() });
    const first = await screen.findByRole('region', { name: 'Clip 1' });
    const user = userEvent.setup();
    const end = within(first).getByLabelText('End');
    await user.clear(end);
    await user.type(end, '0:10');
    expect(within(first).getByText(/the end must be after the start/)).toBeInTheDocument();
    expect(end).toHaveAttribute('aria-invalid', 'true');
    expect(end).toHaveAccessibleDescription(/the end must be after the start/);
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    expect(within(first).getByRole('button', { name: 'Render this clip again' })).toBeDisabled();

    await user.clear(end);
    await user.type(end, '2:10');
    commands.set('review_save', () => {
      throw 'clip 1: longer than 600 s';
    });
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('clip 1: longer than 600 s');
  });

  describe('combining clips (#555)', () => {
    const combined = (): ReviewClip => ({
      ...clip(1),
      end: 330,
      removed: [[130, 300]],
      segments: [
        { start: 100, end: 130 },
        { start: 300, end: 330 },
      ],
      words: [...clip(1).words, { start: 200, end: 201, word: ' between' }, ...clip(3).words],
      combined_from: [1, 3],
    });

    beforeEach(() => {
      stored = [clip(1), clip(2), clip(3)];
      commands.set('settings_load', () => ({ config: { pipeline: { clip_max_seconds: 45 } } }));
      commands.set('review_combine', (args) => {
        calls.push(['review_combine', args]);
        for (const i of [0, 2]) stored[i] = { ...clip(i + 1), discarded: true };
        return stored.push(combined());
      });
      commands.set('review_split', (args) => {
        calls.push(['review_split', args]);
        stored = [clip(1), clip(2), clip(3), { ...combined(), discarded: true }];
        return null;
      });
    });

    it('says what comes out, combines, and takes apart again', async () => {
      render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
      const user = userEvent.setup();
      await user.click(await screen.findByRole('checkbox', { name: 'Combine clip 3' }));
      const bar = screen.getByRole('toolbar', { name: 'Combine into one clip' });
      const button = within(bar).getByRole('button', { name: 'Combine into one clip' });
      expect(button).toBeDisabled();
      await user.click(screen.getByRole('checkbox', { name: 'Combine clip 1' }));
      expect(bar).toHaveTextContent('Length 1:00.0');
      expect(bar).toHaveTextContent('come from clip 1');
      expect(await within(bar).findByRole('status')).toHaveTextContent('longest clip (45 s)');

      // What is open is saved first
      const hook = within(screen.getByRole('region', { name: 'Clip 2' })).getByLabelText('Hook');
      await user.type(hook, '!');
      await user.click(button);
      const made = await screen.findByRole('region', { name: 'Clip 4' });
      expect(saved[0]?.[1]?.hook).toBe('HOOK 2!');
      expect(calls).toEqual([['review_combine', { vodId: '42', numbers: [1, 3] }]]);
      expect(made).toHaveTextContent('Combined from clips 1, 3');
      expect(made).toHaveTextContent('Length 1:00.0');
      const part = screen.getByRole('region', { name: 'Clip 1' });
      expect(part).toHaveTextContent('Part of clip 4');
      expect(within(part).queryByRole('button', { name: 'Take back' })).toBeNull();
      expect(screen.queryByRole('toolbar')).toBeNull();

      await user.click(within(made).getByRole('button', { name: 'Take apart again' }));
      await screen.findByRole('checkbox', { name: 'Combine clip 1' });
      expect(calls[1]).toEqual(['review_split', { vodId: '42', number: 4 }]);
      expect(screen.queryByRole('region', { name: 'Clip 4' })).toBeNull();
    });

    it('refuses clips that are too far apart', async () => {
      stored[2] = clip(11);
      render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
      const user = userEvent.setup();
      await user.click(await screen.findByRole('checkbox', { name: 'Combine clip 1' }));
      await user.click(screen.getByRole('checkbox', { name: 'Combine clip 3' }));
      expect(screen.getByRole('alert')).toHaveTextContent('at most 15 minutes');
      expect(screen.getByRole('button', { name: 'Combine into one clip' })).toBeDisabled();
    });

    it('renders only the combined clip of a finished VOD, not its edited parts', async () => {
      render(ReviewView, { vod: vod('done'), onclose: vi.fn() });
      const user = userEvent.setup();
      const first = await screen.findByRole('region', { name: 'Clip 1' });
      await user.type(within(first).getByLabelText('Hook'), '!');
      await user.click(screen.getByRole('checkbox', { name: 'Combine clip 1' }));
      await user.click(screen.getByRole('checkbox', { name: 'Combine clip 3' }));
      await user.click(screen.getByRole('button', { name: 'Combine into one clip' }));
      await user.click(await screen.findByRole('button', { name: 'Render changed clips (1)' }));
      await waitFor(() =>
        expect(calls.at(-1)).toEqual(['jobs_render_clips', { vodId: '42', clips: [4] }]),
      );
    });

    it('leaves the words between the parts out of the text, but keeps them', async () => {
      stored = [clip(1), combined()];
      render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
      const made = await screen.findByRole('region', { name: 'Clip 2' });
      const text = within(made).getByLabelText(/Subtitles/);
      expect(text).toHaveValue('hello chat hello chat');
      const user = userEvent.setup();
      await user.type(text, '!');
      await user.click(screen.getByRole('button', { name: 'Save' }));
      await waitFor(() => expect(saved).toHaveLength(1));
      expect(saved[0]?.[1]?.words.map((w) => w.word.trim())).toEqual([
        'hello',
        'chat',
        'between',
        'hello',
        'chat!',
      ]);
    });

    it('jumps over the time between the parts in the preview', async () => {
      stored = [clip(1), combined()];
      commands.set('review_preview', () => ({ file: 'p.mp4', start: 3, end: 233 }));
      render(ReviewView, { vod: vod('review'), onclose: vi.fn() });
      const video = (await screen.findByLabelText('Preview of clip 2')) as HTMLVideoElement;
      video.currentTime = 34; // VOD second 131
      video.dispatchEvent(new Event('timeupdate'));
      expect(video.currentTime).toBe(203); // 300
      video.currentTime = 210;
      video.dispatchEvent(new Event('timeupdate'));
      expect(video.currentTime).toBe(210);
    });
  });
});
