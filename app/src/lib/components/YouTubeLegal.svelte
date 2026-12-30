<script lang="ts">
  // YouTube's developer policies ask for both links wherever an app uploads videos (#561).
  import { youtubeApi } from '../api';
  import { t } from '../i18n/index.svelte';

  const LINK = 'hover:text-fg underline underline-offset-2';
</script>

<p class="text-fg-muted text-xs">
  {t('youtube.legal')}
  <button type="button" class={LINK} onclick={() => youtubeApi.open({ page: 'terms' })}>
    {t('youtube.legal.terms')}
  </button>
  ·
  <button type="button" class={LINK} onclick={() => youtubeApi.open({ page: 'privacy' })}>
    {t('youtube.legal.privacy')}
  </button>
</p>
