import { render, screen, waitFor } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '../../App.svelte';
import { i18n } from '../i18n/index.svelte';
import { wizard } from './state.svelte';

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

const GB = 1024 ** 3;
const system = {
  nvidia_gpu: true,
  data_dir: 'C:\\Users\\x\\AppData\\Local\\VOD2Clips',
  free_bytes: 120 * GB,
  needed_bytes: 19 * GB,
  webview2: '140.0.1',
};
const tool = (id: string, installed: boolean, size = 1024 ** 2) => ({
  id,
  version: '1',
  size,
  installed,
});

beforeEach(() => {
  wizard.restart();
  i18n.locale = 'en';
  commands.clear();
  commands.set('system_check', () => system);
  commands.set('runtime_status', () => ({ state: 'missing', cuda: true, root: 'r' }));
  commands.set('tools_status', () => ({
    dir: 't',
    tools: [tool('ffmpeg', true), tool('yunet', true)],
    system_ffmpeg: { Err: { reason: 'not_found' } },
  }));
});

afterEach(() => wizard.dismiss());

describe('first-run wizard', () => {
  it('can be walked through with the keyboard alone', async () => {
    const user = userEvent.setup();
    render(App);
    expect(await screen.findByText('120 GB free')).toBeInTheDocument();
    expect(screen.getByText('NVIDIA graphics card found')).toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('System check');
    expect(screen.getByRole('button', { name: 'Back' })).toBeDisabled();

    screen.getByRole('button', { name: 'Next' }).focus();
    await user.keyboard('{Enter}');
    const runtimeHeading = await screen.findByRole('heading', { level: 1, name: 'Python runtime' });
    await waitFor(() => expect(runtimeHeading).toHaveFocus());
    expect(await screen.findByText('Not installed yet')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Next' })).toBeDisabled();

    // Skip the runtime with the keyboard: Tab reaches "Skip for now".
    screen.getByRole('button', { name: 'Back' }).focus();
    await user.tab();
    expect(screen.getByRole('button', { name: 'Skip for now' })).toHaveFocus();
    await user.keyboard('{Enter}');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Tools and models' }),
    ).toBeVisible();
    const finish = await screen.findByRole('button', { name: 'Finish' });
    await waitFor(() => expect(finish).toBeEnabled());
    finish.focus();
    await user.keyboard('{Enter}');

    expect(wizard.finished).toBe(true);
    expect(wizard.state('runtime')).toBe('skipped');
    expect(wizard.state('tools')).toBe('done');
    expect(await screen.findByRole('navigation', { name: 'Main navigation' })).toBeVisible();
  });

  it('installs the runtime with progress and then allows the next step', async () => {
    const user = userEvent.setup();
    wizard.go('runtime');
    let finish: (v: unknown) => void = () => {};
    commands.set('runtime_install', (args) => {
      expect(args).toEqual({ repair: false });
      return new Promise((resolve) => (finish = resolve));
    });
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Install' }));
    await waitFor(() => expect(listeners.has('runtime://progress')).toBe(true));
    listeners.get('runtime://progress')?.({ payload: { step: 'download_uv', pct: 42 } });
    const bar = await screen.findByRole('progressbar', { name: 'Downloading the installer' });
    expect(bar).toHaveAttribute('aria-valuenow', '42');
    // While installing, the wizard cannot be left or skipped.
    expect(screen.queryByRole('button', { name: 'Skip for now' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Back' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Set up later' })).toBeDisabled();

    finish({ state: 'ready', cuda: true, root: 'r' });
    expect(await screen.findByText('Installed and up to date')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Next' })).toBeEnabled();
    expect(listeners.has('runtime://progress')).toBe(false);
  });

  it('shows install errors with a way forward', async () => {
    const user = userEvent.setup();
    wizard.go('runtime');
    commands.set('runtime_install', () => {
      throw 'SyncPackages failed: no network';
    });
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Install' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('no network');
    expect(screen.getByRole('button', { name: 'Install' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Reinstall from scratch' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Skip for now' })).toBeEnabled();
  });

  it('can use the installed ffmpeg instead of downloading one', async () => {
    const user = userEvent.setup();
    wizard.go('tools');
    commands.set('tools_status', () => ({
      dir: 't',
      tools: [
        tool('ffmpeg', false, 100 * 1024 ** 2),
        tool('twitch-downloader', false, 40 * 1024 ** 2),
      ],
      system_ffmpeg: { Ok: '7.1' },
    }));
    commands.set('tools_install', (args) => {
      expect(args).toEqual({ useSystemFfmpeg: true });
      return {
        dir: 't',
        tools: [tool('twitch-downloader', true)],
        system_ffmpeg: { Ok: '7.1' },
      };
    });
    render(App);
    expect(
      await screen.findByRole('checkbox', { name: /ffmpeg already installed \(7\.1\)/ }),
    ).toBeChecked();
    expect(screen.queryByText(/^ffmpeg 1$/)).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Download (40 MB)' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Finish' })).toBeEnabled());

    // Unticking brings the ffmpeg download back.
    await user.click(screen.getByRole('checkbox'));
    expect(screen.getByRole('button', { name: 'Download (100 MB)' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Finish' })).toBeDisabled();
  });

  it('resumes at the saved step and can be left for later', async () => {
    const user = userEvent.setup();
    wizard.go('tools');
    expect(JSON.parse(localStorage.getItem('vod2clips.wizard') ?? 'null').step).toBe('tools');
    render(App);
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Tools and models' }),
    ).toBeVisible();
    expect(screen.getByRole('listitem', { current: 'step' })).toHaveTextContent('Tools and models');
    await user.click(screen.getByRole('button', { name: 'Set up later' }));
    expect(await screen.findByRole('navigation', { name: 'Main navigation' })).toBeVisible();

    // Settings offers to run it again.
    await user.click(screen.getByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('button', { name: 'Run setup again' }));
    expect(await screen.findByRole('heading', { level: 1, name: 'System check' })).toBeVisible();
  });

  it('speaks German', async () => {
    i18n.locale = 'de';
    render(App);
    expect(await screen.findByText('120 GB frei')).toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Systemcheck');
    expect(screen.getByRole('button', { name: 'Weiter' })).toBeInTheDocument();
  });
});
