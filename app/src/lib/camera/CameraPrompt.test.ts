import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import CameraPrompt from './CameraPrompt.svelte';

let pipeline: Record<string, unknown>;
let exists: boolean;
const saved: unknown[] = [];

const result = () => ({
  config: { schema_version: 1, app: {}, pipeline: structuredClone(pipeline) },
  problems: [],
  exists,
  path: 'C:/settings.json',
  output_dir: null,
});

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: { config: { pipeline: Record<string, unknown> } }) => {
    if (cmd === 'settings_save' && args) {
      pipeline = args.config.pipeline;
      saved.push(pipeline['camera']);
    }
    return Promise.resolve(result());
  }),
}));

beforeEach(() => {
  pipeline = { channel: 'x', camera: { source: '', corner: '' } };
  exists = true;
  saved.length = 0;
});

describe('CameraPrompt', () => {
  it('asks an existing install once and saves facecam with its corner', async () => {
    const user = userEvent.setup();
    render(CameraPrompt);
    expect(await screen.findByRole('heading', { name: 'How do you stream?' })).toBeVisible();
    // The card's heading asks the question; the group label is only for screen readers (#146).
    expect(screen.getAllByText('How do you stream?')).toHaveLength(2);
    expect(screen.getByText('How do you stream?', { selector: 'legend' })).toHaveClass('sr-only');
    const save = screen.getByRole('button', { name: 'Save' });
    await user.click(screen.getByRole('radio', { name: 'With a facecam' }));
    expect(save).toBeDisabled(); // the corner is still missing
    await user.click(screen.getByRole('radio', { name: 'Bottom left' }));
    await user.click(save);
    expect(saved).toEqual([{ source: 'facecam', corner: 'bottom_left' }]);
    expect(screen.queryByRole('heading', { name: 'How do you stream?' })).not.toBeInTheDocument();
  });

  it('stays hidden once answered or before the first setup', async () => {
    pipeline = { channel: 'x', camera: { source: 'none', corner: '' } };
    const { unmount } = render(CameraPrompt);
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.queryByRole('heading')).not.toBeInTheDocument();
    unmount();
    pipeline = { channel: 'x' };
    exists = false;
    render(CameraPrompt);
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.queryByRole('heading')).not.toBeInTheDocument();
  });
});
