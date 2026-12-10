<script lang="ts">
  import { onMount } from 'svelte';

  import { saveErrorText, setupApi, type Settings } from '../api';
  import { t } from '../i18n/index.svelte';

  let { ready = $bindable(false) }: { ready?: boolean; busy?: boolean } = $props();

  let settings = $state<Settings | null>(null);
  let error = $state('');

  async function save(change: (s: Settings) => void) {
    error = '';
    try {
      const current = await setupApi.settingsLoad();
      change(current);
      settings = await setupApi.settingsSave(current.config);
      ready = true;
    } catch (e) {
      error = saveErrorText(e);
    }
  }

  async function choose() {
    const folder = await setupApi.pickFolder().catch(() => null);
    if (folder) await save((s) => (s.config.app.output_dir = folder));
  }

  // The settings file is written here at the latest, so finishing the wizard leaves one behind.
  onMount(() => save(() => undefined));
</script>

<p class="text-fg-muted mb-4 text-sm">{t('wizard.output.intro')}</p>
{#if settings}
  <div class="bg-surface-2 mb-4 rounded-lg px-4 py-3">
    <p class="text-fg-muted text-xs">{t('wizard.output.label')}</p>
    <p class="text-fg text-sm break-all">{settings.output_dir ?? '—'}</p>
  </div>
{/if}
{#if error}
  <p role="alert" class="text-danger mb-3 text-sm break-words">{error}</p>
{/if}
<div class="flex gap-2">
  <button type="button" class="btn-secondary" onclick={choose}>{t('wizard.output.choose')}</button>
  {#if settings?.config.app.output_dir}
    <button
      type="button"
      class="btn-secondary"
      onclick={() => save((s) => (s.config.app.output_dir = ''))}
    >
      {t('wizard.output.default')}
    </button>
  {/if}
</div>
