import { describe, expect, it } from 'vitest';

import { compareVersions, pending } from './versions';

const entry = (version: string) => ({ version, de: [], en: [] });
const versions = (seen: string | null, current: string) =>
  pending(['0.1.0-beta.6', '0.1.0-beta.10', '0.1.0', '0.2.0'].map(entry), current, seen).map(
    (e) => e.version,
  );

describe('compareVersions', () => {
  it('orders numbers, pre-releases and releases', () => {
    const sorted = ['0.2.0', '0.1.0', '0.1.0-beta.10', '0.1.0-beta.6', '0.10.0'].sort(
      compareVersions,
    );
    expect(sorted).toEqual(['0.1.0-beta.6', '0.1.0-beta.10', '0.1.0', '0.2.0', '0.10.0']);
    expect(compareVersions('0.1.0-beta.6', '0.1.0-beta.6')).toBe(0);
  });
});

describe('pending', () => {
  it('has nothing once the current version was seen', () => {
    expect(versions('0.1.0', '0.1.0')).toEqual([]);
  });

  it('collects every version since the last one seen, newest first', () => {
    expect(versions('0.1.0-beta.5', '0.1.0')).toEqual(['0.1.0', '0.1.0-beta.10', '0.1.0-beta.6']);
  });

  it('leaves out versions newer than the app', () => {
    expect(versions('0.1.0-beta.6', '0.1.0-beta.10')).toEqual(['0.1.0-beta.10']);
  });

  it('shows only the current version when the last one seen is unknown', () => {
    expect(versions(null, '0.1.0')).toEqual(['0.1.0']);
    expect(versions(null, '0.1.0-beta.7')).toEqual([]);
  });
});
