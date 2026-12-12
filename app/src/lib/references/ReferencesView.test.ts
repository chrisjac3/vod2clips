import { render, screen, waitFor } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { Reference } from '../api';
import { i18n } from '../i18n/index.svelte';
import { queue } from '../vods/queue.svelte';
import ReferencesView from './ReferencesView.svelte';

const { invoke } = vi.hoisted(() => ({
  invoke: vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

const reference = (name: string, note = ''): Reference => ({
  name,
  note,
  profile: {
    duration_s: 24.4,
    cuts_per_minute: 12.5,
    words_per_minute: 180,
    hook: 'Warte mal',
    text: 'Warte mal, was?',
  },
});
let list: Reference[];
let answers: Record<string, (args?: Record<string, unknown>) => unknown>;

beforeEach(() => {
  i18n.locale = 'en';
  queue.jobs = { state: { state: 'idle' }, pending: [] };
  list = [reference('a.mp4', 'dry humour')];
  answers = {
    references_list: () => list,
    references_pick: () => 'C:\\Videos\\b.mp4',
    references_add: () => [...list, reference('b.mp4')],
    references_note: (args) => [reference('a.mp4', String(args?.note))],
    references_remove: () => [],
  };
  invoke.mockReset();
  invoke.mockImplementation(async (cmd, args) => answers[cmd]?.(args));
});

describe('references view', () => {
  it('shows the profile and adds a picked video', async () => {
    render(ReferencesView);
    expect(await screen.findByText('a.mp4')).toBeInTheDocument();
    expect(screen.getByText('24 s · 13 cuts/min · 180 words/min')).toBeInTheDocument();
    expect(screen.getByDisplayValue('dry humour')).toBeInTheDocument();

    let finish: () => void = () => {};
    answers.references_add = () =>
      new Promise((resolve) => (finish = () => resolve([...list, reference('b.mp4')])));
    await userEvent.click(screen.getByRole('button', { name: 'Add video…' }));
    expect(await screen.findByRole('status')).toHaveTextContent('b.mp4');
    expect(screen.getByRole('button', { name: 'Add video…' })).toBeDisabled();
    finish();
    expect(await screen.findByRole('heading', { name: 'b.mp4' })).toBeInTheDocument();
    expect(invoke).toHaveBeenCalledWith('references_add', { path: 'C:\\Videos\\b.mp4' });
  });

  it('does nothing when the picker is cancelled and shows why an analysis failed', async () => {
    answers.references_pick = () => null;
    render(ReferencesView);
    await screen.findByText('a.mp4');
    const add = screen.getByRole('button', { name: 'Add video…' });
    await userEvent.click(add);
    expect(invoke).not.toHaveBeenCalledWith('references_add', expect.anything());

    answers.references_pick = () => '/tmp/b.mp4';
    answers.references_add = () => Promise.reject('the file is not a video');
    await userEvent.click(add);
    expect(await screen.findByRole('alert')).toHaveTextContent('the file is not a video');
    expect(screen.getByText('a.mp4')).toBeInTheDocument();
    expect(add).toBeEnabled();
  });

  it('saves the note and removes after a second click', async () => {
    render(ReferencesView);
    const note = await screen.findByDisplayValue('dry humour');
    await userEvent.clear(note);
    await userEvent.type(note, 'fast cuts');
    await userEvent.tab();
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith('references_note', { name: 'a.mp4', note: 'fast cuts' }),
    );
    await userEvent.click(screen.getByRole('button', { name: 'Remove a.mp4' }));
    expect(invoke).not.toHaveBeenCalledWith('references_remove', expect.anything());
    await userEvent.click(screen.getByRole('button', { name: 'Really remove a.mp4?' }));
    expect(await screen.findByText(/No references yet/)).toBeInTheDocument();
  });

  it('cannot add while a job runs or when the list is full', async () => {
    queue.jobs = { state: { state: 'running', vod_id: '1' }, pending: [] };
    list = ['1', '2', '3', '4', '5'].map((n) => reference(n));
    render(ReferencesView);
    await screen.findByText('1');
    const add = screen.getByRole('button', { name: 'Add video…' });
    expect(add).toBeDisabled();
    expect(screen.getByText(/no job is running/)).toBeInTheDocument();
    queue.jobs = { state: { state: 'idle' }, pending: [] };
    expect(await screen.findByText(/At most 5/)).toBeInTheDocument();
    expect(add).toBeDisabled();
  });
});
