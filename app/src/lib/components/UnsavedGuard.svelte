<script lang="ts">
  // Asks before unsaved edits of a view are lost: when another part of the app is opened (through
  // `nav`), or through `leave` for the view's own ways out (#410).
  import { onMount } from 'svelte';

  import { t } from '../i18n/index.svelte';
  import { nav } from '../nav.svelte';

  let {
    dirty,
    canSave,
    onsave,
  }: {
    dirty: boolean;
    canSave: boolean;
    /** Saves the edits; when some are still unsaved afterwards, the view stays open. */
    onsave: () => Promise<unknown>;
  } = $props();

  /** Where the user wants to go; waits for their answer. */
  let waiting = $state<(() => void) | null>(null);

  function ask(go: () => void): boolean {
    if (!dirty) return false;
    waiting = go;
    return true;
  }

  /** Go there now, or after the user's answer. */
  export function leave(go: () => void) {
    if (!ask(go)) go();
  }

  async function answer(save: boolean) {
    const go = waiting;
    if (save) {
      await onsave();
      if (dirty) return;
    }
    waiting = null;
    go?.();
  }

  // Saved or taken back in the meantime: later edits must not bring the question back
  $effect(() => {
    if (!dirty) waiting = null;
  });

  onMount(() => {
    nav.setGuard(ask);
    return () => nav.setGuard(null);
  });
</script>

{#if waiting && dirty}
  <div
    role="alertdialog"
    aria-labelledby="unsaved-title"
    class="border-line bg-surface sticky top-0 z-20 flex flex-wrap items-center gap-3 rounded-lg border px-4 py-3"
  >
    <p id="unsaved-title" class="text-warning min-w-0 flex-1 text-sm">{t('unsaved.title')}</p>
    <button
      type="button"
      class="btn-secondary"
      {@attach (button) => button.focus()}
      onclick={() => (waiting = null)}
    >
      {t('clips.edit.keep')}
    </button>
    <button type="button" class="btn-danger" onclick={() => answer(false)}>
      {t('clips.edit.discard')}
    </button>
    <button type="button" class="btn-primary" disabled={!canSave} onclick={() => answer(true)}>
      {t('review.save')}
    </button>
  </div>
{/if}
