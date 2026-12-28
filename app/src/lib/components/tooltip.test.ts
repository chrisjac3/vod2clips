import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { tooltip } from './tooltip';

const detach: (() => void)[] = [];
function button(text: string, label = 'x') {
  const node = document.createElement('button');
  node.setAttribute('aria-label', label);
  document.body.append(node);
  const undo = tooltip(text)(node);
  detach.push(() => {
    undo?.();
    node.remove();
  });
  return node;
}
const over = (node: Element) => node.dispatchEvent(new Event('pointerenter'));
const out = (node: Element) => node.dispatchEvent(new Event('pointerleave'));
const shown = () => document.querySelector('[role=tooltip]')?.textContent;

beforeEach(() => {
  vi.useFakeTimers();
  vi.advanceTimersByTime(10_000); // long after the last test's tooltip
});
afterEach(() => {
  detach.splice(0).forEach((undo) => undo());
  vi.useRealTimers();
});

describe('tooltip', () => {
  it('waits for the first one only', () => {
    const [undo, redo] = [button('Undo'), button('Redo')];
    over(undo);
    vi.advanceTimersByTime(599);
    expect(shown()).toBeUndefined();
    vi.advanceTimersByTime(1);
    expect(shown()).toBe('Undo');

    out(undo);
    expect(shown()).toBeUndefined();
    vi.advanceTimersByTime(200);
    over(redo);
    expect(shown()).toBe('Redo');

    out(redo);
    vi.advanceTimersByTime(300);
    over(undo);
    expect(shown()).toBeUndefined();
  });

  it('does not appear once the pointer has left or pressed', () => {
    const node = button('Undo');
    over(node);
    out(node);
    vi.advanceTimersByTime(1000);
    expect(shown()).toBeUndefined();
    over(node);
    vi.advanceTimersByTime(600);
    node.dispatchEvent(new Event('pointerdown'));
    expect(shown()).toBeUndefined();
  });

  it('closes with Escape without passing the key on', () => {
    const node = button('Undo');
    const onkeydown = vi.fn();
    document.body.addEventListener('keydown', onkeydown);
    const press = () => {
      const e = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
      node.dispatchEvent(e);
      return e.defaultPrevented;
    };
    over(node);
    vi.advanceTimersByTime(600);
    expect(press()).toBe(true);
    expect(shown()).toBeUndefined();
    expect(onkeydown).not.toHaveBeenCalled();
    expect(press()).toBe(false);
    expect(onkeydown).toHaveBeenCalledOnce();
    document.body.removeEventListener('keydown', onkeydown);
  });

  it('leaves Escape alone while typing somewhere else', () => {
    over(button('Undo'));
    const type = (key: string) =>
      document.body.dispatchEvent(
        new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }),
      );
    type('a');
    vi.advanceTimersByTime(1000);
    expect(shown()).toBeUndefined();
    expect(type('Escape')).toBe(true); // not prevented
  });

  it('goes away with its element', () => {
    over(button('Undo'));
    vi.advanceTimersByTime(600);
    expect(shown()).toBe('Undo');
    detach.splice(0).forEach((undo) => undo());
    expect(shown()).toBeUndefined();
  });

  it('describes the element unless it only repeats its name', () => {
    expect(button('Undo (Ctrl+Z)', 'Undo')).toHaveAttribute('aria-description', 'Undo (Ctrl+Z)');
    expect(button('Undo', 'Undo')).not.toHaveAttribute('aria-description');
  });
});
