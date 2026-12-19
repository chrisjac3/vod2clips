<script lang="ts">
  // Play or stop one music track or sound effect (#223).
  import { t } from '../i18n/index.svelte';
  import { listen } from './listen.svelte';

  let {
    name,
    path,
    volume = 1,
  }: {
    name: string;
    path: string | undefined;
    /** 0–1; followed while playing. */
    volume?: number;
  } = $props();
  const on = $derived(!!path && listen.playing === path);
  $effect(() => {
    if (on && path) listen.setVolume(path, volume);
  });
</script>

{#if path}
  <button
    type="button"
    class="btn-secondary px-2"
    aria-label={t(on ? 'review.listen_stop' : 'review.listen', { name })}
    aria-pressed={on}
    onclick={() => listen.toggle(path, volume)}
  >
    {on ? '■' : '▶'}
  </button>
{/if}
