import { render, screen, within } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import App from '../../App.svelte';
import { i18n } from '../i18n/index.svelte';
import { nav } from '../nav.svelte';
import { wizard } from '../wizard/state.svelte';

const commands = new Map<string, (args?: Record<string, unknown>) => unknown>();
let dropHandler: ((e: { payload: { type: string; paths?: string[] } }) => void) | null = null;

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
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('@tauri-apps/api/webview', () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: (h: typeof dropHandler) => {
      dropHandler = h;
      return Promise.resolve(() => (dropHandler = null));
    },
  }),
}));

const file = (kind: string, name: string, problem: string | null = null) => ({
  kind,
  name,
  path: `D:/data/assets/${kind}/${name}`,
  size: 3_400_000,
  problem,
});
let files: ReturnType<typeof file>[] = [];
const calls: { cmd: string; args: Record<string, unknown> | undefined }[] = [];
const track = (cmd: string, result: (args?: Record<string, unknown>) => unknown) =>
  commands.set(cmd, (args) => {
    calls.push({ cmd, args });
    return result(args);
  });

beforeEach(() => {
  wizard.dismiss();
  i18n.locale = 'en';
  nav.go('assets');
  commands.clear();
  calls.length = 0;
  dropHandler = null;
  files = [
    file('music', 'Chill/lofi.mp3'),
    file('music', 'Chill/deep/rain.mp3'),
    file('music', 'upbeat.mp3'),
    file('sfx', 'whoosh.wav'),
    file('overlay', 'Overlay.png'),
    file(
      'overlay',
      'small.png',
      'each side of the logo must be 16 to 4096 pixels, this one is 8×8',
    ),
    file('font', 'Anton.ttf'),
  ];
  track('assets_list', () => ({
    dir: 'D:/data/assets',
    active_overlay: 'overlay/Overlay.png',
    files,
  }));
  track('assets_add', () => ({
    added: ['new.mp3'],
    unchanged: ['upbeat.mp3'],
    rejected: [{ file: 'notes.txt', reason: 'not a supported file type (allowed: mp3, wav)' }],
  }));
  track('assets_pick', () => ['C:/Users/Demo/Music/new.mp3', 'C:/Users/Demo/notes.txt']);
  track('pick_folder', () => 'C:/Users/Demo/Music/Pack');
  track('assets_remove', () => null);
  track('assets_remove_folder', () => null);
  track('assets_open_folder', () => null);
});

