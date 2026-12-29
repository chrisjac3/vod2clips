<script lang="ts">
  // Checks for a newer version of the app, at start and on request, and offers it (#34). Nothing is
  // installed without a click.
  import { Download, RefreshCw } from '@lucide/svelte';
  import { onMount } from 'svelte';

  import { errorText, updateApi } from '../api';
  import { t } from '../i18n/index.svelte';
  import { queue } from '../vods/queue.svelte';
  import { tooltip } from './tooltip';

  let version = $state<string | null>(null);
  let checking = $state(false);
  let upToDate = $state(false);
  let checkError = $state<string | null>(null);
  let installing = $state(false);
  let error = $state<string | null>(null);

  onMount(() => {
    // Offline or rate-limited: the next start checks again.
    updateApi.check().then(
      (v) => (version = v),
      () => {},
    );
  });

  async function check() {
    checking = true;
    upToDate = false;
    checkError = null;
    try {
      version = await updateApi.check();
      upToDate = version === null;
    } catch (e) {
      checkError = errorText(e);
    } finally {
      checking = false;
    }
  }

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
    {@attach tooltip(queue.runningId !== null ? t('update.busy') : t('update.hint'))}
    onclick={install}
    class="border-line bg-surface-2 text-fg hover:border-accent hover:bg-popup flex w-full items-center justify-center gap-2 rounded-lg border px-3 py-2 text-sm transition-colors disabled:opacity-50"
  >
    <Download aria-hidden="true" size={16} class="shrink-0" />
    {installing ? t('update.installing') : t('update.install', { version })}
  </button>
  {#if error}
    <p role="alert" class="text-fg-muted text-xs break-words">{t('update.failed', { error })}</p>
  {/if}
{:else}
  <button
    type="button"
    disabled={checking}
    onclick={check}
    class="text-fg-muted hover:bg-hover hover:text-fg flex w-full items-center justify-center gap-2 rounded-lg px-2 py-2 text-xs transition-colors disabled:opacity-50"
  >
    <RefreshCw aria-hidden="true" size={14} class={['shrink-0', checking && 'animate-spin']} />
    {checking ? t('update.checking') : t('update.check')}
  </button>
  {#if checkError}
    <p role="alert" class="text-fg-muted text-xs break-words">
      {t('update.check_failed', { error: checkError })}
    </p>
  {:else if upToDate}
    <p role="status" class="text-fg-muted text-center text-xs">{t('update.none')}</p>
  {/if}
{/if}
