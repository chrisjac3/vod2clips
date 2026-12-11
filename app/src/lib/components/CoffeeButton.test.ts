import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';

import CoffeeButton from './CoffeeButton.svelte';

const invoke = vi.hoisted(() =>
  vi.fn((cmd: string) => Promise.resolve(cmd === 'open_support_page' ? null : undefined)),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

describe('CoffeeButton', () => {
  it('asks the backend to open the support page and passes no URL', async () => {
    render(CoffeeButton);
    await fireEvent.click(screen.getByRole('button', { name: /buy me a coffee/i }));
    expect(invoke).toHaveBeenCalledWith('open_support_page');
  });
});