describe('assets view', () => {
  it('lists the music with players and counts per kind', async () => {
    render(App);
    expect(await screen.findByText('lofi.mp3')).toHaveAttribute('title', 'Chill/lofi.mp3');
    expect(screen.getByRole('tab', { name: /Music 3/ })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByRole('tab', { name: /Logo 2/ })).toBeInTheDocument();
    expect(screen.getByLabelText('Play upbeat.mp3')).toHaveAttribute(
      'src',
      `asset://localhost/${encodeURIComponent('D:/data/assets/music/upbeat.mp3')}`,
    );
    expect(screen.getAllByText('3.2 MB')).toHaveLength(3);
  });

  it('takes no dropped files after it was left while still loading', async () => {
    render(App);
    await screen.findByRole('tab', { name: /Music/ });
    nav.go('logs');
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(dropHandler).toBeNull();
  });

  it('shows a loading state and no counts until the files are listed (#146)', async () => {
    let release: () => void = () => {};
    const listed = new Promise((resolve) => {
      release = () => resolve({ dir: 'D:/data/assets', active_overlay: '', files });
    });
    track('assets_list', () => listed);
    render(App);
    expect(await screen.findByText('Loading…')).toBeInTheDocument();
    expect(screen.getByRole('tab', { name: 'Music' })).toBeInTheDocument();
    expect(screen.queryByText('No music yet', { exact: false })).not.toBeInTheDocument();
    release();
    expect(await screen.findByRole('tab', { name: /Music 3/ })).toBeInTheDocument();
    expect(screen.queryByText('Loading…')).not.toBeInTheDocument();
  });

  it('shows the logo in use and why another one cannot be used', async () => {
    const user = userEvent.setup();
    render(App);
    await user.click(await screen.findByRole('tab', { name: /Logo/ }));
    const panel = screen.getByRole('tabpanel');
    expect(within(panel).getByText('In use')).toBeInTheDocument();
    expect(within(panel).getByText(/must be 16 to 4096 pixels/)).toBeInTheDocument();
    expect(panel.querySelectorAll('img')).toHaveLength(2);
    await user.click(screen.getByRole('tab', { name: /Fonts/ }));
    expect(screen.getByText('Used for the hook')).toBeInTheDocument();
  });

  it('says when no overlay is in use and lets the user choose one (#220)', async () => {
    const user = userEvent.setup();
    let active = '';
    files = [
      file('overlay', 'A.png'),
      file('overlay', 'Stream/B.png'),
      file('overlay', 'small.png', 'too small'),
    ];
    track('assets_list', () => ({ dir: 'D:/data/assets', active_overlay: active, files }));
    track('assets_use_overlay', (args) => {
      active = `overlay/${args?.['name'] as string}`;
      return null;
    });
    render(App);
    await user.click(await screen.findByRole('tab', { name: /Logo/ }));
    expect(screen.getByText(/No logo is in use/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Use small.png' })).not.toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Use Stream/B.png' }));
    expect(await screen.findByText('In use')).toBeInTheDocument();
    expect(calls.find((c) => c.cmd === 'assets_use_overlay')?.args).toEqual({
      name: 'Stream/B.png',
    });
    expect(screen.queryByText(/No logo is in use/)).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Use Stream/B.png' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Use A.png' })).toBeInTheDocument();
  });

  it('moves between the tabs with the arrow keys', async () => {
    const user = userEvent.setup();
    render(App);
    await user.click(await screen.findByRole('tab', { name: /Music/ }));
    await user.keyboard('{ArrowLeft}');
    expect(screen.getByRole('tab', { name: /Fonts/ })).toHaveFocus();
    expect(screen.getByRole('tab', { name: /Fonts/ })).toHaveAttribute('aria-selected', 'true');
  });

  it('copies picked files and folders into the open kind and reports what was rejected', async () => {
    const user = userEvent.setup();
    render(App);
    await user.click(await screen.findByRole('tab', { name: /Sound effects/ }));
    await user.click(screen.getByRole('button', { name: 'Add files…' }));
    expect(calls.find((c) => c.cmd === 'assets_pick')?.args).toEqual({ kind: 'sfx' });
    expect(calls.find((c) => c.cmd === 'assets_add')?.args).toEqual({
      kind: 'sfx',
      paths: ['C:/Users/Demo/Music/new.mp3', 'C:/Users/Demo/notes.txt'],
    });
    const status = (await screen.findByText('Added: 1, already there: 1')).closest('[role=status]');
    expect(status).toHaveTextContent('Not added: 1');
    expect(status).toHaveTextContent('notes.txt: not a supported file type');

    await user.click(screen.getByRole('button', { name: 'Add folder…' }));
    expect(calls.filter((c) => c.cmd === 'assets_add').at(-1)?.args).toEqual({
      kind: 'sfx',
      paths: ['C:/Users/Demo/Music/Pack'],
    });
  });

  it('adds dropped files to the open kind', async () => {
    render(App);
    await screen.findByText('upbeat.mp3');
    await vi.waitFor(() => expect(dropHandler).not.toBeNull());
    dropHandler?.({ payload: { type: 'drop', paths: ['E:/drop/song.mp3'] } });
    await screen.findByText('Added: 1, already there: 1');
    expect(calls.find((c) => c.cmd === 'assets_add')?.args).toEqual({
      kind: 'music',
      paths: ['E:/drop/song.mp3'],
    });
  });

  it('removes a file only after a second click', async () => {
    const user = userEvent.setup();
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Remove upbeat.mp3' }));
    expect(calls.some((c) => c.cmd === 'assets_remove')).toBe(false);
    await user.click(screen.getByRole('button', { name: 'Really remove upbeat.mp3?' }));
    expect(calls.find((c) => c.cmd === 'assets_remove')?.args).toEqual({
      kind: 'music',
      name: 'upbeat.mp3',
    });
  });

  it('does not remove a file on a double click (#528)', async () => {
    const user = userEvent.setup();
    render(App);
    await user.dblClick(await screen.findByRole('button', { name: 'Remove upbeat.mp3' }));
    expect(screen.getByRole('button', { name: 'Really remove upbeat.mp3?' })).toBeInTheDocument();
    expect(calls.some((c) => c.cmd === 'assets_remove')).toBe(false);
  });

  it('groups the files of a folder and removes the folder after a second click (#161)', async () => {
    const user = userEvent.setup();
    render(App);
    const remove = await screen.findByRole('button', { name: 'Remove the folder Chill' });
    const group = remove.closest('li') as HTMLElement;
    expect(within(group).getByText('2 files')).toBeInTheDocument();
    expect(within(group).getByText('deep/rain.mp3')).toBeInTheDocument();
    expect(within(group).queryByText('upbeat.mp3')).not.toBeInTheDocument();

    await user.click(remove);
    expect(calls.some((c) => c.cmd === 'assets_remove_folder')).toBe(false);
    await user.click(
      screen.getByRole('button', { name: 'Really remove the folder Chill with 2 files?' }),
    );
    expect(calls.find((c) => c.cmd === 'assets_remove_folder')?.args).toEqual({
      kind: 'music',
      folder: 'Chill',
    });
  });

  it('collapses a folder and keeps it collapsed across tabs (#217)', async () => {
    const user = userEvent.setup();
    render(App);
    const remove = await screen.findByRole('button', { name: 'Remove the folder Chill' });
    const group = remove.closest('li') as HTMLElement;
    const header = within(group).getByRole('button', { name: /^Chill/ });
    expect(header).toHaveAttribute('aria-expanded', 'true');
    await user.click(header);
    expect(header).toHaveAttribute('aria-expanded', 'false');
    expect(within(group).queryByText('deep/rain.mp3')).not.toBeInTheDocument();
    // The count and "Remove folder" stay; loose files are still shown
    expect(within(group).getByText('2 files')).toBeInTheDocument();
    expect(remove).toBeVisible();
    expect(screen.getByText('upbeat.mp3')).toBeInTheDocument();

    await user.click(screen.getByRole('tab', { name: /Logo/ }));
    await user.click(screen.getByRole('tab', { name: /Music/ }));
    const again = await screen.findByRole('button', { name: /^Chill/ });
    expect(again).toHaveAttribute('aria-expanded', 'false');
    again.focus();
    await user.keyboard('{Enter}');
    expect(again).toHaveAttribute('aria-expanded', 'true');
    expect(await screen.findByText('deep/rain.mp3')).toBeInTheDocument();
  });

  it('warns before removing a folder with the overlay in use (#161)', async () => {
    const user = userEvent.setup();
    files = [file('overlay', 'Stream/Overlay.png'), file('overlay', 'Other.png')];
    commands.set('assets_list', () => ({
      dir: 'D:/data/assets',
      active_overlay: 'overlay/Stream/Overlay.png',
      files,
    }));
    render(App);
    await user.click(await screen.findByRole('tab', { name: /Logo/ }));
    expect(screen.queryByText('This folder contains the logo in use.')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Remove the folder Stream' }));
    expect(screen.getByText('This folder contains the logo in use.')).toBeInTheDocument();
  });

  it('shows an error from the backend', async () => {
    const user = userEvent.setup();
    track('assets_open_folder', () => {
      throw 'could not open the folder: denied';
    });
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Open folder' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('could not open the folder');
  });

  it('says when a kind has no files yet', async () => {
    const user = userEvent.setup();
    files = [];
    render(App);
    await user.click(await screen.findByRole('tab', { name: /Logo/ }));
    expect(await screen.findByText('No logo yet.')).toBeInTheDocument();
  });
});
