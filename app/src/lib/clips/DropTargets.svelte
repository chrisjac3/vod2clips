<script lang="ts">
  // While files are dragged over the gallery (#514): one target adds subtitles to them, the other
  // lets the AI cut them. The buttons in the gallery do the same without dragging.
  import { Captions, Sparkles } from '@lucide/svelte';
  import { onMount } from 'svelte';

  import { isOver, onFileDrop } from '../file-drop';
  import { t } from '../i18n/index.svelte';

  let { off, ondrop }: { off: boolean; ondrop: (files: string[], cut: boolean) => void } = $props();

  let dragging = $state(false);
  let over = $state<'subtitles' | 'cut' | null>(null);
  let subtitles = $state<HTMLElement>();
  let cut = $state<HTMLElement>();

  onMount(() =>
    onFileDrop((event) => {
      if (off || event.type === 'leave') {
        dragging = false;
        over = null;
        return;
      }
      over = isOver(subtitles, event.position)
        ? 'subtitles'
        : isOver(cut, event.position)
          ? 'cut'
          : null;
      dragging = event.type !== 'drop';
      if (event.type === 'drop' && over) ondrop(event.paths, over === 'cut');
    }),
  );

  const look = (active: boolean) =>
    `flex flex-col items-center justify-center gap-3 rounded-2xl border-4 p-6 text-center ${
      active ? 'border-accent bg-surface-2' : 'border-line bg-surface border-dashed'
    }`;
</script>

{#if dragging && !off}
  <div class="fixed inset-0 z-40 flex flex-col gap-6 bg-black/70 p-10">
    <p class="text-center text-sm text-white">{t('clips.drop.hint')}</p>
    <div class="grid flex-1 grid-cols-2 gap-6">
      <div
        bind:this={subtitles}
        class={look(over === 'subtitles')}
        data-over={over === 'subtitles' || undefined}
      >
        <Captions size={48} class="text-accent-text" aria-hidden="true" />
        <p class="text-fg text-lg font-medium">{t('clips.drop.subtitles')}</p>
        <p class="text-fg-muted text-sm">{t('clips.drop.subtitles.body')}</p>
      </div>
      <div bind:this={cut} class={look(over === 'cut')} data-over={over === 'cut' || undefined}>
        <Sparkles size={48} class="text-accent-text" aria-hidden="true" />
        <p class="text-fg text-lg font-medium">{t('clips.drop.cut')}</p>
        <p class="text-fg-muted text-sm">{t('clips.drop.cut.body')}</p>
      </div>
    </div>
  </div>
{/if}
