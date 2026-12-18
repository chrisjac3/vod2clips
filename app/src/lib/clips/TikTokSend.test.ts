import { render, screen, waitFor } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { i18n } from '../i18n/index.svelte';
import TikTokSend from './TikTokSend.svelte';

const FILE = 'C:/out/clip.mp4';
let loggedIn = true;
let statuses: unknown[] = [];
let uploads = 0;
let stored: Record<string, unknown> | null = null;
let progress: ((e: { payload: unknown }) => void) | null = null;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string) => {
    switch (cmd) {
      case 'tiktok_status':
        return Promise.resolve({
          client_key: 'k',
          user: loggedIn ? { open_id: 'o', display_name: 'Example' } : null,
        });
      case 'tiktok_draft':
        return Promise.resolve(stored);
      case 'tiktok_upload_draft':
        uploads++;
        progress?.({ payload: { path: FILE, sent: 50, total: 100 } });
        stored = { file: FILE, publish_id: `p${uploads}`, state: 'processing', sent_at: 0 };
        return Promise.resolve(`p${uploads}`);
      case 'tiktok_draft_status': {
        const status = (statuses.shift() ?? { state: 'in_inbox' }) as { state: string };
        if (stored) stored = { ...stored, state: status.state };
        return Promise.resolve(status);
      }
      default:
        return Promise.reject(`unexpected command ${cmd}`);
    }
  }),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((_: string, cb: (e: { payload: unknown }) => void) => {
    progress = cb;
    return Promise.resolve(() => (progress = null));
  }),
}));

describe('TikTokSend', () => {
  beforeEach(() => {
    loggedIn = true;
    statuses = [];
    uploads = 0;
    stored = null;
    i18n.locale = 'en';
  });

  it('is hidden without a TikTok login', async () => {
    loggedIn = false;
    render(TikTokSend, { file: FILE, caption: 'c' });
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('sends, copies the caption and then asks before sending again', async () => {
    const user = userEvent.setup();
    render(TikTokSend, { file: FILE, caption: 'caption #tag' });
    await user.click(await screen.findByRole('button', { name: 'Send to TikTok as draft' }));
    await screen.findByText(/in your TikTok inbox/);
    expect(await navigator.clipboard.readText()).toBe('caption #tag');
    expect(uploads).toBe(1);

    await user.click(screen.getByRole('button', { name: 'Send to TikTok again' }));
    expect(uploads).toBe(1);
    await user.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByRole('button', { name: 'Send again' })).toBeNull();

    await user.click(screen.getByRole('button', { name: 'Send to TikTok again' }));
    await user.click(screen.getByRole('button', { name: 'Send again' }));
    await waitFor(() => expect(uploads).toBe(2));
  });

  it('shows a file sent earlier and updates a draft that was still processing', async () => {
    stored = { file: FILE, publish_id: 'old', state: 'processing', sent_at: 0 };
    render(TikTokSend, { file: FILE, caption: '' });
    await screen.findByText(/in your TikTok inbox/);
    expect(screen.getByRole('button', { name: 'Send to TikTok again' })).toBeTruthy();
    expect(uploads).toBe(0);
  });

  it("shows TikTok's reason when the draft failed", async () => {
    const user = userEvent.setup();
    statuses = [{ state: 'failed', reason: 'duration_check_failed' }];
    render(TikTokSend, { file: FILE, caption: '' });
    await user.click(await screen.findByRole('button', { name: 'Send to TikTok as draft' }));
    await waitFor(() =>
      expect(screen.getByRole('alert').textContent).toContain('duration_check_failed'),
    );
  });
});
