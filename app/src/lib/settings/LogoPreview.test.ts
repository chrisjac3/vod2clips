import { fireEvent, render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import LogoPreview from './LogoPreview.svelte';

const info = { w: 400, h: 200, line: 0, top: 0, bottom: 199 };

function show(settings = {}) {
  const onchange = vi.fn();
  render(LogoPreview, {
    src: 'logo.png',
    info,
    settings,
    splitHeight: 620,
    label: 'Logo preview',
    moveLabel: 'Logo',
    sizeLabel: 'Logo width',
    onchange,
  });
  return onchange;
}

describe('logo preview (#221)', () => {
  it('moves and resizes the logo with the keyboard', async () => {
    const user = userEvent.setup();
    const onchange = show();
    screen.getByRole('application', { name: 'Logo' }).focus();
    // Unplaced: centred, its middle row (99 of 200) on the seam, so its centre is at 621
    await user.keyboard('{ArrowRight}');
    expect(onchange).toHaveBeenLastCalledWith({ x: 550, y: 621, width: 400 });
    await user.keyboard('{Shift>}{ArrowUp}{/Shift}');
    expect(onchange).toHaveBeenLastCalledWith({ x: 540, y: 571, width: 400 });
    await user.keyboard('+');
    expect(onchange).toHaveBeenLastCalledWith({ x: 540, y: 621, width: 440 });
    expect(screen.getByRole('slider', { name: 'Logo width' })).toHaveAttribute(
      'aria-valuenow',
      '400',
    );
  });

  it('snaps to the seam while it is dragged', async () => {
    const onchange = show({ x: 300, y: 300, width: 400 });
    const logo = screen.getByRole('application', { name: 'Logo' });
    // The preview is 270 px wide: a quarter of the frame. jsdom puts the frame at 0, 0.
    await fireEvent.pointerDown(logo, { clientX: 75, clientY: 75, pointerId: 1 });
    await fireEvent.pointerMove(logo, { clientX: 136, clientY: 153, pointerId: 1 });
    expect(onchange).toHaveBeenLastCalledWith({ x: 540, y: 620, width: 400 });
    expect(screen.getByTestId('guide-y')).toBeInTheDocument();
    await fireEvent.pointerUp(logo, { pointerId: 1 });
    expect(screen.queryByTestId('guide-y')).not.toBeInTheDocument();
  });
});
