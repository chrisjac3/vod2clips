import { afterEach, describe, expect, it } from 'vitest';

import { detectLocale, i18n, t } from './index.svelte';
import { de, en } from './messages';

describe('i18n', () => {
  afterEach(() => {
    i18n.locale = 'en';
    localStorage.clear();
  });

  it('follows the first supported OS language', () => {
    expect(detectLocale(['de-AT', 'en-US'])).toBe('de');
    expect(detectLocale(['fr-FR', 'de-DE'])).toBe('de');
    expect(detectLocale(['EN-gb'])).toBe('en');
    expect(detectLocale(['fr-FR'])).toBe('en');
    expect(detectLocale([])).toBe('en');
  });

  it('has the same keys and no empty strings in both languages', () => {
    expect(Object.keys(de).sort()).toEqual(Object.keys(en).sort());
    for (const text of [...Object.values(de), ...Object.values(en)])
      expect(text.trim()).not.toBe('');
  });

  it('switches language, remembers it and sets the document language', () => {
    i18n.locale = 'de';
    expect(t('nav.settings')).toBe('Einstellungen');
    expect(localStorage.getItem('vod2clips.locale')).toBe('de');
    expect(document.documentElement.lang).toBe('de');
    i18n.locale = 'en';
    expect(t('nav.settings')).toBe('Settings');
  });

  it('fills placeholders and leaves unknown ones visible', () => {
    expect(t('status.progress', { pct: 42 })).toBe('42 %');
    expect(t('status.progress')).toBe('{pct} %');
  });
});
