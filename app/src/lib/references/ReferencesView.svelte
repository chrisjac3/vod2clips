<script module lang="ts">
  import type { Reference } from '../api';

  // Kept when the tab is left: an analysis goes on and its result shows up on return.
  let references = $state<Reference[] | null>(null);
  let analysing = $state<string | null>(null);
  let error = $state('');
</script>

<script lang="ts">
  // Short videos whose style the clips should follow (#167).
  import { onMount } from 'svelte';

  import { errorText, referencesApi } from '../api';
  import SwapText from '../components/SwapText.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import { i18n, t } from '../i18n/index.svelte';
  import { single } from '../pointer';
  import { queue } from '../vods/queue.svelte';

  const MAX = 5;
  /** The reference whose remove button was pressed once and now asks to confirm. */
  let confirming = $state<string | null>(null);

  const busy = $derived(queue.runningId !== null);
  const full = $derived((references?.length ?? 0) >= MAX);

  /** Run a command that returns the new list. */
  async function update(command: Promise<Reference[]>) {
    try {
      references = await command;
      error = '';
    } catch (e) {
      error = errorText(e);
    }
  }

  onMount(() => void update(referencesApi.list()));

  async function add() {
    let path: string | null;
    try {
      path = await referencesApi.pick();
    } catch (e) {
      error = errorText(e);
      return;
    }
    if (!path) return;
    analysing = path.split(/[\\/]/).pop() ?? path;
    await update(referencesApi.add(path));
    analysing = null;
  }

  async function remove(name: string) {
    if (confirming !== name) {
      confirming = name;
      return;
    }
    confirming = null;
    await update(referencesApi.remove(name));
  }

  const number = (n: number) => n.toLocaleString(i18n.locale, { maximumFractionDigits: 0 });
</script>

<div class="flex max-w-3xl flex-col gap-4">
  <p class="text-fg-muted text-sm">{t('references.hint')}</p>

  <div class="flex flex-wrap items-center gap-3">
    <button
      type="button"
      class="btn-primary"
      disabled={!references || analysing !== null || busy || full}
      onclick={add}
    >
      {t('references.add')}
    </button>
    {#if analysing}
      <span role="status" class="text-fg-muted text-sm">
        <span class="shimmer">{t('references.analysing', { name: analysing })}</span>
      </span>
    {:else if busy}
      <span class="text-fg-muted text-sm">{t('references.busy')}</span>
    {:else if full}
      <span class="text-fg-muted text-sm">{t('references.full', { n: MAX })}</span>
    {/if}
  </div>

  {#if error}
    <p role="alert" class="text-danger text-sm break-words">{error}</p>
  {/if}

  {#if !references}
    {#if !error}
      <Skeleton shape="rows" />
    {/if}
  {:else if references.length === 0}
    <p class="text-fg-muted py-8 text-center text-sm">{t('references.empty')}</p>
  {:else}
    <ul class="content-in flex flex-col gap-3">
      {#each references as ref (ref.name)}
        {const asking = $derived(confirming === ref.name)}
        <li class="border-line bg-surface-2 flex flex-col gap-3 rounded-lg border p-4">
          <div class="flex items-start gap-3">
            <div class="min-w-0 flex-1">
              <h2 class="text-fg truncate text-sm font-medium" title={ref.name}>{ref.name}</h2>
              <p class="text-fg-muted text-xs tabular-nums">
                {t('references.numbers', {
                  length: number(ref.profile.duration_s),
                  cuts: number(ref.profile.cuts_per_minute),
                  words: number(ref.profile.words_per_minute),
                })}
              </p>
            </div>
            <button
              type="button"
              class={asking ? 'btn-danger' : 'btn-secondary'}
              aria-label={t(
                asking ? 'references.remove_confirm_label' : 'references.remove_label',
                { name: ref.name },
              )}
              onclick={(e) => single(e) && remove(ref.name)}
            >
              <SwapText text={asking ? t('references.remove_confirm') : t('references.remove')} />
            </button>
          </div>
          <p class="text-fg text-sm">
            <span class="text-fg-muted">{t('references.hook')}</span>
            {ref.profile.hook || t('references.no_speech')}
          </p>
          <label class="text-fg-muted flex flex-col gap-1 text-xs">
            {t('references.note')}
            <textarea
              class="input min-h-16 text-sm"
              maxlength="400"
              placeholder={t('references.note_placeholder')}
              value={ref.note}
              onchange={(e) => update(referencesApi.note(ref.name, e.currentTarget.value))}
            ></textarea>
          </label>
        </li>
      {/each}
    </ul>
  {/if}
</div>
