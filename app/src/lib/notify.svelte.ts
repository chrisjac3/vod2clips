// Desktop notifications (#29): a VOD that is done or failed while the window is in the
// background. A click on one brings the window back and opens the matching view.
import { notifyApi, onNavigate, type VodChange } from './api';
import { t } from './i18n/index.svelte';
import { nav, VIEWS, type View } from './nav.svelte';
import { failureText } from './vods/failure';
import { queue } from './vods/queue.svelte';

/** The notification for a status change, or `null` when it needs none. */
export function notificationFor(
  change: VodChange,
): { title: string; body: string; view: View } | null {
  const title = queue.titles[change.vod_id] || change.vod_id;
  if (change.status === 'done') {
    return { title: t('notify.done.title'), body: t('notify.done.body', { title }), view: 'clips' };
  }
  if (change.status === 'review') {
    return {
      title: t('notify.review.title'),
      body: t('notify.review.body', { title }),
      view: 'review',
    };
  }
  if (change.status === 'error') {
    const error = change.error ? failureText(change.error) : t('notify.error.unknown');
    return {
      title: t('notify.error.title'),
      body: t('notify.error.body', { title, error }),
      view: 'vods',
    };
  }
  return null;
}

function isView(value: string): value is View {
  return (VIEWS as readonly string[]).includes(value);
}

let started = false;

/** Notify about finished VODs and follow clicks (once). */
export function listenForNotifications(): void {
  if (started) return;
  started = true;
  queue.onChanges((changes) => {
    // In front of the user the VODs view already shows it.
    if (document.hasFocus()) return;
    for (const change of changes) {
      const n = notificationFor(change);
      if (n) notifyApi.show(n.title, n.body, n.view).catch(() => {});
    }
  });
  void onNavigate((view) => {
    if (isView(view)) nav.go(view);
  });
}

/** Reset for tests. */
export function resetNotifications(): void {
  started = false;
}
