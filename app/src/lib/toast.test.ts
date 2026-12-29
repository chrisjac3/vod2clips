import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { toast, toasts } from './toast.svelte';

const texts = () => toasts.list.map((x) => x.text);

beforeEach(() => void vi.useFakeTimers());
afterEach(() => {
  toasts.clear();
  vi.useRealTimers();
});

describe('toasts', () => {
  it('go away after 4 s, longer texts later', () => {
    toast('Saved.');
    toast('x'.repeat(100));
    vi.advanceTimersByTime(3999);
    expect(texts()).toHaveLength(2);
    vi.advanceTimersByTime(1);
    expect(texts()).toEqual(['x'.repeat(100)]);
    vi.advanceTimersByTime(2000);
    expect(texts()).toEqual([]);
  });

  it('do not repeat a text but keep it longer', () => {
    toast('Saved.');
    vi.advanceTimersByTime(3000);
    toast('Saved.');
    vi.advanceTimersByTime(3000);
    expect(texts()).toEqual(['Saved.']);
    vi.advanceTimersByTime(1000);
    expect(texts()).toEqual([]);
  });

  it('show at most three, the newest', () => {
    for (const text of ['a', 'b', 'c', 'd']) toast(text);
    expect(texts()).toEqual(['b', 'c', 'd']);
  });

  it('wait while the pointer is over them', () => {
    toast('Saved.');
    toasts.hold();
    toast('Copied');
    vi.advanceTimersByTime(60_000);
    expect(texts()).toEqual(['Saved.', 'Copied']);
    toasts.release();
    vi.advanceTimersByTime(4000);
    expect(texts()).toEqual([]);
  });
});
