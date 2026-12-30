import { render, screen } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { i18n } from '../i18n/index.svelte';
import YouTubeSend from './YouTubeSend.svelte';

const FILE = 'C:/out/clip.mp4';
const calls: { cmd: string; args?: Record<string, unknown> | undefined }[] = [];
let channel: { id: string; title: string } | null;
let stored: Record<string, unknown> | null;
let fail = '';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: Record<string, unknown>) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case 'youtube_status':
        return Promise.resolve({ client_id: 'c', channel });
      case 'youtube_uploaded':
        return Promise.resolve(stored);
      case 'youtube_upload': {
        if (fail) return Promise.reject(fail);
        const { privacy } = args?.['info'] as { privacy: string };
        stored = { file: FILE, video_id: 'v1', privacy, sent_at: 0 };
        return Promise.resolve(stored);
      }
      case 'youtube_open':
        return Promise.resolve(null);
      default:
        return Promise.reject(`unexpected command ${cmd}`);
    }
  }),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

const props = { file: FILE, title: 'My clip', caption: 'text #tag' };
const button = (name: string) => screen.findByRole('button', { name });
const uploads = () => calls.filter((c) => c.cmd === 'youtube_upload');

describe('YouTubeSend', () => {
  beforeEach(() => {
    calls.length = 0;
    channel = { id: 'UC1', title: 'Example' };
    stored = null;
    fail = '';
    i18n.locale = 'en';
  });

  it('is hidden without a YouTube login', async () => {
    channel = null;
    render(YouTubeSend, props);
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('uploads only after the form, privately unless the user says otherwise', async () => {
    const user = userEvent.setup();
    render(YouTubeSend, props);
    await user.click(await button('Upload to YouTube'));
    expect(screen.getByLabelText('Title')).toHaveValue('My clip');
    expect(screen.getByLabelText('Visibility')).toHaveValue('private');
    expect(uploads()).toHaveLength(0);

    await user.click(await button('Upload now'));
    expect(await screen.findByText(/Uploaded to YouTube on .*\(Private\)/)).toBeTruthy();
    expect(uploads()[0]?.args).toEqual({
      path: FILE,
      info: {
        title: 'My clip',
        description: 'text #tag',
        privacy: 'private',
        made_for_kids: false,
      },
    });
    await user.click(await button('Open video'));
    expect(calls.at(-1)).toEqual({
      cmd: 'youtube_open',
      args: { page: { page: 'video', id: 'v1' } },
    });
  });

  it('says so when the clip is already on YouTube', async () => {
    stored = { file: FILE, video_id: 'v0', privacy: 'public', sent_at: 0 };
    const user = userEvent.setup();
    render(YouTubeSend, props);
    await user.click(await button('Upload to YouTube again'));
    expect(screen.getByText(/makes a second video/)).toBeTruthy();
  });

  it('names what YouTube would refuse and does not change the text', async () => {
    const user = userEvent.setup();
    render(YouTubeSend, props);
    await user.click(await button('Upload to YouTube'));
    const title = screen.getByLabelText('Title');
    await user.clear(title);
    expect(screen.getByText('The video needs a title.')).toBeTruthy();
    expect(await button('Upload now')).toBeDisabled();
    await user.type(title, 'a <3 b');
    expect(screen.getByText(/does not allow < and >/)).toBeTruthy();
    expect(title).toHaveValue('a <3 b');
    expect(uploads()).toHaveLength(0);
  });

  it('keeps the form with the text after an error', async () => {
    fail = 'the upload limit is used up';
    const user = userEvent.setup();
    render(YouTubeSend, props);
    await user.click(await button('Upload to YouTube'));
    await user.type(screen.getByLabelText('Title'), '!');
    await user.click(await button('Upload now'));
    expect(await screen.findByRole('alert')).toHaveTextContent('the upload limit is used up');
    expect(screen.getByLabelText('Title')).toHaveValue('My clip!');
  });
});
