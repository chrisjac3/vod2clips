<script lang="ts">
  // Play or stop one music track or sound effect (#223).
  import { t } from '../i18n/index.svelte';
  import { listen } from './listen.svelte';

  let { name, path }: { name: string; path: string | undefined } = $props();
  const on = $derived(!!path && listen.playing === path);
</script>

{#if path}
  <button
    type="button"
    class="btn-secondary px-2"
    aria-label={t(on ? 'review.listen_stop' : 'review.listen', { name })}
    aria-pressed={on}
    onclick={() => listen.toggle(path)}
  >
    {on ? '■' : '▶'}
  </button>
{/if}
