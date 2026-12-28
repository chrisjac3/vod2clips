import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import App from '../../App.svelte';
import { i18n, t } from '../i18n/index.svelte';
import { type MessageKey } from '../i18n/messages';
import { nav } from '../nav.svelte';
import { wizard } from '../wizard/state.svelte';
import { GROUPS } from './fields';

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
  convertFileSrc: (path: string) => path,
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

const defaults = () => ({
  channel: '',
  clip_min_seconds: 15,
  clip_max_seconds: 45,
  chat_reactions: [] as string[],
  subtitles: {
    font: 'Anton',
    size: 140,
    color: '&H00FFFFFF',
    highlight_color: '&H00D84FFF',
    enabled: true,
  },
  prompt: { channel_name: '', title_examples: [] as string[], chat_hints: [] as string[] },
  transcribe: { hotwords: [] as string[], replacements: [] as string[], second_pass: false },
  cuts: { enabled: false, min_pause_seconds: 0.8, padding_seconds: 0.15 },
  camera: { source: '', corner: '' },
  whisper_model: 'large-v3-turbo',
  whisper_model_cpu: 'small',
});
const stored = () => ({
  schema_version: 1,
  app: {
    locale: '',
    output_dir: '',
    data_dir: '',
    close_to_tray: false,
    notifications: true,
    daily_check: 'off',
    daily_check_time: '06:00',
  },
  pipeline: {
    ...defaults(),
    channel: 'examplechannel',
    clip_max_seconds: 60,
    subtitles: { ...defaults().subtitles, size: 120, color: '&H80FFFFFF' },
  },
});
let saved: unknown[] = [];
let validateProblems: (config: unknown) => { path: string; message: string }[] = () => [];

beforeEach(() => {
  wizard.dismiss();
  i18n.locale = 'en';
  nav.go('settings');
  saved = [];
  validateProblems = () => [];
  commands.clear();
  commands.set('settings_load', () => ({
    config: stored(),
    problems: [],
    exists: true,
    path: 'C:/cfg/config.json',
    output_dir: 'C:/Users/Demo/Videos/VOD2Clips',
  }));
  commands.set('settings_defaults', defaults);
  commands.set('settings_validate', (args) => validateProblems(args?.['config']));
  commands.set('settings_save', (args) => {
    saved.push(args?.['config']);
    return { config: args?.['config'], problems: [], exists: true, path: '', output_dir: '' };
  });
  commands.set('pick_folder', () => 'E:/Clips');
  commands.set('assets_list', () => ({
    dir: 'D:/assets',
    active_overlay: '',
    files: [
      {
        kind: 'font',
        name: 'Anton.ttf',
        path: 'D:/assets/fonts/Anton.ttf',
        size: 1,
        problem: null,
        family: 'Anton',
      },
      {
        kind: 'font',
        name: 'Bebas.otf',
        path: 'D:/assets/fonts/Bebas.otf',
        size: 1,
        problem: null,
        family: 'Bebas Neue',
      },
      {
        kind: 'music',
        name: 'a.mp3',
        path: 'D:/assets/music/a.mp3',
        size: 1,
        problem: null,
        family: null,
      },
    ],
  }));
});

/** Show a category of the settings (#218); waits for the settings to load. */
async function openCategory(user: ReturnType<typeof userEvent.setup>, name: string) {
  const nav = await screen.findByRole('navigation', { name: 'Setting groups' });
  await screen.findByRole('button', { name: 'Save' }); // loaded
  await user.click(within(nav).getByRole('button', { name: new RegExp(`^${name}`) }));
}

const savedPipeline = () => (saved.at(-1) as { pipeline: Record<string, unknown> }).pipeline;

