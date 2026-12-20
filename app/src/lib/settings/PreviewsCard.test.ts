import { render, screen } from '@testing-library/svelte';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { i18n } from '../i18n/index.svelte';
import PreviewsCard from './PreviewsCard.svelte';

let usage = 0;
const calls: string[] = [];

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string) => {
    calls.push(cmd);
    switch (cmd) {
      case 'previews_usage':
        return Promise.resolve(usage);
      case 'previews_delete': {
        const freed = usage;
        usage = 0;
        return Promise.resolve(freed);
      }
      default:
        return Promise.reject(`unexpected command ${cmd}`);
    }
  }),
}));

describe('PreviewsCard', () => {
  beforeEach(() => {
    calls.length = 0;
    i18n.locale = 'en';
  });

  it('shows the disk usage and deletes the previews', async () => {
    usage = 3 * 1024 ** 2;
    render(PreviewsCard);
    expect(await screen.findByText('Editor previews: 3 MB')).toBeTruthy();
    await userEvent.click(screen.getByRole('button', { name: 'Delete previews' }));
    expect(calls).toContain('previews_delete');
    expect((await screen.findByRole('status')).textContent).toContain('3 MB freed');
    expect(screen.getByText('Editor previews: 0 B')).toBeTruthy();
    expect(
      (screen.getByRole('button', { name: 'Delete previews' }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it('has nothing to delete without previews', async () => {
    usage = 0;
    render(PreviewsCard);
    const button = await screen.findByRole('button', { name: 'Delete previews' });
    expect((button as HTMLButtonElement).disabled).toBe(true);
  });
});
