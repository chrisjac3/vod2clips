<script lang="ts">
  import { onMount } from 'svelte';

  import { api, errorText, type SystemCheck } from '../api';
  import { formatBytes } from '../format';
  import { i18n, t } from '../i18n/index.svelte';
  import Check from './Check.svelte';

  let { ready = $bindable(false) }: { ready?: boolean } = $props();

  let check = $state<SystemCheck | null>(null);
  let error = $state('');

  async function run() {
    error = '';
    try {
      check = await api.systemCheck();
      ready = true;
    } catch (e) {
      error = errorText(e);
    }
  }

  onMount(run);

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
{/if}