describe('settings view', () => {
  it('shows one category at a time (#218)', async () => {
    const user = userEvent.setup();
    render(App);
    expect(await screen.findByLabelText('Twitch channel')).toHaveValue('examplechannel');
    expect(screen.queryByRole('heading', { name: 'Layout & facecam' })).not.toBeInTheDocument();
    await openCategory(user, 'Look');
    expect(screen.getByRole('heading', { name: 'Layout & facecam' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Look' })).toHaveAttribute('aria-current', 'page');
    expect(screen.queryByLabelText('Twitch channel')).not.toBeInTheDocument();
    await openCategory(user, 'App');
    expect(screen.getByRole('heading', { name: 'Folders' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
  });

  it('keeps expert values in a collapsed part and opens it for a problem (#218)', async () => {
    const user = userEvent.setup();
    validateProblems = (config) =>
      (config as { pipeline: { candidate_count?: number } }).pipeline.candidate_count === 0
        ? [{ path: 'pipeline.candidate_count', message: 'must be at least 1' }]
        : [];
    render(App);
    await openCategory(user, 'Clips');
    const candidates = screen.getByLabelText('Candidates');
    const advanced = candidates.closest('details') as HTMLDetailsElement;
    expect(advanced).not.toHaveAttribute('open');
    expect(within(advanced).getByText(/^Advanced \(\d+\)$/)).toBeInTheDocument();
    validateProblems = () => [{ path: 'pipeline.candidate_count', message: 'must be at least 1' }];
    await user.click(screen.getByRole('checkbox', { name: 'Cut out pauses' })); // any change
    await waitFor(() => expect(advanced).toHaveAttribute('open'));
    expect(screen.getByText('must be at least 1')).toBeInTheDocument();
  });

  it('finds every setting by its name, in any category (#218)', async () => {
    const user = userEvent.setup();
    render(App);
    const search = await screen.findByRole('searchbox', { name: 'Search settings' });
    await screen.findByRole('button', { name: 'Save' });
    for (const f of GROUPS.flatMap((g) => g.fields)) {
      await fireEvent.input(search, { target: { value: t(`settings.${f.path}` as MessageKey) } });
      expect(document.getElementById(`set-${f.path.replaceAll('.', '-')}`), f.path).not.toBeNull();
    }
    await user.clear(search);
    await user.type(search, 'pause');
    expect(screen.getByLabelText('Minimum pause')).toBeInTheDocument(); // hidden on its page
    expect(screen.queryByLabelText('Twitch channel')).not.toBeInTheDocument();
    await user.type(search, 'xyz');
    expect(screen.getByText('No setting matches “pausexyz”.')).toBeInTheDocument();
    await openCategory(user, 'Clips');
    expect(search).toHaveValue('');
    expect(screen.getByLabelText('Longest clip')).toBeInTheDocument();
  });

  it('marks changed values and resets one of them (#218)', async () => {
    const user = userEvent.setup();
    render(App);
    await openCategory(user, 'Clips');
    expect(screen.queryByRole('button', { name: 'Reset Shortest clip to the default' })).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Reset Longest clip to the default' }));
    expect(screen.getByLabelText('Longest clip')).toHaveValue(45);
    expect(screen.queryByRole('button', { name: 'Reset Longest clip to the default' })).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(savedPipeline()['clip_max_seconds']).toBe(45);
  });

  it('asks before unsaved settings are lost (#410)', async () => {
    const user = userEvent.setup();
    render(App);
    await openCategory(user, 'Clips');
    await user.click(screen.getByRole('button', { name: 'Reset Longest clip to the default' }));
    const saves = saved.length;

    await user.click(screen.getByRole('button', { name: 'Run setup again' }));
    const ask = () =>
      screen.getByRole('alertdialog', { name: 'Your changes have not been saved.' });
    await user.click(within(ask()).getByRole('button', { name: 'Keep editing' }));
    expect(wizard.finished).toBe(true);

    await user.click(screen.getByRole('button', { name: 'Logs' }));
    expect(nav.view).toBe('settings');
    await user.click(within(ask()).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(nav.view).toBe('logs'));
    expect(saved).toHaveLength(saves + 1);
    expect(savedPipeline()['clip_max_seconds']).toBe(45);
  });

  it('shows dependent values only while their switch is on (#218)', async () => {
    const user = userEvent.setup();
    render(App);
    await openCategory(user, 'Clips');
    expect(screen.queryByLabelText('Minimum pause')).not.toBeInTheDocument();
    await user.click(screen.getByRole('checkbox', { name: 'Cut out pauses' }));
    expect(screen.getByLabelText('Minimum pause')).toHaveValue(0.8);
  });

  it('offers the Whisper models with a description and a recommendation (#163)', async () => {
    const user = userEvent.setup();
    const config = stored();
    config.pipeline.whisper_model_cpu = 'distil-small.en'; // set by hand in the settings file
    commands.set('settings_load', () => ({ config, problems: [], exists: true, path: '' }));
    render(App);
    await openCategory(user, 'AI');
    const gpu = await screen.findByLabelText('Model (GPU)');
    expect(gpu).toHaveValue('large-v3-turbo');
    expect(
      within(gpu).getByRole('option', { name: 'large-v3-turbo (recommended)' }),
    ).toBeInTheDocument();
    expect(gpu).toHaveAccessibleDescription(/nearly as accurate as large-v3/);

    await user.selectOptions(gpu, 'large-v3');
    expect(gpu).toHaveAccessibleDescription(/the most accurate/);

    const cpu = screen.getByLabelText('Model (CPU)');
    expect(cpu).toHaveValue('distil-small.en');
    expect(within(cpu).getByRole('option', { name: 'small (recommended)' })).toBeInTheDocument();
    expect(cpu).toHaveAccessibleDescription(/set by hand in the settings file/);

    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(savedPipeline()['whisper_model']).toBe('large-v3');
    expect(savedPipeline()['whisper_model_cpu']).toBe('distil-small.en');
  });

  it('recommends a Claude model and describes the chosen one (#472)', async () => {
    const user = userEvent.setup();
    render(App);
    await openCategory(user, 'AI');
    const model = await screen.findByLabelText('Claude model');
    expect(within(model).getByRole('option', { name: 'sonnet (recommended)' })).toBeInTheDocument();
    await user.selectOptions(model, 'opus');
    expect(model).toHaveAccessibleDescription(/uses up your quota much faster/);
  });

  it('offers a model of its own for the AI edit, with Claude only (#493)', async () => {
    const user = userEvent.setup();
    render(App);
    await openCategory(user, 'AI');
    const model = await screen.findByLabelText('Model for the AI edit');
    expect(
      within(model)
        .getAllByRole('option')
        .map((o) => o.textContent?.trim()),
    ).toEqual(['Same as for the clip selection', 'sonnet', 'opus', 'haiku']);
    await user.selectOptions(model, 'opus');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(savedPipeline()['ai']).toMatchObject({ cut_model: 'opus' });
    await user.selectOptions(screen.getByLabelText('AI'), 'codex');
    expect(screen.queryByLabelText('Model for the AI edit')).toBeNull();
  });

  it('checks typed numbers before saving and saves valid changes', async () => {
    const user = userEvent.setup();
    render(App);
    await openCategory(user, 'Clips');
    const longest = await screen.findByLabelText('Longest clip');
    await user.clear(longest);
    await user.type(longest, '4.5');
    expect(screen.getByText('Enter a whole number.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    await user.clear(longest);
    await user.type(longest, '50');
    expect(screen.queryByText('Enter a whole number.')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(savedPipeline()['clip_max_seconds']).toBe(50);
    expect(await screen.findByText('Saved.')).toBeInTheDocument();
  });

  it('shows the backend checks at the field and in the group list', async () => {
    const user = userEvent.setup();
    validateProblems = (config) =>
      (config as { pipeline: { clip_max_seconds: number } }).pipeline.clip_max_seconds <= 15
        ? [{ path: 'pipeline.clip_max_seconds', message: 'must be greater than clip_min_seconds' }]
        : [];
    render(App);
    await openCategory(user, 'Clips');
    const longest = await screen.findByLabelText('Longest clip');
    await user.clear(longest);
    await user.type(longest, '10');
    expect(await screen.findByText('must be greater than clip_min_seconds')).toBeInTheDocument();
    expect(longest).toHaveAttribute('aria-invalid', 'true');
    const groups = screen.getByRole('navigation', { name: 'Setting groups' });
    expect(
      within(within(groups).getByRole('button', { name: /^Clips/ })).getByLabelText(
        'Values to fix: 1',
      ),
    ).toBeInTheDocument();
  });

  it('shakes a refused value once it is confirmed, not while typing (#525)', async () => {
    vi.stubGlobal('matchMedia', () => ({ matches: false }));
    const shake = vi.spyOn(Element.prototype, 'animate');
    const user = userEvent.setup();
    validateProblems = (config) =>
      (config as { pipeline: { clip_max_seconds: number } }).pipeline.clip_max_seconds <= 15
        ? [{ path: 'pipeline.clip_max_seconds', message: 'too short' }]
        : [];
    try {
      render(App);
      await openCategory(user, 'Clips');
      const longest = await screen.findByLabelText('Longest clip');
      const shakes = () => shake.mock.contexts.filter((el) => el === longest).length;
      await user.clear(longest);
      await user.type(longest, '4.5'); // refused here
      expect(shakes()).toBe(0);
      await user.tab();
      expect(shakes()).toBe(1);

      await user.clear(longest);
      await user.type(longest, '10'); // refused by the backend, after the field was left
      await user.tab();
      expect(shakes()).toBe(1);
      await screen.findByText('too short');
      await waitFor(() => expect(shakes()).toBe(2));

      await user.clear(longest);
      await user.type(longest, '50');
      await user.tab();
      await waitFor(() => expect(screen.queryByText('too short')).toBeNull());
      expect(shakes()).toBe(2);
    } finally {
      shake.mockRestore();
      vi.unstubAllGlobals();
    }
  });

  it('brings a refused field from another category on screen (#525)', async () => {
    const user = userEvent.setup();
    commands.set('settings_save', () => {
      throw {
        kind: 'invalid',
        problems: [{ path: 'pipeline.clip_max_seconds', message: 'too short' }],
      };
    });
    render(App);
    await user.type(await screen.findByLabelText('Twitch channel'), 'x');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByLabelText('Longest clip')).toHaveAttribute('aria-invalid', 'true');
  });

  it('resets one group to the defaults', async () => {
    const user = userEvent.setup();
    render(App);
    await openCategory(user, 'Look');
    expect(
      await screen.findByLabelText('Size', { selector: '#set-pipeline-subtitles-size' }),
    ).toHaveValue(120);
    await user.click(screen.getByRole('button', { name: 'Reset Subtitles to defaults' }));
    expect(screen.getByLabelText('Size', { selector: '#set-pipeline-subtitles-size' })).toHaveValue(
      140,
    );
    expect(screen.getByLabelText('Height', { selector: '#set-pipeline-subtitles-y' })).toHaveValue(
      null,
    );
    await user.click(screen.getByRole('button', { name: 'Save' }));
    const subtitles = savedPipeline()['subtitles'] as Record<string, unknown>;
    expect(subtitles['size']).toBe(140);
    expect(subtitles['color']).toBe('&H00FFFFFF');
  });

  it('resets a group with a list to the defaults', async () => {
    const user = userEvent.setup();
    const own = stored();
    own.pipeline.chat_reactions = ['mine'];
    commands.set('settings_load', () => ({
      config: own,
      problems: [],
      exists: true,
      path: '',
      output_dir: '',
    }));
    commands.set('settings_defaults', () => ({ ...defaults(), chat_reactions: ['lol', 'wow'] }));
    render(App);
    await openCategory(user, 'Clips');
    await user.click(await screen.findByRole('button', { name: 'Reset Clips to defaults' }));
    expect(await screen.findByText(/^Clips: defaults restored/)).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(savedPipeline()['chat_reactions']).toEqual(['lol', 'wow']);
  });

  it('puts a placed logo back on the line when its group is reset (#221)', async () => {
    const user = userEvent.setup();
    const placed = stored();
    Object.assign(placed.pipeline, {
      overlay: {
        enabled: true,
        file: 'overlay/Logo.png',
        layouts: 'split',
        x: 900,
        y: 200,
        width: 300,
      },
    });
    commands.set('settings_load', () => ({
      config: placed,
      problems: [],
      exists: true,
      path: 'C:/cfg/config.json',
      output_dir: '',
    }));
    render(App);
    await openCategory(user, 'Look');
    await user.click(await screen.findByRole('button', { name: 'Reset Logo to defaults' }));
    await user.click(screen.getByRole('button', { name: 'Save' }));
    const overlay = savedPipeline()['overlay'] as Record<string, unknown>;
    expect([overlay['x'], overlay['y'], overlay['width']]).toEqual([
      undefined,
      undefined,
      undefined,
    ]);
  });

  it('draws the channel name instead of an image when chosen (#221)', async () => {
    const user = userEvent.setup();
    render(App);
    await openCategory(user, 'Look');
    const source = await screen.findByLabelText('Source', {
      selector: '#set-pipeline-overlay-source',
    });
    expect(document.getElementById('set-pipeline-overlay-file')).not.toBeNull();
    expect(document.getElementById('set-pipeline-overlay-name_style')).toBeNull();
    await user.selectOptions(source, 'name');
    expect(document.getElementById('set-pipeline-overlay-file')).toBeNull();
    await user.selectOptions(
      screen.getByLabelText('Name style', { selector: '#set-pipeline-overlay-name_style' }),
      'handle',
    );
    await user.click(screen.getByRole('button', { name: 'Save' }));
    const overlay = savedPipeline()['overlay'] as Record<string, unknown>;
    expect([overlay['source'], overlay['name_style']]).toEqual(['name', 'handle']);
  });

  it('sets the default subtitle height by moving the preview (#225)', async () => {
    const user = userEvent.setup();
    render(App);
    await openCategory(user, 'Look');
    const height = await screen.findByRole('slider', {
      name: 'Default subtitle height (drag or arrow keys)',
    });
    const field = screen.getByLabelText('Height', { selector: '#set-pipeline-subtitles-y' });
    expect(height).toHaveAttribute('aria-valuenow', '1150'); // the core's default without a value
    height.focus();
    await user.keyboard('{Shift>}{ArrowUp}{/Shift}');
    expect(field).toHaveValue(1100);
    expect(height).toHaveAttribute('aria-valuenow', '1100');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect((savedPipeline()['subtitles'] as Record<string, unknown>)['y']).toBe(1100);
  });

  it('switches the window settings and resets them to their defaults', async () => {
    const user = userEvent.setup();
    render(App);
    await openCategory(user, 'App');
    const tray = await screen.findByRole('checkbox', { name: 'Close to tray' });
    const notifications = screen.getByRole('checkbox', { name: 'Notifications' });
    expect(tray).not.toBeChecked();
    expect(notifications).toBeChecked();
    await user.click(tray);
    await user.click(notifications);
    await user.click(screen.getByRole('button', { name: 'Save' }));
    const app = () => (saved.at(-1) as { app: Record<string, unknown> }).app;
    expect(app()).toMatchObject({ close_to_tray: true, notifications: false });
    await user.click(screen.getByRole('button', { name: 'Reset Window to defaults' }));
    expect(tray).not.toBeChecked();
    expect(notifications).toBeChecked();
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(app()).toMatchObject({ close_to_tray: false, notifications: true });
  });

  it('asks before turning on the daily check while the original task exists', async () => {
    const user = userEvent.setup();
    commands.set('schedule_status', () => ({ legacy_task: true, task: false, autostart: false }));
    render(App);
    const how = await screen.findByLabelText('How');
    expect([...(how as HTMLSelectElement).options].map((o) => o.text)).toEqual([
      'Off',
      'Scheduled task',
      'Start at login',
    ]);
    expect(screen.queryByLabelText('Time')).not.toBeInTheDocument(); // only while it is on
    await user.selectOptions(how, 'task');
    expect(screen.getByLabelText('Time')).toHaveValue('06:00');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    const dialog = screen.getByRole('alertdialog', {
      name: 'The original pipeline is still scheduled',
    });
    expect(dialog).toHaveTextContent('TwitchTikTokClips');
    expect(saved).toEqual([]);

    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
    expect(saved).toEqual([]);

    await user.click(screen.getByRole('button', { name: 'Save' }));
    await user.click(screen.getByRole('button', { name: 'Turn on anyway' }));
    const app = (saved.at(-1) as { app: Record<string, unknown> }).app;
    expect(app['daily_check']).toBe('task');
  });

  it('saves the daily check without asking when there is no original task', async () => {
    const user = userEvent.setup();
    commands.set('schedule_status', () => ({ legacy_task: false, task: false, autostart: false }));
    render(App);
    await user.selectOptions(await screen.findByLabelText('How'), 'autostart');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
    expect((saved.at(-1) as { app: Record<string, unknown> }).app['daily_check']).toBe('autostart');
  });

  it('edits colours, lists and folders', async () => {
    const user = userEvent.setup();
    render(App);
    await openCategory(user, 'Look');
    const colour = await screen.findByLabelText('Colour');
    expect(colour).toHaveValue('#ffffff');
    (colour as HTMLInputElement).value = '#ff0000';
    colour.dispatchEvent(new Event('input', { bubbles: true }));
    await openCategory(user, 'AI');
    await user.type(screen.getByLabelText('Title examples'), 'ER KANN ES NICHT{Enter}{Enter}WAS?!');
    await openCategory(user, 'App');
    await user.click(
      within(screen.getByLabelText('Output folder').parentElement as HTMLElement).getByRole(
        'button',
        {
          name: 'Choose…',
        },
      ),
    );
    expect(screen.getByLabelText('Output folder')).toHaveValue('E:/Clips');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    const pipeline = savedPipeline();
    expect((pipeline['subtitles'] as Record<string, unknown>)['color']).toBe('&H800000FF');
    expect((pipeline['prompt'] as Record<string, unknown>)['title_examples']).toEqual([
      'ER KANN ES NICHT',
      'WAS?!',
    ]);
    expect((saved.at(-1) as { app: Record<string, unknown> }).app['output_dir']).toBe('E:/Clips');
  });

  it('shows the problems when saving is refused, and discards changes', async () => {
    const user = userEvent.setup();
    commands.set('settings_save', () => {
      throw {
        kind: 'invalid',
        problems: [{ path: 'pipeline.channel', message: 'must be a Twitch login name' }],
      };
    });
    render(App);
    const channel = await screen.findByLabelText('Twitch channel');
    await user.type(channel, '!');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Not saved');
    expect(screen.getByText('must be a Twitch login name')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Discard changes' }));
    expect(screen.getByLabelText('Twitch channel')).toHaveValue('examplechannel');
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled());
  });

  it('offers own and installed fonts with a search and previews the subtitles (#162)', async () => {
    commands.set('fonts_installed', () => [
      { family: 'Anton', path: 'C:/Windows/Fonts/anton.ttf' },
      { family: 'Arial', path: 'C:/Windows/Fonts/arial.ttf' },
      { family: 'Comic Sans MS', path: 'C:/Windows/Fonts/comic.ttf' },
    ]);
    const user = userEvent.setup();
    render(App);
    await openCategory(userEvent.setup(), 'Look');
    const preview = await screen.findByRole('group', { name: 'Subtitle preview' });
    expect(preview).toHaveTextContent('THAT WAS');
    const font = document.getElementById('set-pipeline-subtitles-font') as HTMLInputElement;
    expect(font).toHaveRole('combobox');
    expect(font).toHaveValue('Anton');

    await user.click(font);
    const list = screen.getByRole('listbox');
    const names = (el: HTMLElement) =>
      within(el)
        .getAllByRole('option')
        .map((o) => o.textContent?.trim());
    await waitFor(() =>
      expect(names(within(list).getByRole('group', { name: 'Installed fonts' }))).toEqual([
        'Arial',
        'Comic Sans MS',
      ]),
    );
    expect(names(within(list).getByRole('group', { name: 'Your fonts' }))).toEqual([
      'Anton',
      'Bebas Neue',
    ]);
    expect(within(list).getByRole('option', { name: 'Anton' })).toHaveAttribute(
      'aria-selected',
      'true',
    );

    await user.type(font, 'comic');
    expect(names(screen.getByRole('listbox'))).toEqual(['Comic Sans MS']);
    await user.keyboard('{Enter}');
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(font).toHaveValue('Comic Sans MS');
    expect(screen.queryByText(/No font named/)).not.toBeInTheDocument();
    await user.click(font);
    await user.type(font, 'zzz');
    expect(screen.getByText('No font matches.')).toBeVisible();
    await user.keyboard('{Escape}');
    expect(font).toHaveValue('Comic Sans MS');

    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect((savedPipeline()['subtitles'] as Record<string, unknown>)['font']).toBe('Comic Sans MS');
  });

  it('chooses the hook font or leaves it automatic (#162)', async () => {
    commands.set('fonts_installed', () => [
      { family: 'Arial', path: 'C:/Windows/Fonts/arial.ttf' },
    ]);
    const user = userEvent.setup();
    render(App);
    await openCategory(userEvent.setup(), 'Look');
    expect(
      await screen.findByText('Font: Anton (the first font in Assets → Fonts).'),
    ).toBeVisible();
    const font = document.getElementById('set-pipeline-title_overlay-font') as HTMLInputElement;
    expect(font).toHaveValue('Automatic');

    await user.click(font);
    expect(screen.getByRole('option', { name: 'Automatic' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    await waitFor(() => expect(screen.getByRole('option', { name: 'Arial' })).toBeVisible());
    await user.keyboard('{ArrowDown}{ArrowDown}{ArrowDown}{Enter}');
    expect(font).toHaveValue('Arial');
    expect(screen.getByText('Font: Arial.')).toBeVisible();

    await user.click(font);
    await user.click(screen.getByRole('option', { name: 'Automatic' }));
    expect(font).toHaveValue('Automatic');
    await user.click(font);
    await user.click(screen.getByRole('option', { name: 'Bebas Neue' }));
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect((savedPipeline()['title_overlay'] as Record<string, unknown>)['font']).toBe(
      'Bebas Neue',
    );
  });

  it('shows the hook as set and follows a change at once (#165)', async () => {
    const user = userEvent.setup();
    const config = stored();
    Object.assign(config.pipeline, {
      title_overlay: { enabled: true, style: 'box', size: 80, position: 'above', gap: 14 },
    });
    commands.set('settings_load', () => ({ config, problems: [], exists: true, path: '' }));
    render(App);
    await openCategory(userEvent.setup(), 'Look');
    const preview = await screen.findByRole('img', { name: 'Hook preview' });
    expect(preview).toHaveTextContent('NOBODY SAW THAT COMING');
    const hook = within(preview).getByTestId('hook');
    expect(hook.className).toContain('-translate-y-full');
    expect(
      await screen.findByText('Font: Anton (the first font in Assets → Fonts).'),
    ).toBeVisible();

    const position = screen
      .getAllByLabelText('Position')
      .find((el) => (el as HTMLSelectElement).value === 'above') as HTMLSelectElement;
    await user.selectOptions(position, 'below');
    expect(within(preview).getByTestId('hook').className).not.toContain('-translate-y-full');
  });

  it('draws the previews on a frame of the chosen clip and remembers the choice (#165)', async () => {
    const user = userEvent.setup();
    const asked: unknown[] = [];
    const item = (vod: string, index: number, title: string, created: number) => ({
      vod_id: vod,
      source: 'vod',
      index,
      title,
      hook: '',
      caption: '',
      start: 0,
      end: 30,
      clean_file: null,
      music_file: null,
      created_at: created,
      clean_exists: true,
      music_exists: false,
      resolve_dir: `C:/out/${vod}/resolve/0${index}`,
    });
    commands.set('clips_list', () => [
      item('7', 1, 'Old clip', Date.UTC(2026, 11, 1)),
      item('8', 2, 'New clip', Date.UTC(2026, 11, 9)),
      { ...item('9', 1, 'No package', Date.UTC(2026, 11, 10)), resolve_dir: null },
    ]);
    commands.set('clip_thumbnail', (args) => {
      asked.push(args);
      return `data:image/jpeg;base64,${String(args?.['path']).length}`;
    });
    render(App);
    await openCategory(userEvent.setup(), 'Look');
    const preview = await screen.findByRole('img', { name: 'Hook preview' });
    await waitFor(() => expect(preview.getAttribute('style')).toContain('url('));
    expect(asked.at(-1)).toEqual({ path: 'C:/out/8/resolve/02/video.mp4', width: 432 });

    const picker = screen.getAllByLabelText('Preview clip')[0] as HTMLSelectElement;
    expect([...picker.options].map((o) => o.textContent?.split(' · ')[0])).toEqual([
      'Newest clip',
      'New clip',
      'Old clip',
      'No clip (plain background)',
    ]);
    await user.selectOptions(picker, '7/1');
    await waitFor(() =>
      expect(asked.at(-1)).toEqual({ path: 'C:/out/7/resolve/01/video.mp4', width: 432 }),
    );
    await user.selectOptions(picker, 'none');
    await waitFor(() => expect(preview.getAttribute('style')).toContain('linear-gradient'));

    await user.selectOptions(picker, '7/1');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(saved).toHaveLength(1));
    expect((saved[0] as { app: Record<string, unknown> }).app['preview_clip']).toBe('7/1');
  });

  it('shows the safe zone of the chosen platform on every preview (#326)', async () => {
    const user = userEvent.setup();
    render(App);
    await openCategory(user, 'Look');
    const zones = () => screen.queryAllByRole('img', { name: 'Area TikTok leaves free' });
    const selects = await screen.findAllByLabelText('Post on');
    expect(zones()).toHaveLength(0);
    await user.selectOptions(selects[0] as HTMLElement, 'TikTok');
    expect(zones()).toHaveLength(selects.length);
    expect(selects.map((s) => (s as HTMLSelectElement).value)).toEqual(selects.map(() => 'tiktok'));
    expect(localStorage.getItem('vod2clips.platform')).toBe('tiktok');
    await user.selectOptions(selects[0] as HTMLElement, 'No guide');
    expect(zones()).toHaveLength(0);
    localStorage.clear();
  });

  it('warns when the subtitle font is not in the assets', async () => {
    commands.set('assets_list', () => ({ dir: 'D:/assets', active_overlay: '', files: [] }));
    render(App);
    await openCategory(userEvent.setup(), 'Look');
    expect(await screen.findByText(/No font named “Anton” in the assets/)).toBeInTheDocument();
  });
});
