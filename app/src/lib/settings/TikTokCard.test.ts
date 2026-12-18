import { render, screen, waitFor } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { i18n } from '../i18n/index.svelte';
import TikTokCard from './TikTokCard.svelte';

const calls: { cmd: string; args?: Record<string, unknown> | undefined }[] = [];
let status: { client_key: string | null; user: { open_id: string; display_name: string } | null };
let fail: Record<string, string> = {};

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: Record<string, unknown>) => {
    calls.push({ cmd, args });
    if (fail[cmd]) return Promise.reject(fail[cmd]);
    switch (cmd) {
      case 'tiktok_status':
        return Promise.resolve(status);
      case 'tiktok_set_app':
        status = { client_key: String(args?.['clientKey']), user: null };
        return Promise.resolve(null);
      case 'tiktok_login':
        status = { ...status, user: { open_id: 'o1', display_name: 'Example' } };
        return Promise.resolve(status.user);
      case 'tiktok_logout':
        status = { ...status, user: null };
        return Promise.resolve(null);
      case 'tiktok_remove_app':
        status = { client_key: null, user: null };
        return Promise.resolve(null);
      default:
        return Promise.reject(`unexpected command ${cmd}`);
    }
  }),
}));

describe('TikTokCard', () => {
  beforeEach(() => {
    calls.length = 0;
    fail = {};
    status = { client_key: null, user: null };
    i18n.locale = 'en';
  });

  it('asks for the app keys with a guide and sends the secret only to the backend', async () => {
    const user = userEvent.setup();
    render(TikTokCard);
    const save = await screen.findByRole('button', { name: 'Save app' });
    expect(screen.getByText(/http:\/\/127\.0\.0\.1:\*\/callback\//)).toBeTruthy();
    expect((save as HTMLButtonElement).disabled).toBe(true);

    await user.type(screen.getByLabelText('Client key'), ' key-1 ');
    const secret = screen.getByLabelText('Client secret') as HTMLInputElement;
    expect(secret.type).toBe('password');
    await user.type(secret, 'secret-1');
    await user.click(save);

    await screen.findByText('TikTok app: key-1');
    expect(calls).toContainEqual({
      cmd: 'tiktok_set_app',
      args: { clientKey: 'key-1', clientSecret: 'secret-1' },
    });
    expect(screen.getByText('Not logged in')).toBeTruthy();
    expect(screen.queryByDisplayValue('secret-1')).toBeNull();
  });

  it('logs in, logs out and removes the app', async () => {
    const user = userEvent.setup();
    status = { client_key: 'key-1', user: null };
    render(TikTokCard);
    await user.click(await screen.findByRole('button', { name: 'Log in with TikTok' }));
    await screen.findByText('Logged in as Example');

    await user.click(screen.getByRole('button', { name: 'Log out' }));
    await screen.findByText('Not logged in');

    await user.click(screen.getByRole('button', { name: 'Remove app' }));
    await screen.findByRole('button', { name: 'Save app' });
    expect(calls.map((c) => c.cmd)).toEqual([
      'tiktok_status',
      'tiktok_login',
      'tiktok_status',
      'tiktok_logout',
      'tiktok_status',
      'tiktok_remove_app',
      'tiktok_status',
    ]);
  });

  it('shows why a login failed', async () => {
    const user = userEvent.setup();
    status = { client_key: 'key-1', user: null };
    fail = { tiktok_login: 'the TikTok login was declined' };
    render(TikTokCard);
    await user.click(await screen.findByRole('button', { name: 'Log in with TikTok' }));
    await waitFor(() =>
      expect(screen.getByRole('alert').textContent).toBe('the TikTok login was declined'),
    );
  });
});
