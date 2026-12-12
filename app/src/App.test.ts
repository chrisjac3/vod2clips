import { render, screen } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from './App.svelte';
import StatusBar from './lib/components/StatusBar.svelte';
import { i18n } from './lib/i18n/index.svelte';
import { nav } from './lib/nav.svelte';
import { wizard } from './lib/wizard/state.svelte';

// The shell tests run without a backend: views that load data show their error state.
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(() => Promise.reject('no backend in this test')),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));

beforeEach(() => wizard.dismiss());

afterEach(() => {
  i18n.locale = 'en';
  nav.go('dashboard');
});

describe('app shell', () => {
  it('shows the sidebar with all eight views and marks the current one', () => {
    render(App);
    const nav = screen.getByRole('navigation', { name: 'Main navigation' });
    const items = nav.querySelectorAll('button');
    expect([...items].map((b) => b.textContent?.trim())).toEqual([
      'Dashboard',
      'VODs',
      'Review',
      'Clips',
      'Assets',
      'References',
      'Settings',
      'Logs',
    ]);
    expect(screen.getByRole('button', { name: 'Dashboard' })).toHaveAttribute(
      'aria-current',
      'page',
    );
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Dashboard');
  });

  it('is fully usable with the keyboard', async () => {
    const user = userEvent.setup();
    render(App);
    await user.tab();
    const skip = screen.getByRole('link', { name: 'Skip to content' });
    expect(skip).toHaveFocus();
    expect(skip).toHaveAttribute('href', '#main');
    await user.tab();
    expect(screen.getByRole('button', { name: 'Dashboard' })).toHaveFocus();
    await user.tab();
    await user.keyboard('{Enter}');
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('VODs');
    expect(screen.getByRole('button', { name: 'VODs' })).toHaveAttribute('aria-current', 'page');
  });

  it('offers a next step in empty states', async () => {
    const user = userEvent.setup();
    render(App);
    await user.click(screen.getByRole('button', { name: 'Clips' }));
    expect(screen.getByRole('heading', { level: 2 })).toHaveTextContent('No clips yet');
    await user.click(screen.getByRole('button', { name: 'Go to VODs' }));
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('VODs');
  });

  it('switches the language without a reload', async () => {
    const user = userEvent.setup();
    render(App);
    await user.selectOptions(screen.getByRole('combobox', { name: 'Language' }), 'de');
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Übersicht');
    expect(screen.getByRole('navigation', { name: 'Hauptnavigation' })).toBeInTheDocument();
    expect(screen.getByRole('status')).toHaveTextContent('Kein Job aktiv');
  });
});

describe('status bar', () => {
  it('shows the running job with its progress', () => {
    render(StatusBar, { job: { title: 'Rendering clip 3/12', pct: 41.6 } });
    const bar = screen.getByRole('progressbar', { name: 'Rendering clip 3/12' });
    expect(bar).toHaveAttribute('aria-valuenow', '42');
    expect(screen.getByRole('status')).toHaveTextContent('42 %');
  });
});
