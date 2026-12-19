import { render, screen, waitFor } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import App from '../../App.svelte';
import { i18n } from '../i18n/index.svelte';
import { nav } from '../nav.svelte';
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
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

const lines = [
  { file: 'app.log', text: '10:00 INFO started', level: 'info' },
  { file: 'app.log', text: '10:01 WARN slow disk', level: 'warn' },
  { file: 'core.log', text: '10:02 ERROR render failed', level: 'error' },
];

beforeEach(() => {
  wizard.dismiss();
  i18n.locale = 'en';
  nav.go('logs');
  commands.clear();
  commands.set('logs_search', (args) => {
    const query = String(args?.['query'] ?? '').toLowerCase();
    const order = ['trace', 'debug', 'info', 'warn', 'error'];
    const min = args?.['level'] as string | null;
    const found = lines.filter(
      (l) =>
        l.text.toLowerCase().includes(query) &&
        (min === null || order.indexOf(l.level) >= order.indexOf(min)),
    );
    return { lines: found, total: found.length, dir: 'C:/logs' };
  });
});

describe('logs view', () => {
  it('lists the lines of all logs', async () => {
    render(App);
    expect(await screen.findByText('10:02 ERROR render failed')).toBeInTheDocument();
    expect(screen.getByText('Lines: 3')).toBeInTheDocument();
    expect(screen.getByText('10:01 WARN slow disk')).toHaveAttribute('title', 'app.log');
  });

  it('searches as you type and filters by level', async () => {
    const user = userEvent.setup();
    const search = vi.fn(commands.get('logs_search'));
    commands.set('logs_search', search);
    render(App);
    await screen.findByText('Lines: 3');
    await user.type(screen.getByRole('searchbox', { name: 'Search the logs' }), 'disk');
    expect(await screen.findByText('Lines: 1')).toBeInTheDocument();
    expect(screen.queryByText('10:00 INFO started')).not.toBeInTheDocument();
    // typing is debounced: one search for the whole word, not one per key
    expect(search.mock.calls.length).toBeLessThanOrEqual(3);

    await user.clear(screen.getByRole('searchbox'));
    await user.selectOptions(screen.getByRole('combobox', { name: 'Level' }), 'Errors only');
    await waitFor(() => expect(screen.getByText('Lines: 1')).toBeInTheDocument());
    expect(screen.getByText('10:02 ERROR render failed')).toBeInTheDocument();
  });

  it('says how many lines matched when only the newest are shown', async () => {
    commands.set('logs_search', () => ({ lines: lines.slice(2), total: 5000, dir: null }));
    render(App);
    expect(await screen.findByText('Lines: 5000, showing the newest 1')).toBeInTheDocument();
  });

  it('shows an empty state without logs', async () => {
    commands.set('logs_search', () => ({ lines: [], total: 0, dir: null }));
    render(App);
    expect(await screen.findByText('No runs yet')).toBeInTheDocument();
  });

  it('exports the logs and says where they went', async () => {
    const user = userEvent.setup();
    commands.set('logs_export', () => 'D:/exports/vod2clips-logs.zip');
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Create diagnostics package' }));
    expect(await screen.findByText('Saved: D:/exports/vod2clips-logs.zip')).toBeInTheDocument();
  });

  it('says nothing when the export is cancelled and shows errors', async () => {
    const user = userEvent.setup();
    commands.set('logs_export', () => null);
    commands.set('logs_open_folder', () => {
      throw 'could not open the folder: denied';
    });
    render(App);
    await user.click(await screen.findByRole('button', { name: 'Create diagnostics package' }));
    expect(screen.queryByText(/^Saved:/)).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Open folder' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('denied');
  });
});
