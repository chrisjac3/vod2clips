<script lang="ts">
  // The editor's keyboard shortcuts (#303), opened with `?` or the keyboard button.
  import { X } from '@lucide/svelte';

  import { t } from '../i18n/index.svelte';
  import type { MessageKey } from '../i18n/messages';

  let dialog = $state<HTMLDialogElement>();

  export function open() {
    dialog?.showModal();
  }

  const groups: { title: MessageKey; rows: [string[], MessageKey][] }[] = [
    {
      title: 'clips.keys.playback',
      rows: [
        [['Space'], 'clips.keys.play'],
        [['L'], 'clips.keys.forward'],
        [['K'], 'clips.keys.stop'],
        [['J'], 'clips.keys.back'],
      ],
    },
    {
      title: 'clips.keys.move',
      rows: [
        [['←', '→'], 'clips.keys.frame'],
        [['Shift+←', 'Shift+→'], 'clips.keys.second'],
        [['↑', '↓'], 'clips.keys.edge'],
        [['Home', 'End'], 'clips.keys.ends'],
      ],
    },
    {
      title: 'clips.keys.edit',
      rows: [
        [['I', 'O'], 'clips.keys.in_out'],
        [['S', 'Ctrl+B'], 'clips.keys.split'],
        [['Delete', 'Backspace'], 'clips.keys.delete'],
        [['Ctrl+Z'], 'clips.keys.undo'],
        [['Ctrl+Y', 'Ctrl+Shift+Z'], 'clips.keys.redo'],
        [['?'], 'clips.keys.help'],
      ],
    },
  ];
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="shortcuts-title"
  class="border-line bg-surface-2 text-fg rounded-card m-auto max-h-[85vh] w-[min(32rem,92vw)] overflow-hidden border p-0 backdrop:bg-black/60"
>
  <div class="flex max-h-[85vh] flex-col">
    <header class="border-line flex items-center gap-3 border-b px-5 py-3">
      <h2 id="shortcuts-title" class="flex-1 text-base font-medium">{t('clips.keys.title')}</h2>
      <button
        type="button"
        class="text-fg-muted hover:text-fg rounded p-1"
        aria-label={t('clips.keys.close')}
        onclick={() => dialog?.close()}
      >
        <X size={20} aria-hidden="true" />
      </button>
    </header>
    <div class="flex flex-col gap-4 overflow-y-auto px-5 py-4 text-sm">
      <p class="text-fg-muted text-xs">{t('clips.keys.note')}</p>
      {#each groups as group (group.title)}
        <section class="flex flex-col gap-1">
          <h3 class="text-fg-muted text-xs font-medium">{t(group.title)}</h3>
          <dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
            {#each group.rows as [keys, label] (label)}
              <dt class="flex flex-wrap gap-1">
                {#each keys as k (k)}
                  <kbd class="border-line bg-surface rounded border px-1.5 font-mono text-xs">
                    {k}
                  </kbd>
                {/each}
              </dt>
              <dd>{t(label)}</dd>
            {/each}
          </dl>
        </section>
      {/each}
    </div>
  </div>
</dialog>
