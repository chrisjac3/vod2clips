import { fireEvent, render, screen } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { skipOnFreshInstall } from '../whats-new/versions';
import WhatsNewButton from './WhatsNewButton.svelte';

vi.mock('../whats-new/entries', () => ({
  ENTRIES: [
    { version: __APP_VERSION__, de: ['Neu'], en: ['New one', 'New two'] },
    { version: '0.0.1', de: ['Alt'], en: ['Old'] },
  ],
}));

const SEEN = 'vod2clips.whats_new_seen';

// The app calls skipOnFreshInstall at start, before the setup can finish.
function setup(seen: string | null, setupFinished = true) {
  if (seen !== null) localStorage.setItem(SEEN, seen);
  skipOnFreshInstall(setupFinished);
  render(WhatsNewButton);
}

describe('WhatsNewButton', () => {
  beforeEach(() => localStorage.clear());

  it('offers the news after an update and opens them only on a click', async () => {
    setup('0.0.0');
    const button = screen.getByRole('button', { name: "What's new?" });
    expect(screen.queryByRole('dialog')).toBeNull();

    await fireEvent.click(button);
    const dialog = await screen.findByRole('dialog', { name: "What's new" });
    expect(dialog.textContent).toContain('New two');
    expect(dialog.textContent).toContain('Old');
    expect(screen.queryByRole('button', { name: "What's new?" })).toBeNull();
    expect(localStorage.getItem(SEEN)).toBe(__APP_VERSION__);

    await fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('shows nothing once the news were opened', async () => {
    setup(__APP_VERSION__);
    expect(screen.queryByRole('button', { name: "What's new?" })).toBeNull();
  });

  it('shows nothing on a fresh install', async () => {
    setup(null, false);
    expect(screen.queryByRole('button', { name: "What's new?" })).toBeNull();
    expect(localStorage.getItem(SEEN)).toBe(__APP_VERSION__);
  });

  it('shows the current version after an update from a build without this button', async () => {
    setup(null);
    await fireEvent.click(screen.getByRole('button', { name: "What's new?" }));
    const dialog = await screen.findByRole('dialog');
    expect(dialog.textContent).toContain('New one');
    expect(dialog.textContent).not.toContain('Old');
  });
});
