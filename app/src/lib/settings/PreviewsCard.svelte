<script lang="ts">
  // Disk space of the editor's previews and a button to delete them (#299).
  import { onMount } from 'svelte';

  import { errorText, setupApi } from '../api';
  import { formatBytes } from '../format';
  import { i18n, t } from '../i18n/index.svelte';

  let bytes = $state<number | null>(null);
  let message = $state('');
  let busy = $state(false);

  onMount(() => {
    setupApi.previewsUsage().then(
      (n) => (bytes = n),
      () => {}, // no line then
    );
  });

  async function remove() {
    busy = true;
    try {
      const freed = await setupApi.previewsDelete();
      bytes = 0;
      message = t('settings.previews.deleted', { size: formatBytes(freed, i18n.locale) });
    } catch (e) {
      message = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

{#if bytes !== null}
  <div class="mt-3 flex flex-wrap items-center gap-3 text-sm">
    <span class="text-fg-muted">
      {t('settings.previews.usage', { size: formatBytes(bytes, i18n.locale) })}
    </span>
    <button type="button" class="btn-secondary" disabled={busy || bytes === 0} onclick={remove}>
      {t('settings.previews.delete')}
    </button>
    {#if message}<span role="status" class="text-fg-muted">{message}</span>{/if}
  </div>
{/if}
