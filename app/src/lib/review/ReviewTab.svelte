<script lang="ts">
  // The review tab (#169): every VOD whose clips wait for a decision, and the review of one of
  // them (preview, render or discard per clip). It replaces the review inside the VODs view.
  import { ClipboardCheck } from '@lucide/svelte';
  import { onMount } from 'svelte';

  import { vodsApi, type Vod } from '../api';
  import EmptyState from '../components/EmptyState.svelte';
  import { i18n, t } from '../i18n/index.svelte';
  import { nav } from '../nav.svelte';
  import ReviewView from '../vods/ReviewView.svelte';
  import { waiting } from './waiting.svelte';

  let open = $state<Vod | null>(null);
  let notice = $state('');

  const dateFormat = $derived(new Intl.DateTimeFormat(i18n.locale, { dateStyle: 'medium' }));

  onMount(() => {
    void waiting.refresh();
  });

  // A VOD asked for from elsewhere (VOD list, notification, gallery): it may also be finished.
  $effect(() => {
    if (!nav.review) return;
    const id = nav.takeReview();
    const known = waiting.vods.find((v) => v.id === id);
    if (known) {
      open = known;
      return;
    }
    void vodsApi
      .list()
      .then((list) => (open = list.vods.find((v) => v.id === id) ?? null))
      .catch(() => (open = null));
  });

  function close(message?: string) {
    open = null;
    notice = message ?? '';
    void waiting.refresh();
  }
</script>

{#if open}
  {#key open.id}
    <ReviewView vod={open} onclose={close} />
  {/key}
{:else}
  <div class="flex flex-col gap-4">
    {#if notice}
      <p role="status" class="text-fg-muted text-sm">{notice}</p>
    {/if}
    {#if waiting.loaded && waiting.vods.length === 0}
      <EmptyState
        icon={ClipboardCheck}
        title={t('review.tab.empty')}
        body={t('review.tab.empty_body')}
        action={{ label: t('view.clips.action'), run: () => nav.go('vods') }}
      />
    {:else}
      <p class="text-fg-muted text-sm">{t('review.tab.help')}</p>
      <ul class="flex flex-col gap-2" aria-label={t('review.tab.list')}>
        {#each waiting.vods as vod (vod.id)}
          <li class="bg-surface-2 flex flex-wrap items-center gap-3 rounded-lg p-4">
            <div class="min-w-0 flex-1">
              <p class="text-fg truncate text-sm font-medium">{vod.title || vod.id}</p>
              <p class="text-fg-muted text-xs">
                {vod.created_at == null ? '' : `${dateFormat.format(vod.created_at)} · `}
                {t('review.tab.clips', { n: waiting.clips[vod.id] ?? 0 })}
              </p>
            </div>
            <button
              type="button"
              class="btn-primary"
              aria-label={t('review.tab.open', { title: vod.title || vod.id })}
              onclick={() => (open = vod)}
            >
              {t('vods.review')}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
{/if}
