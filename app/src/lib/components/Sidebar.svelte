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

  import SwapText from './SwapText.svelte';
  import { i18n, LOCALES, t, type Locale } from '../i18n/index.svelte';
  import { nav, type View } from '../nav.svelte';
  import { APP_NAME } from '../app-info';
  import { waiting } from '../review/waiting.svelte';
  import CoffeeButton from './CoffeeButton.svelte';
  import UpdateButton from './UpdateButton.svelte';
  import WhatsNewButton from './WhatsNewButton.svelte';

  const items: { view: View; icon: typeof Settings }[] = [
    { view: 'dashboard', icon: LayoutDashboard },
    { view: 'vods', icon: ListVideo },
    { view: 'review', icon: ClipboardCheck },
    { view: 'clips', icon: Clapperboard },
    { view: 'assets', icon: FolderOpen },
    { view: 'references', icon: Sparkles },
    { view: 'settings', icon: Settings },
    { view: 'logs', icon: ScrollText },
  ];

  function onLocaleChange(event: Event) {
    i18n.locale = (event.currentTarget as HTMLSelectElement).value as Locale;
  }
</script>

<aside class="border-line bg-surface flex w-52 shrink-0 flex-col border-r">
  <div class="text-fg flex items-center gap-2 px-4 py-4 font-semibold">
    <Clapperboard aria-hidden="true" size={20} class="text-accent-text" />
    {APP_NAME}
  </div>
  <nav aria-label={t('nav.label')} class="flex-1 px-2">
    <ul class="flex flex-col gap-1">
      {#each items as item (item.view)}
        {const active = $derived(nav.view === item.view)}
        <li>
          <button
            type="button"
            aria-current={active ? 'page' : undefined}
            onclick={() => nav.go(item.view)}
            class={[
              'hit-above-1 flex w-full items-center gap-3 rounded-lg px-3 py-2 text-left text-sm transition-colors',
              active
                ? 'bg-surface-2 text-fg shadow-[inset_3px_0_0_var(--color-accent)]'
                : 'text-fg-muted hover:bg-hover hover:text-fg',
            ]}
          >
            <item.icon aria-hidden="true" size={18} />
            {t(`nav.${item.view}`)}
            {#if item.view === 'review' && waiting.total > 0}
              <span
                class="bg-accent text-accent-fg ml-auto rounded-full px-1.5 text-xs tabular-nums"
                aria-label={t('nav.review_waiting', { n: waiting.total })}
              >
                <SwapText digits text={String(waiting.total)} />
              </span>
            {/if}
          </button>
        </li>
      {/each}
    </ul>
  </nav>
  <div class="flex flex-col gap-2 px-4 pt-4">
    <WhatsNewButton />
    <UpdateButton />
    <CoffeeButton />
  </div>
  <label class="text-fg-muted flex flex-col gap-1 px-4 py-4 text-xs">
    {t('lang.label')}
    <select
      value={i18n.locale}
      onchange={onLocaleChange}
      class="border-line bg-surface-2 text-fg rounded-md border px-2 py-1 text-sm"
    >
      {#each LOCALES as locale (locale)}
        <option value={locale}>{locale === 'de' ? 'Deutsch' : 'English'}</option>
      {/each}
    </select>
  </label>
</aside>
