import { render, screen } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { i18n } from '../i18n/index.svelte';
import YouTubeCard from './YouTubeCard.svelte';

const calls: { cmd: string; args?: Record<string, unknown> | undefined }[] = [];
let status: { client_id: string | null; channel: { id: string; title: string } | null };
let fail: Record<string, string> = {};

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: Record<string, unknown>) => {
    calls.push({ cmd, args });
    if (fail[cmd]) return Promise.reject(fail[cmd]);
    switch (cmd) {
      case 'youtube_status':
        return Promise.resolve(status);
      case 'youtube_set_app':
        status = { client_id: String(args?.['clientId']), channel: null };
        break;
      case 'youtube_login':
        status = { ...status, channel: { id: 'UC1', title: 'Example' } };
        break;
      case 'youtube_logout':
        status = { ...status, channel: null };
        break;
      case 'youtube_remove_app':
        status = { client_id: null, channel: null };
        break;
    }
    return Promise.resolve(null);
  }),
}));

const button = (name: string) => screen.findByRole('button', { name });

describe('YouTubeCard', () => {
  beforeEach(() => {
    calls.length = 0;
    fail = {};
    status = { client_id: null, channel: null };
    i18n.locale = 'en';
  });

  it('takes the project, logs in, logs out and forgets the project', async () => {
    const user = userEvent.setup();
    render(YouTubeCard);
    expect(await button('Save project')).toBeDisabled();
    await user.type(screen.getByLabelText('Client ID'), ' id-1 ');
    const secret = screen.getByLabelText('Client secret') as HTMLInputElement;
    expect(secret.type).toBe('password');
    await user.type(secret, 'secret-1');
    await user.click(await button('Save project'));
    expect(calls).toContainEqual({
      cmd: 'youtube_set_app',
      args: { clientId: 'id-1', clientSecret: 'secret-1' },
    });
    await user.click(await button('Log in with Google'));
    await screen.findByText('Connected to the channel Example');
    await user.click(await button('Log out'));
    await screen.findByText('Not logged in');
    await user.click(await button('Remove project'));
    expect(await screen.findByLabelText('Client secret')).toHaveValue('');
  });

  it('shows why a login failed and links the terms', async () => {
    status = { client_id: 'id-1', channel: null };
    fail = { youtube_login: 'the YouTube login was declined' };
    const user = userEvent.setup();
    render(YouTubeCard);
    await user.click(await button('Log in with Google'));
    expect(await screen.findByRole('alert')).toHaveTextContent('the YouTube login was declined');
    await user.click(await button('YouTube Terms of Service'));
    expect(calls.at(-1)).toEqual({ cmd: 'youtube_open', args: { page: { page: 'terms' } } });
  });
});
