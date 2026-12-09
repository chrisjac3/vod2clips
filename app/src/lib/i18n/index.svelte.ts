import { de, en, type MessageKey, type Messages } from './messages';

export type Locale = 'de' | 'en';
export const LOCALES: readonly Locale[] = ['de', 'en'];

// Until the settings file exists (#13), the choice is kept in the WebView's local storage.
const STORAGE_KEY = 'vod2clips.locale';
const catalogs: Record<Locale, Messages> = { de, en };

function isLocale(value: unknown): value is Locale {
  return value === 'de' || value === 'en';
}

/** First supported language from the OS/WebView list (e.g. `de-AT` → `de`), English otherwise. */
export function detectLocale(languages: readonly string[]): Locale {
  for (const lang of languages) {
    const base = lang.toLowerCase().split('-')[0];
    if (isLocale(base)) return base;
  }
  return 'en';
}

function initialLocale(): Locale {
  const saved = globalThis.localStorage?.getItem(STORAGE_KEY);
  if (isLocale(saved)) return saved;
  return detectLocale(navigator.languages.length ? navigator.languages : [navigator.language]);
}

let current = $state<Locale>(initialLocale());

export const i18n = {
  get locale(): Locale {
    return current;
  },
  set locale(value: Locale) {
    current = value;
    globalThis.localStorage?.setItem(STORAGE_KEY, value);
    document.documentElement.lang = value;
  },
};

export function t(key: MessageKey, vars: Record<string, string | number> = {}): string {
  return catalogs[current][key].replace(/\{(\w+)\}/g, (match, name: string) =>
    name in vars ? String(vars[name]) : match,
  );
}
