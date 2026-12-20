<script lang="ts">
  // How many review decisions the selection learns from, and a button to forget them (#324).
  import { onMount } from 'svelte';

  import { errorText, setupApi } from '../api';
  import { t } from '../i18n/index.svelte';

  let count = $state<number | null>(null);
  let message = $state('');

  onMount(() => {
    setupApi.learnedCount().then(
      (n) => (count = n),
      () => {}, // no line then
    );
  });

  async function forget() {
    try {
      await setupApi.learnedForget();
      count = 0;
      message = t('settings.learned.forgotten');
    } catch (e) {
      message = errorText(e);
    }
  }
</script>

{#if count !== null}
  <div class="mt-3 flex flex-wrap items-center gap-3 text-sm">
    <span class="text-fg-muted">{t('settings.learned.count', { n: count })}</span>
    <button type="button" class="btn-secondary" disabled={count === 0} onclick={forget}>
      {t('settings.learned.forget')}
    </button>
    {#if message}<span role="status" class="text-fg-muted">{message}</span>{/if}
  </div>
{/if}
