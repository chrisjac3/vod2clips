<script lang="ts">
  // After an update, offers a summary of what changed (#285). It never opens on its own; once the
  // user has opened it, the button is gone until the next update.
  import { Gift, X } from '@lucide/svelte';

  import { i18n, t } from '../i18n/index.svelte';
  import { ENTRIES, type Entry } from '../whats-new/entries';
  import { loadSeen, pending, saveSeen } from '../whats-new/versions';

  let seen = $state(loadSeen());
  const news = $derived(pending(ENTRIES, __APP_VERSION__, seen));
  // What the dialog shows; kept while it is open, since opening marks everything as seen.
  let shown = $state<Entry[]>([]);
  let dialog = $state<HTMLDialogElement>();

  function open() {
    shown = news;
    seen = saveSeen();
  }

  $effect(() => {
    if (shown.length) dialog?.showModal();
  });
</script>

{#if news.length}
  <button
    type="button"
    onclick={open}
    class="border-accent bg-surface-2 text-fg hover:bg-surface flex w-full items-center justify-center gap-2 rounded-lg border px-3 py-2 text-sm transition-colors"
  >
    <Gift aria-hidden="true" size={16} class="text-accent-text shrink-0" />
    {t('whats_new.button')}
  </button>
{/if}

{#if shown.length}
  <dialog
    bind:this={dialog}
    aria-labelledby="whats-new-title"
    class="border-line bg-surface-2 text-fg rounded-card m-auto max-h-[85vh] w-[min(36rem,92vw)] overflow-hidden border p-0 backdrop:bg-black/60"
    onclose={() => (shown = [])}
  >
    <div class="flex max-h-[85vh] flex-col">
      <header class="border-line flex items-center gap-3 border-b px-5 py-3">
        <h2 id="whats-new-title" class="flex-1 text-base font-medium">
          {t('whats_new.title')}
        </h2>
        <button
          type="button"
          class="text-fg-muted hover:text-fg rounded p-1"
          aria-label={t('whats_new.close')}
          onclick={() => dialog?.close()}
        >
          <X size={20} aria-hidden="true" />
        </button>
      </header>
      <div class="flex flex-col gap-5 overflow-y-auto px-5 py-4">
        {#each shown as entry (entry.version)}
          <section class="flex flex-col gap-2">
            <h3 class="text-fg-muted text-xs font-medium">
              {t('whats_new.version', { version: entry.version })}
            </h3>
            <ul class="flex list-disc flex-col gap-1.5 pl-5 text-sm">
              {#each entry[i18n.locale] as item, i (i)}
                <li>{item}</li>
              {/each}
            </ul>
          </section>
        {/each}
      </div>
    </div>
  </dialog>
{/if}
