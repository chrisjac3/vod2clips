import { render, screen, waitFor } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '../../App.svelte';
import { i18n, t } from '../i18n/index.svelte';
import { downloads } from './downloads.svelte';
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
let settings: { channel: string; output_dir: string; data_dir: string; exists: boolean };
let camera: unknown;
let ai: unknown;
const settingsResult = () => ({
  config: {
    schema_version: 1,
    app: { locale: '', output_dir: settings.output_dir, data_dir: settings.data_dir },
    pipeline: { channel: settings.channel, ...(ai ? { ai } : {}) },
  },
  problems: [],
  exists: settings.exists,
  path: 'C:/cfg/config.json',
  output_dir: settings.output_dir || 'C:/Users/x/Videos/VOD2Clips',
});
const tool = (id: string, installed: boolean, size = 1024 ** 2) => ({
  id,
  version: '1',
  size,
  installed,
});

beforeEach(() => {
  wizard.restart();
  Object.assign(downloads.model, { state: 'idle', progress: null, error: '' });
  Object.assign(downloads.tools, { result: null, error: '' });
  i18n.locale = 'en';
  commands.clear();
  commands.set('system_check', () => ({
    ...system,
    data_dir: settings.data_dir || system.data_dir,
  }));
  commands.set('runtime_status', () => ({ state: 'missing', cuda: true, root: 'r' }));
  commands.set('tools_status', () => ({
    dir: 't',
    tools: [tool('ffmpeg', true), tool('yunet', true)],
    system_ffmpeg: { Err: { reason: 'not_found' } },
  }));
  settings = { channel: '', output_dir: '', data_dir: '', exists: false };
  camera = undefined;
  ai = undefined;
  commands.set('settings_load', () => settingsResult());
  commands.set('settings_save', (args) => {
    const config = (args as { config: ReturnType<typeof settingsResult>['config'] }).config;
    camera = (config.pipeline as Record<string, unknown>)['camera'] ?? camera;
    ai = (config.pipeline as Record<string, unknown>)['ai'] ?? ai;
    settings = {
      channel: config.pipeline.channel,
      output_dir: config.app.output_dir,
      data_dir: config.app.data_dir,
      exists: true,
    };
    return settingsResult();
  });
  commands.set('twitch_status', () => ({ login: 'examplechannel', user_id: '1' }));
  commands.set('claude_status', () => ({
    state: 'installed',
    path: 'C:/claude.exe',
    version: '2.1.0',
    auth: { state: 'logged_in', method: 'claude.ai', subscription: 'max' },
  }));
});

afterEach(() => wizard.dismiss());

