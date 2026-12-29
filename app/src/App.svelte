<script lang="ts">
  import {
    ClipboardCheck,
    Clapperboard,
    FolderOpen,
    LayoutDashboard,
    ListVideo,
    ScrollText,
    Settings,
    Sparkles,
  } from '@lucide/svelte';

  import AssetsView from './lib/assets/AssetsView.svelte';
  import ClipsView from './lib/clips/ClipsView.svelte';
  import Loading from './lib/components/Loading.svelte';
  import EmptyState from './lib/components/EmptyState.svelte';
  import DashboardView from './lib/dashboard/DashboardView.svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import SettingsView from './lib/settings/SettingsView.svelte';
  import StatusBar from './lib/components/StatusBar.svelte';
  import Toasts from './lib/components/Toasts.svelte';
  import { t } from './lib/i18n/index.svelte';
  import type { MessageKey } from './lib/i18n/messages';
  import LogsView from './lib/logs/LogsView.svelte';
  import ReferencesView from './lib/references/ReferencesView.svelte';
  import ReviewTab from './lib/review/ReviewTab.svelte';
  import { waiting } from './lib/review/waiting.svelte';
  import { nav, type View } from './lib/nav.svelte';
  import { listenForNotifications } from './lib/notify.svelte';
  import { listenToTray, syncTray, trayState } from './lib/tray.svelte';
  import { queue } from './lib/vods/queue.svelte';
  import VodsView from './lib/vods/VodsView.svelte';
  import { skipOnFreshInstall } from './lib/whats-new/versions';
  import Wizard from './lib/wizard/Wizard.svelte';
  import { wizard } from './lib/wizard/state.svelte';

  // Empty states until the views get content; each names the next step.
  const views: Record<View, { icon: typeof Settings; next?: View }> = {
    dashboard: { icon: LayoutDashboard, next: 'settings' },
    vods: { icon: ListVideo, next: 'settings' },
    review: { icon: ClipboardCheck },
    clips: { icon: Clapperboard, next: 'vods' },
    assets: { icon: FolderOpen },
    references: { icon: Sparkles },
    settings: { icon: Settings },
    logs: { icon: ScrollText, next: 'dashboard' },
  };

  void wizard.check().then(() => skipOnFreshInstall(wizard.finished));

  // Queue events also reach the status bar when the VODs view is not open.
  $effect(() => {
    if (!wizard.finished) return;
    void queue.start();
    waiting.start();
  });

  // The tray follows the language and the queue; its actions and the notifications need a
  // finished setup.
  $effect(() => {
    if (!wizard.finished) return;
    void listenToTray();
    listenForNotifications();
    syncTray(trayState());
  });

  const current = $derived(views[nav.view]);
  const next = $derived(current.next);
  const action = $derived(
    next
      ? { label: t(`view.${nav.view}.action` as MessageKey), run: () => nav.go(next) }
      : nav.view === 'settings'
        ? { label: t('view.settings.wizard'), run: () => wizard.restart() }
        : undefined,
  );
</script>

<Toasts />
{#if !wizard.checked}
  <div class="p-8"><Loading /></div>
{:else if !wizard.finished}
  <Wizard />
{:else}
  <a
    href="#main"
    class="bg-accent text-accent-fg sr-only rounded-lg px-3 py-2 focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-50"
  >
    {t('app.skip')}
  </a>
  <div class="flex h-full">
    <Sidebar />
    <div class="flex min-w-0 flex-1 flex-col">
      <StatusBar job={queue.statusJob} />
      <!-- The logs fill the rest of the page and scroll in their own box -->
      <main
        id="main"
        tabindex="-1"
        class="flex-1 overflow-auto p-8 outline-none {nav.view === 'logs' ? 'flex flex-col' : ''}"
      >
        <h1 class="text-fg mb-6 text-xl font-semibold">{t(`nav.${nav.view}`)}</h1>
        {#if nav.view === 'dashboard'}
          <DashboardView />
        {:else if nav.view === 'vods'}
          <VodsView />
        {:else if nav.view === 'review'}
          <ReviewTab />
        {:else if nav.view === 'logs'}
          <LogsView />
        {:else if nav.view === 'assets'}
          <AssetsView />
        {:else if nav.view === 'references'}
          <ReferencesView />
        {:else if nav.view === 'settings'}
          <SettingsView />
        {:else if nav.view === 'clips'}
          <ClipsView />
        {:else}
          <EmptyState
            icon={current.icon}
            title={t(`view.${nav.view}.empty`)}
            body={t(`view.${nav.view}.body`)}
            {action}
          />
        {/if}
      </main>
    </div>
  </div>
{/if}
