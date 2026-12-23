<script lang="ts">
  import { onMount } from 'svelte';

  import {
    api,
    errorText,
    onRuntimeProgress,
    type RuntimeInfo,
    type RuntimeProgress,
  } from '../api';
  import { t } from '../i18n/index.svelte';
  import type { MessageKey } from '../i18n/messages';
  import Check from './Check.svelte';
  import { downloads } from './downloads.svelte';
  import Progress from './Progress.svelte';

  let { ready = $bindable(false), busy = $bindable(false) }: { ready?: boolean; busy?: boolean } =
    $props();

  let info = $state<RuntimeInfo | null>(null);
  let progress = $state<RuntimeProgress | null>(null);
  let error = $state('');

  async function refresh() {
    error = '';
    try {
      info = await api.runtimeStatus();
      ready = info.state === 'ready';
    } catch (e) {
      error = errorText(e);
    }
  }

  async function install(repair: boolean) {
    busy = true;
    error = '';
    progress = null;
    void downloads.installMissingTools();
    const stop = await onRuntimeProgress((p) => (progress = p));
    try {
      info = await api.runtimeInstall(repair);
      ready = info.state === 'ready';
      if (ready) void downloads.fetchModel();
    } catch (e) {
      error = errorText(e);
    } finally {
      stop();
      busy = false;
      progress = null;
    }
  }

  onMount(refresh);
</script>

<p class="text-fg-muted mb-4 text-sm">{t('wizard.runtime.intro')}</p>
{#if info}
  <ul class="mb-4 flex flex-col gap-2">
    <Check
      ok={info.state === 'ready'}
      label={t(`wizard.runtime.${info.state}` as MessageKey)}
      detail={info.cuda ? t('wizard.runtime.cuda') : t('wizard.runtime.cpu')}
    />
  </ul>
{/if}
{#if busy}
  <Progress
    label={progress
      ? t(`wizard.runtime.step.${progress.step}` as MessageKey)
      : t('wizard.starting')}
    pct={progress?.pct ?? null}
  />
{:else}
  {#if error}
    <p role="alert" class="text-danger mb-3 text-sm break-words">{error}</p>
  {/if}
  <div class="flex flex-wrap gap-2">
    {#if info && info.state !== 'ready'}
      <button type="button" class="btn-primary" onclick={() => install(false)}>
        {t('wizard.runtime.install')}
      </button>
    {/if}
    {#if error || info?.state === 'ready'}
      <button type="button" class="btn-secondary" onclick={() => install(true)}>
        {t('wizard.runtime.repair')}
      </button>
    {/if}
    {#if !info && error}
      <button type="button" class="btn-secondary" onclick={refresh}>{t('wizard.retry')}</button>
    {/if}
  </div>
{/if}
