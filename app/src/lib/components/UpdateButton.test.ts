import { fireEvent, render, screen } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { queue } from '../vods/queue.svelte';
import UpdateButton from './UpdateButton.svelte';

const invoke = vi.hoisted(() => vi.fn<(cmd: string) => Promise<unknown>>());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

describe('UpdateButton', () => {
  beforeEach(() => {
    queue.reset();
    invoke.mockReset();
    invoke.mockImplementation((cmd) =>
      cmd === 'update_check' ? Promise.resolve('0.2.0') : Promise.reject('bad signature'),
    );
  });

  it('installs only after a click and shows why it failed', async () => {
    render(UpdateButton);
    const button = await screen.findByRole('button', { name: /0\.2\.0/ });
    expect(invoke).not.toHaveBeenCalledWith('update_install');
    await fireEvent.click(button);
    expect((await screen.findByRole('alert')).textContent).toContain('bad signature');
    expect(button).toHaveProperty('disabled', false);
  });

  it('waits for the running job', async () => {
    queue.jobs = { state: { state: 'running', vod_id: '1', select_only: false }, pending: [] };
    render(UpdateButton);
    const button = await screen.findByRole('button', { name: /0\.2\.0/ });
    expect(button).toHaveProperty('disabled', true);
  });

  it('shows nothing without an update', async () => {
    invoke.mockResolvedValue(null);
    render(UpdateButton);
    await vi.waitFor(() => expect(invoke).toHaveBeenCalledWith('update_check'));
    expect(screen.queryByRole('button')).toBeNull();
  });
});
