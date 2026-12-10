// The tray icon (#29): its texts follow the UI language and its tooltip and actions follow the
// queue. The backend only shows what this sends.
import { onTrayProcess, trayApi, vodsApi, type TrayUpdate } from './api';
import { t } from './i18n/index.svelte';
import { queue } from './vods/queue.svelte';

/** What the tray shows now; reading it inside an effect tracks language and queue. */
export function trayState(): TrayUpdate {
  const s = queue.jobs.state;
  const job = queue.statusJob;
  const tooltip =
    s.state === 'paused'
      ? t('tray.paused')
      : s.state === 'stopping'
        ? t('tray.stopping', { title: job?.title ?? s.vod_id })
        : job
          ? t('tray.running', { title: job.title, pct: Math.round(job.pct) })
          : t('tray.idle');
  return {
    labels: {
      open: t('tray.open'),
      process: t('tray.process'),
      stop: t('tray.stop'),
      quit: t('tray.quit'),
    },
    tooltip,
    canProcess: s.state !== 'paused',
    canStop: s.state === 'running',
  };
}

/** Send the state to the backend; a missing tray is not an error worth showing. */
export function syncTray(update: TrayUpdate): void {
  trayApi.update(update).catch(() => {});
}

let listening: Promise<unknown> | null = null;

/** Handle the tray's "process open VODs" (once). */
export function listenToTray(): Promise<unknown> {
  listening ??= onTrayProcess(() => {
    void vodsApi
      .list()
      .then((list) => queue.processOpen(list.vods))
      .catch(() => {});
  });
  return listening;
}
