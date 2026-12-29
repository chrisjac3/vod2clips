<script lang="ts">
  // A local copy of the official Buy Me a Coffee button. Nothing is loaded from buymeacoffee.com;
  // the click asks the backend to open the page in the default browser.
  import { openSupportPage } from '../api';
  import { t } from '../i18n/index.svelte';
  import { tooltip } from './tooltip';
</script>

<button
  type="button"
  {@attach tooltip(t('support.hint'))}
  onclick={() => openSupportPage().catch(() => undefined)}
  class="coffee flex w-full items-center justify-center gap-1.5 rounded-lg px-3 py-1.5 transition-[filter] hover:brightness-110"
>
  <span aria-hidden="true" class="text-lg leading-none">☕</span>
  <span class="text-2xl leading-none">{t('support.button')}</span>
</button>

<style>
  .coffee {
    background: var(--color-accent);
    color: #ffffff;
    border: 1px solid #000000;
    font-family: 'Cookie', cursive;
  }
</style>