describe('first-run wizard', () => {
  it('lets the data folder move off the system drive and back', async () => {
    const user = userEvent.setup();
    commands.set('pick_folder', () => 'D:/VOD2Clips-Daten');
    render(App);
    expect(await screen.findByText(system.data_dir)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Use the default' })).not.toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Choose folder…' }));
    expect(await screen.findByText('D:/VOD2Clips-Daten')).toBeInTheDocument();
    expect(settings.data_dir).toBe('D:/VOD2Clips-Daten');
    // free space is checked again, now on the chosen drive
    expect(screen.getByText('About 19 GB needed in D:/VOD2Clips-Daten')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Use the default' }));
    expect(await screen.findByText(system.data_dir)).toBeInTheDocument();
    expect(settings.data_dir).toBe('');
  });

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

    for (const name of ['Tools and models', 'Twitch', 'AI for the clips', 'Camera']) {
      expect(await screen.findByRole('heading', { level: 1, name })).toBeVisible();
      const next = screen.getByRole('button', { name: 'Next' });
      await waitFor(() => expect(next).toBeEnabled());
      next.focus();
      await user.keyboard('{Enter}');
    }
    expect(await screen.findByRole('heading', { level: 1, name: 'Output folder' })).toBeVisible();
    const finish = screen.getByRole('button', { name: 'Finish' });
    await waitFor(() => expect(finish).toBeEnabled());
    finish.focus();
    await user.keyboard('{Enter}');

    expect(wizard.finished).toBe(true);
    expect(settings.exists).toBe(true);
    expect(wizard.state('runtime')).toBe('skipped');
    expect(wizard.state('tools')).toBe('done');
    // Without an answer the camera step keeps its preselection: no camera
    expect(camera).toEqual({ source: 'none', corner: '' });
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

  it('downloads the tools next to the runtime and then the speech model (#333)', async () => {
    const user = userEvent.setup();
    wizard.go('runtime');
    let runtime: (v: unknown) => void = () => {};
    let tools: (v: unknown) => void = () => {};
    let model: { ok: (v: unknown) => void; fail: (e: string) => void } | undefined;
    const installs: unknown[] = [];
    const system_ffmpeg = { Ok: '7.1' };
    commands.set('tools_status', () => ({
      dir: 't',
      tools: [tool('ffmpeg', false), tool('twitch-downloader', false)],
      system_ffmpeg,
    }));
    commands.set('runtime_install', () => new Promise((resolve) => (runtime = resolve)));
    commands.set('tools_install', (args) => {
      installs.push(args);
      return new Promise((resolve) => (tools = resolve));
    });
    commands.set('whisper_model_fetch', () => new Promise((ok, fail) => (model = { ok, fail })));
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Install' }));
    await waitFor(() => expect(installs).toEqual([{ useSystemFfmpeg: true }]));
    listeners.get('tools://progress')?.({ payload: { id: 'twitch-downloader', pct: 30 } });
    const background = await screen.findByRole('progressbar', { name: 'Downloading the tools' });
    await waitFor(() => expect(background).toHaveAttribute('aria-valuenow', '30'));
    expect(model).toBeUndefined();

    runtime({ state: 'ready', cuda: true, root: 'r' });
    await waitFor(() => expect(model).toBeDefined());
    await user.click(screen.getByRole('button', { name: 'Next' }));

    // The tools step joins the running download instead of starting another one.
    expect(await screen.findByRole('progressbar', { name: 'TwitchDownloaderCLI' })).toBeVisible();
    await waitFor(() => expect(screen.getByRole('button', { name: 'Back' })).toBeDisabled());
    tools({ dir: 't', tools: [tool('twitch-downloader', true)], system_ffmpeg });
    await waitFor(() => expect(screen.getByRole('button', { name: 'Next' })).toBeEnabled());
    expect(installs).toHaveLength(1);

    // The model does not hold up the setup; an error can be retried here.
    listeners.get('model://progress')?.({ payload: { model: 'small', pct: 12 } });
    const label = 'Speech recognition model (small)';
    expect(await screen.findByRole('progressbar', { name: label })).toHaveAttribute(
      'aria-valuenow',
      '12',
    );
    model?.fail('no network');
    expect(await screen.findByText(/the first VOD tries again\. no network/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Next' })).toBeEnabled();
    await user.click(screen.getByRole('button', { name: 'Download the model again' }));
    await user.click(screen.getByRole('button', { name: 'Next' }));
    expect(
      await screen.findByRole('progressbar', { name: 'Speech recognition model' }),
    ).toBeVisible();
    model?.ok(null);
    await waitFor(() => expect(screen.queryByRole('progressbar')).not.toBeInTheDocument());
  });

  it('takes over a background download that ends while the tools are checked (#333)', async () => {
    wizard.go('tools');
    let status: (v: unknown) => void = () => {};
    commands.set('tools_status', () => new Promise((resolve) => (status = resolve)));
    const system_ffmpeg = { Ok: '7.1' };
    const result = (dir: string) => ({
      dir,
      tools: [tool('twitch-downloader', true)],
      system_ffmpeg,
    });
    render(App);
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Tools and models' }),
    ).toBeVisible();
    downloads.tools.result = result('t');
    status({ dir: 't', tools: [tool('twitch-downloader', false)], system_ffmpeg });
    await waitFor(() => expect(screen.getByRole('button', { name: 'Next' })).toBeEnabled());
    // One into another data folder does not count.
    downloads.tools.result = result('elsewhere');
    await waitFor(() => expect(screen.getByRole('button', { name: 'Next' })).toBeDisabled());
  });

  it('shows an error of the background download with a way to retry (#333)', async () => {
    const user = userEvent.setup();
    wizard.go('runtime');
    let tries = 0;
    commands.set('tools_status', () => ({
      dir: 't',
      tools: [tool('twitch-downloader', false)],
      system_ffmpeg: { Ok: '7.1' },
    }));
    commands.set('runtime_install', () => ({ state: 'ready', cuda: true, root: 'r' }));
    commands.set('whisper_model_fetch', () => null);
    commands.set('tools_install', () => {
      if (tries++ === 0) throw 'could not download twitch-downloader';
      return { dir: 't', tools: [tool('twitch-downloader', true)], system_ffmpeg: { Ok: '7.1' } };
    });
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Install' }));
    await waitFor(() => expect(downloads.tools.error).not.toBe(''));
    await user.click(screen.getByRole('button', { name: 'Next' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('could not download');
    await user.click(screen.getByRole('button', { name: /^Download/ }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Next' })).toBeEnabled());
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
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
    await waitFor(() => expect(screen.getByRole('button', { name: 'Next' })).toBeEnabled());

    // Unticking brings the ffmpeg download back.
    await user.click(screen.getByRole('checkbox'));
    expect(screen.getByRole('button', { name: 'Download (100 MB)' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Next' })).toBeDisabled();
  });

  it('asks for a usable ffmpeg where none can be downloaded', async () => {
    const user = userEvent.setup();
    wizard.go('tools');
    let filters = ['ass'];
    commands.set('tools_status', () => ({
      dir: 't',
      tools: [tool('twitch-downloader', true)],
      system_ffmpeg: filters.length
        ? { Err: { reason: 'missing_filters', filters } }
        : { Ok: '9.1' },
    }));
    render(App);
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'The installed ffmpeg lacks filters the clips need: ass.',
    );
    expect(screen.getByText('brew install ffmpeg-full')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Next' })).toBeDisabled();

    filters = [];
    await user.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Next' })).toBeEnabled());
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    // Nothing to choose: the installed ffmpeg is listed like the other tools.
    expect(screen.getByText('ffmpeg 9.1')).toBeInTheDocument();
    expect(screen.getByText('Installed on this computer')).toBeInTheDocument();
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
  });

  it('names the package manager for ffmpeg on Linux (#37)', async () => {
    const agent = vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('X11; Linux x86_64');
    wizard.go('tools');
    commands.set('tools_status', () => ({
      dir: 't',
      tools: [tool('twitch-downloader', true)],
      system_ffmpeg: { Err: { reason: 'not_found' } },
    }));
    render(App);
    expect(await screen.findByText('sudo apt install ffmpeg')).toBeInTheDocument();
    expect(screen.queryByText('brew install ffmpeg-full')).not.toBeInTheDocument();
    agent.mockRestore();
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

  it('connects Twitch with a device code and stores the channel', async () => {
    const user = userEvent.setup();
    wizard.go('twitch');
    commands.set('twitch_status', () => null);
    let confirm: (v: unknown) => void = () => {};
    commands.set('twitch_login_start', () => ({
      user_code: 'ABCD-EFGH',
      verification_uri: 'https://www.twitch.tv/activate',
      expires_in_s: 1800,
    }));
    commands.set('twitch_open_activation', (args) => {
      expect(args).toEqual({ url: 'https://www.twitch.tv/activate' });
      return null;
    });
    commands.set('twitch_login_wait', () => new Promise((resolve) => (confirm = resolve)));
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Connect with Twitch' }));
    expect(await screen.findByText('ABCD-EFGH')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Skip for now' })).not.toBeInTheDocument();
    confirm({ login: 'examplechannel', user_id: '7' });
    expect(await screen.findByText('Connected as examplechannel')).toBeInTheDocument();
    await waitFor(() => expect(settings.channel).toBe('examplechannel'));
    expect(screen.getByRole('button', { name: 'Next' })).toBeEnabled();
  });

  it('marks a channel name that cannot be saved (#525)', async () => {
    wizard.go('twitch');
    commands.set('twitch_status', () => null);
    commands.set('settings_save', () => {
      throw { kind: 'other', message: 'not a Twitch login name' };
    });
    render(App);
    const user = userEvent.setup();
    const channel = await screen.findByLabelText(t('wizard.twitch.manual'));
    await user.type(channel, 'no spaces');
    await user.click(screen.getByRole('button', { name: t('wizard.save') }));
    await waitFor(() => expect(channel).toHaveAttribute('aria-invalid', 'true'));
    expect(channel).toHaveAccessibleDescription(/not a Twitch login name/);
    await user.type(channel, 'x');
    expect(channel).not.toHaveAttribute('aria-invalid');
  });

  it('shows a loading state in each step until its data is there (#146)', async () => {
    // Each answer waits until the test releases it.
    const later = <T>(value: () => T) => {
      let release: () => void = () => {};
      const answer = new Promise<T>((resolve) => (release = () => resolve(value())));
      return { answer, release: () => release() };
    };

    wizard.go('tools');
    const tools = later(() => ({
      dir: 't',
      tools: [tool('ffmpeg', false, 100 * 1024 ** 2)],
      system_ffmpeg: { Err: { reason: 'not_found' } },
    }));
    commands.set('tools_status', () => tools.answer);
    const { unmount } = render(App);
    expect(await screen.findByRole('status')).toHaveTextContent('Checking…');
    expect(screen.queryByRole('button', { name: /Download/ })).not.toBeInTheDocument();
    tools.release();
    expect(await screen.findByRole('button', { name: 'Download (100 MB)' })).toBeInTheDocument();
    expect(screen.queryByText('Checking…')).not.toBeInTheDocument();
    unmount();

    wizard.go('twitch');
    settings.channel = 'examplechannel';
    const load = later(settingsResult);
    commands.set('settings_load', () => load.answer);
    const twitch = render(App);
    expect(await screen.findByRole('status')).toHaveTextContent('Checking…');
    expect(screen.queryByRole('button', { name: 'Connect with Twitch' })).not.toBeInTheDocument();
    expect(screen.queryByLabelText('Or only the channel name')).not.toBeInTheDocument();
    load.release();
    expect(await screen.findByText('Connected as examplechannel')).toBeInTheDocument();
    twitch.unmount();

    wizard.go('camera');
    const saved = later(() => {
      const r = settingsResult();
      (r.config.pipeline as Record<string, unknown>)['camera'] = {
        source: 'facecam',
        corner: 'top_right',
      };
      return r;
    });
    commands.set('settings_load', () => saved.answer);
    render(App);
    expect(await screen.findByRole('status')).toHaveTextContent('Loading…');
    expect(screen.queryByRole('radio')).not.toBeInTheDocument();
    saved.release();
    expect(await screen.findByRole('radio', { name: 'With a facecam' })).toBeChecked();
    expect(screen.getByRole('radio', { name: 'Top right' })).toBeChecked();
  });

  it('accepts a channel name without a Twitch login', async () => {
    const user = userEvent.setup();
    wizard.go('twitch');
    commands.set('twitch_status', () => null);
    render(App);
    await user.type(await screen.findByLabelText('Or only the channel name'), ' ExampleChannel ');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(settings.channel).toBe('examplechannel'));
    expect(screen.getByRole('button', { name: 'Next' })).toBeEnabled();
  });

  it('opens the Claude Code login and rechecks afterwards', async () => {
    const user = userEvent.setup();
    wizard.go('claude');
    const loggedOut = {
      state: 'installed',
      path: 'C:/claude.exe',
      version: '2.1.0',
      auth: { state: 'logged_out' },
    };
    commands.set('claude_status', () => loggedOut);
    commands.set('claude_login', () => ({
      ...loggedOut,
      auth: { state: 'logged_in', method: 'claude.ai', subscription: 'pro' },
    }));
    render(App);
    expect(await screen.findByText('Not logged in')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Next' })).toBeDisabled();
    await user.click(screen.getByRole('button', { name: 'Log in' }));
    expect(await screen.findByText('Logged in')).toBeInTheDocument();
    expect(screen.getByText('claude.ai · pro')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Next' })).toBeEnabled();
  });

  it('explains what happens without Claude Code', async () => {
    wizard.go('claude');
    commands.set('claude_status', () => ({ state: 'not_installed' }));
    render(App);
    expect(await screen.findByText('Claude Code is not installed')).toBeInTheDocument();
    expect(
      screen.getByText(/Claude Code means the command-line program\. The desktop or browser app/),
    ).toBeVisible();
    expect(screen.getByRole('button', { name: 'Skip for now' })).toBeEnabled();
  });

  it('switches to Codex and says when it is too old', async () => {
    const user = userEvent.setup();
    wizard.go('claude');
    commands.set('codex_status', () => ({ state: 'outdated', path: 'codex', version: '0.46.0' }));
    render(App);
    expect(await screen.findByText('Claude Code 2.1.0 found')).toBeInTheDocument();
    expect(screen.getByRole('radio', { name: 'Claude Code' })).toBeChecked();
    await user.click(screen.getByRole('radio', { name: 'Codex (OpenAI)' }));
    expect(await screen.findByText('Codex 0.46.0 is too old; please update it')).toBeVisible();
    expect(ai).toEqual({ provider: 'codex' });
    expect(screen.getByRole('button', { name: 'Next' })).toBeDisabled();
  });

  it('stores a local model only once it is chosen', async () => {
    const user = userEvent.setup();
    wizard.go('claude');
    const asked: unknown[] = [];
    commands.set('local_models', (args) => {
      asked.push(args);
      return ['a:8b', 'b:14b'];
    });
    render(App);
    expect(await screen.findByText('Claude Code 2.1.0 found')).toBeInTheDocument();
    await user.click(screen.getByRole('radio', { name: 'Local model (Ollama, LM Studio)' }));
    const model = await screen.findByRole('combobox', { name: 'Local model' });
    expect(asked).toEqual([{ url: 'http://localhost:11434/v1' }]);
    expect(ai).toBeUndefined();
    expect(screen.getByRole('button', { name: 'Next' })).toBeDisabled();
    await user.selectOptions(model, 'b:14b');
    await waitFor(() => expect(screen.getByRole('button', { name: 'Next' })).toBeEnabled());
    expect(ai).toEqual({
      provider: 'local',
      local_url: 'http://localhost:11434/v1',
      local_model: 'b:14b',
    });
  });

  it('writes the settings at the output step and lets the folder be changed', async () => {
    const user = userEvent.setup();
    wizard.go('output');
    commands.set('pick_folder', () => 'D:/Clips');
    render(App);
    expect(await screen.findByText('C:/Users/x/Videos/VOD2Clips')).toBeInTheDocument();
    expect(settings.exists).toBe(true);
    await user.click(screen.getByRole('button', { name: 'Choose folder…' }));
    expect(await screen.findByText('D:/Clips')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Use the default' }));
    expect(await screen.findByText('C:/Users/x/Videos/VOD2Clips')).toBeInTheDocument();
    expect(settings.output_dir).toBe('');
  });
});
