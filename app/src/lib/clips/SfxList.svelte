<script lang="ts">
  // The sound effects of a clip: change, add, move or remove each one, and listen to it (#223).
  // Shared by the review and the clip editor; `effects` is changed in place.
  import type { ReviewClip } from '../api';
  import { t } from '../i18n/index.svelte';
  import ListenButton from './ListenButton.svelte';

  let {
    effects,
    names,
    paths,
    addAt = 0,
    onchange,
  }: {
    effects: ReviewClip['sfx'];
    /** The effects in the sound effects folder. */
    names: string[];
    /** File of each effect, for listening. */
    paths: Record<string, string>;
    /** Time of a new effect, in seconds from the clip's start. */
    addAt?: number;
    onchange: () => void;
  } = $props();
</script>

<fieldset class="flex flex-col gap-1 text-xs">
  <legend class="text-fg-muted mb-1">{t('review.field.sfx')}</legend>
  {#each effects as effect, j (j)}
    <div class="flex items-center gap-2">
      <select
        class="input w-48"
        aria-label={t('review.sfx_file')}
        value={effect.file}
        onchange={(e) => {
          effect.file = e.currentTarget.value;
          onchange();
        }}
      >
        {#each names.includes(effect.file) ? names : [effect.file, ...names] as name (name)}
          <option value={name}>{name}</option>
        {/each}
      </select>
      <ListenButton name={effect.file} path={paths[effect.file]} />
      <input
        class="input w-20 font-mono"
        type="number"
        min="0"
        step="0.1"
        aria-label={t('review.sfx_at')}
        value={effect.at}
        oninput={(e) => {
          effect.at = Number(e.currentTarget.value) || 0;
          onchange();
        }}
      />
      <span class="text-fg-muted">s</span>
      <button
        type="button"
        class="btn-secondary"
        aria-label={t('review.sfx_remove')}
        onclick={() => {
          effects.splice(j, 1);
          onchange();
        }}
      >
        ×
      </button>
    </div>
  {/each}
  {#if names.length}
    <button
      type="button"
      class="text-accent-text self-start underline"
      onclick={() => {
        effects.push({ file: names[0] ?? '', at: addAt });
        onchange();
      }}
    >
      {t('review.sfx_add')}
    </button>
  {/if}
</fieldset>
