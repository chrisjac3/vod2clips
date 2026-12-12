<script lang="ts">
  // Offers a newer version of the app (#34). Nothing is installed without a click.
  import { Download } from '@lucide/svelte';
  import { onMount } from 'svelte';

  import { errorText, updateApi } from '../api';
  import { t } from '../i18n/index.svelte';
  import { queue } from '../vods/queue.svelte';

  let version = $state<string | null>(null);
  let installing = $state(false);
  let error = $state<string | null>(null);

  onMount(() => {
    // Offline or rate-limited: the next start checks again.
    updateApi.check().then(
      (v) => (version = v),
      () => {},
    );
  });

  async function install() {
    installing = true;
    error = null;
    try {
      await updateApi.install();
    } catch (e) {
      error = errorText(e);
      installing = false;
    }
  }
</script>

{#if version}
  <button
    type="button"
    disabled={installing || queue.runningId !== null}
    title={queue.runningId !== null ? t('update.busy') : t('update.hint')}
    onclick={install}
    class="border-line bg-surface-2 text-fg hover:border-accent flex w-full items-center justify-center gap-2 rounded-lg border px-3 py-2 text-sm transition-colors disabled:opacity-50"
  >
    <Download aria-hidden="true" size={16} class="shrink-0" />
    {installing ? t('update.installing') : t('update.install', { version })}
  </button>
  {#if error}
    <p role="alert" class="text-fg-muted text-xs break-words">{t('update.failed', { error })}</p>
  {/if}
{/if}
