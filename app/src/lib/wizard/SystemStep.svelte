<script lang="ts">
  import { onMount } from 'svelte';

  import { api, errorText, saveErrorText, setupApi, type SystemCheck } from '../api';
  import { formatBytes } from '../format';
  import { i18n, t } from '../i18n/index.svelte';
  import Check from './Check.svelte';

  let { ready = $bindable(false) }: { ready?: boolean } = $props();

  let check = $state<SystemCheck | null>(null);
  let error = $state('');
  let chosen = $state(false);

  async function run() {
    error = '';
    try {
      check = await api.systemCheck();
      ready = true;
    } catch (e) {
      error = errorText(e);
    }
  }

  async function setDataDir(dir: string) {
    error = '';
    try {
      const current = await setupApi.settingsLoad();
      current.config.app.data_dir = dir;
      const saved = await setupApi.settingsSave(current.config);
      chosen = saved.config.app.data_dir !== '';
      await run();
    } catch (e) {
      error = saveErrorText(e);
    }
  }

  async function choose() {
    const folder = await setupApi.pickFolder().catch(() => null);
    if (folder) await setDataDir(folder);
  }

  onMount(async () => {
    chosen = await setupApi
      .settingsLoad()
      .then((s) => s.config.app.data_dir !== '')
      .catch(() => false);
    await run();
  });

  const enoughSpace = $derived(
    check?.free_bytes == null ? null : check.free_bytes >= check.needed_bytes,
  );
</script>

<p class="text-fg-muted mb-4 text-sm">{t('wizard.system.intro')}</p>
{#if error}
  <p role="alert" class="text-danger mb-3 text-sm">{error}</p>
  <button type="button" class="btn-secondary" onclick={run}>{t('wizard.retry')}</button>
{:else if !check}
  <p class="text-fg-muted text-sm" aria-live="polite">{t('wizard.checking')}</p>
{:else}
  <ul class="flex flex-col gap-2">
    <Check
      ok={true}
      label={check.nvidia_gpu ? t('wizard.system.gpu') : t('wizard.system.cpu')}
      detail={check.nvidia_gpu ? t('wizard.system.gpu_detail') : t('wizard.system.cpu_detail')}
    />
    <Check
      ok={enoughSpace}
      label={check.free_bytes == null
        ? t('wizard.system.space_unknown')
        : t('wizard.system.space', { free: formatBytes(check.free_bytes, i18n.locale) })}
      detail={t('wizard.system.space_needed', {
        needed: formatBytes(check.needed_bytes, i18n.locale),
        dir: check.data_dir,
      })}
    />
    <Check
      ok={check.webview2 != null}
      label={check.webview2
        ? t('wizard.system.webview', { version: check.webview2 })
        : t('wizard.system.webview_unknown')}
    />
  </ul>
  <div class="bg-surface-2 mt-4 rounded-lg px-4 py-3">
    <p class="text-fg-muted text-xs">{t('wizard.system.data_label')}</p>
    <p class="text-fg text-sm break-all">{check.data_dir}</p>
    <p class="text-fg-muted mt-1 text-xs">{t('wizard.system.data_hint')}</p>
  </div>
  <div class="mt-3 flex gap-2">
    <button type="button" class="btn-secondary" onclick={choose}>
      {t('wizard.system.data_choose')}
    </button>
    {#if chosen}
      <button type="button" class="btn-secondary" onclick={() => setDataDir('')}>
        {t('wizard.system.data_default')}
      </button>
    {/if}
  </div>
{/if}
