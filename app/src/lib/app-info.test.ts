import { describe, expect, it } from 'vitest';

import { appTitle } from './app-info';

describe('appTitle', () => {
  it('returns the plain name without a version', () => {
    expect(appTitle()).toBe('VOD2Clips');
  });

  it('appends the version', () => {
    expect(appTitle('0.1.0')).toBe('VOD2Clips 0.1.0');
  });
});
