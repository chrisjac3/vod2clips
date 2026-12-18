import { render, screen, waitFor } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { i18n } from '../i18n/index.svelte';
import TikTokSend from './TikTokSend.svelte';

let loggedIn = true;
let statuses: unknown[] = [];
let uploads = 0;
let progress: ((e: { payload: unknown }) => void) | null = null;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string) => {
    switch (cmd) {
      case 'tiktok_status':
        return Promise.resolve({
          client_key: 'k',
          user: loggedIn ? { open_id: 'o', display_name: 'Example' } : null,
        });
      case 'tiktok_upload_draft':
        uploads++;
        progress?.({ payload: { path: 'C:/out/clip.mp4', sent: 50, total: 100 } });
        return Promise.resolve('p1');
      case 'tiktok_draft_status':
        return Promise.resolve(statuses.shift() ?? { state: 'in_inbox' });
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
    i18n.locale = 'en';
  });

  it('is hidden without a TikTok login', async () => {
    loggedIn = false;
    render(TikTokSend, { file: 'C:/out/clip.mp4', caption: 'c' });
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('sends once, copies the caption and reports the inbox', async () => {
    const user = userEvent.setup();
    render(TikTokSend, { file: 'C:/out/clip.mp4', caption: 'caption #tag' });
    await user.click(await screen.findByRole('button', { name: 'Send to TikTok as draft' }));
    await screen.findByText(/In your TikTok inbox/);
    expect(await navigator.clipboard.readText()).toBe('caption #tag');
    const sent = screen.getByRole('button', { name: 'Sent to TikTok' }) as HTMLButtonElement;
    expect(sent.disabled).toBe(true);
    expect(uploads).toBe(1);
  });

  it("shows TikTok's reason when the draft failed", async () => {
    const user = userEvent.setup();
    statuses = [{ state: 'failed', reason: 'duration_check_failed' }];
    render(TikTokSend, { file: 'C:/out/clip.mp4', caption: '' });
    await user.click(await screen.findByRole('button', { name: 'Send to TikTok as draft' }));
    await waitFor(() =>
      expect(screen.getByRole('alert').textContent).toContain('duration_check_failed'),
    );
  });
});
