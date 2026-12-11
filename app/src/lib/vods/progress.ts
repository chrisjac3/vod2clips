// Time left and speed of the running job, as the dashboard and the job bar show them (#170).
import { i18n, t } from '../i18n/index.svelte';

/** `12 min left`, `1 h 05 min left` or `almost done`. */
export function formatEta(seconds: number): string {
  const m = Math.round(seconds / 60);
  if (m < 1) return t('dashboard.eta_soon');
  return m < 60
    ? t('dashboard.eta_min', { m })
    : t('dashboard.eta_h', { h: Math.floor(m / 60), m: String(m % 60).padStart(2, '0') });
}

/** The core reports `MB/s` while downloading and `x` (times real time) while transcribing. */
export function formatSpeed(value: number, unit: string | null | undefined): string {
  const n = value.toLocaleString(i18n.locale, { maximumFractionDigits: 1 });
  return unit === 'x' ? `${n}×` : `${n} ${unit ?? ''}`.trim();
}
