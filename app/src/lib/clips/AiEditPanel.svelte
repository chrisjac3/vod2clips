<script lang="ts">
  // Changes the AI's last edit of a clip (#474): by a wish to the AI, or by hand without it.
  import { Trash2 } from '@lucide/svelte';
  import { onMount, untrack } from 'svelte';

  import { clipsApi, errorText, type AiPlan, type AiSegment, type ClipItem } from '../api';
  import { t } from '../i18n/index.svelte';
  import { queue } from '../vods/queue.svelte';

  let {
    clip,
    disabled,
    dirty = $bindable(),
  }: {
    clip: ClipItem;
    /** A job of this clip waits or runs, or the editor has changes that are not rendered. */
    disabled: boolean;
    /** The wish or the segments hold something that was not sent. */
    dirty: boolean;
  } = $props();

  const VIEWS = ['auto', 'split', 'cam', 'game'] as const;
  const EFFECTS = ['none', 'bw', 'shake'] as const;

  let wish = $state('');
  let plan = $state<AiPlan | null>(null);
  /** The plan as it was loaded. */
  let saved = $state('');
  let error = $state('');
  let notice = $state('');
  let sending = $state(false);

  const edited = $derived(plan !== null && JSON.stringify(plan) !== saved);
  $effect(() => {
    dirty = edited || wish.trim() !== '';
  });

  let open = $state(false);
  // Also when the clip was rendered again: a wish changes the plan, and the old one would undo it
  $effect(() => {
    if (open && clip) void untrack(load);
  });

  async function load() {
    error = '';
    try {
      const loaded = await clipsApi.aiPlan(clip.vod_id, clip.index);
      const now = JSON.stringify(loaded);
      previous = '';
      if (now === saved) return;
      saved = now;
      plan = loaded;
    } catch (e) {
      error = errorText(e);
    }
  }

  /** The plan before the one that was queued. */
  let previous = '';
  // The editor says why it failed; the same change can be sent again
  onMount(() =>
    queue.onChanges((changes) => {
      if (!changes.some((c) => c.ai_cut && c.vod_id === clip.vod_id && c.error)) return;
      notice = '';
      if (previous) saved = previous;
      previous = '';
    }),
  );

  async function send(change: { wish: string } | { plan: AiPlan }) {
    error = '';
    notice = '';
    sending = true;
    previous = '';
    try {
      queue.jobs = await clipsApi.changeAiEdit(clip.vod_id, clip.index, change);
      if ('wish' in change) wish = '';
      else {
        previous = saved;
        saved = JSON.stringify(change.plan);
      }
      notice = t('clips.ai.change.queued');
    } catch (e) {
      error = errorText(e);
    } finally {
      sending = false;
    }
  }

  const clock = (s: number) => `${Math.floor(s / 60)}:${(s % 60).toFixed(1).padStart(4, '0')}`;
  const within = (value: number, low: number, high: number) => Math.min(Math.max(value, low), high);

  function zoom(seg: AiSegment, change: Partial<NonNullable<AiSegment['zoom']>>) {
    const next = { part: 'game' as const, x: 0.5, y: 0.5, factor: 1, ...seg.zoom, ...change };
    seg.zoom = next.factor > 1 ? next : null;
  }

  /** A field's number, or `empty` when it holds none. */
  const read = <T,>(event: Event, low: number, high: number, empty: T): number | T => {
    const value = (event.currentTarget as HTMLInputElement).valueAsNumber;
    return Number.isNaN(value) ? empty : within(value, low, high);
  };
</script>

{#snippet percent(label: string, value: number | null, set: (value: number | null) => void)}
  <label class="flex items-center gap-1">
    {label}
    <input
      type="number"
      class="input w-18"
      min="10"
      max="80"
      placeholder={t('clips.ai.change.usual')}
      value={value === null ? '' : Math.round(value * 100)}
      onchange={(e) => {
        const next = read(e, 10, 80, null);
        set(next === null ? null : next / 100);
      }}
    />
  </label>
{/snippet}

<div class="border-line flex w-full flex-col gap-3 rounded border p-3 text-sm">
  <form
    class="flex flex-col items-start gap-2"
    onsubmit={(e) => {
      e.preventDefault();
      void send({ wish: wish.trim() });
    }}
  >
    <label class="w-full" for="ai-wish">{t('clips.ai.change.wish')}</label>
    <textarea
      id="ai-wish"
      class="input w-full"
      rows="2"
      maxlength="1000"
      placeholder={t('clips.ai.change.wish_example')}
      aria-describedby="ai-wish-hint"
      bind:value={wish}></textarea>
    <button type="submit" class="btn-secondary" disabled={disabled || sending || !wish.trim()}>
      {t('clips.ai.change.send')}
    </button>
    <p id="ai-wish-hint" class="text-fg-muted text-xs">{t('clips.ai.change.wish_hint')}</p>
  </form>

  <details class="border-line border-t pt-3" bind:open>
    <summary class="cursor-pointer">{t('clips.ai.change.by_hand')}</summary>
    {#if plan}
      {const p = $derived(plan)}
      <div class={['mt-2 flex flex-col gap-3', disabled && 'opacity-50']} inert={disabled}>
        <p class="text-fg-muted text-xs">{t('clips.ai.change.by_hand_hint')}</p>
        <label class="flex flex-col gap-1">
          {t('clips.hook')}
          <input type="text" class="input" maxlength="60" bind:value={p.hook} />
        </label>
        <ol class="flex flex-col gap-2">
          {#each p.segments as seg, n (seg)}
            <li>
              <fieldset
                class="border-line relative flex flex-wrap items-center gap-x-4 gap-y-2 border-t pt-2"
              >
                <legend class="sr-only">{t('clips.ai.change.part', { n: n + 1 })}</legend>
                <span class="w-full tabular-nums">
                  {t('clips.ai.change.part', { n: n + 1 })}
                  <span class="text-fg-muted">{clock(seg.start)} – {clock(seg.end)}</span>
                </span>
                <label class="flex items-center gap-1">
                  {t('clips.ai.change.view')}
                  <select class="input" bind:value={seg.view}>
                    {#each VIEWS as view (view)}
                      <option value={view}>{t(`clips.ai.change.view.${view}`)}</option>
                    {/each}
                  </select>
                </label>
                {#if seg.view !== 'cam'}
                  <label class="flex items-center gap-1">
                    {t('clips.ai.change.zoom')}
                    <input
                      type="number"
                      class="input w-18"
                      min="1"
                      max="3"
                      step="0.1"
                      value={seg.zoom?.factor ?? 1}
                      onchange={(e) => zoom(seg, { factor: read(e, 1, 3, 1) })}
                    />
                  </label>
                  {#if seg.zoom}
                    <label class="flex items-center gap-1">
                      {t('clips.ai.change.zoom_part')}
                      <select
                        class="input"
                        value={seg.zoom.part}
                        onchange={(e) =>
                          zoom(seg, { part: e.currentTarget.value === 'cam' ? 'cam' : 'game' })}
                      >
                        <option value="game">{t('clips.ai.change.view.game')}</option>
                        <option value="cam">{t('clips.ai.change.view.cam')}</option>
                      </select>
                    </label>
                    {#if seg.zoom.part === 'game'}
                      {#each ['x', 'y'] as const as axis (axis)}
                        <label class="flex items-center gap-1">
                          {t(`clips.ai.change.zoom_${axis}`)}
                          <input
                            type="number"
                            class="input w-18"
                            min="0"
                            max="100"
                            value={Math.round(seg.zoom[axis] * 100)}
                            onchange={(e) => zoom(seg, { [axis]: read(e, 0, 100, 50) / 100 })}
                          />
                        </label>
                      {/each}
                    {/if}
                  {/if}
                {/if}
                <label class="flex items-center gap-1">
                  {t('clips.ai.change.speed')}
                  <input
                    type="number"
                    class="input w-18"
                    min="0.25"
                    max="4"
                    step="0.05"
                    value={seg.speed}
                    onchange={(e) => (seg.speed = read(e, 0.25, 4, 1))}
                  />
                </label>
                <label class="flex items-center gap-1">
                  {t('clips.ai.change.effect')}
                  <select class="input" bind:value={seg.effect}>
                    {#each EFFECTS as effect (effect)}
                      <option value={effect}>{t(`clips.ai.change.effect.${effect}`)}</option>
                    {/each}
                  </select>
                </label>
                <label class="flex items-center gap-1">
                  {t('clips.ai.change.text')}
                  <input type="text" class="input" maxlength="40" bind:value={seg.text} />
                </label>
                <label class="flex items-center gap-1">
                  <input type="checkbox" bind:checked={seg.hook} />
                  {t('clips.ai.change.hook')}
                </label>
                {#if seg.hook}
                  {@render percent(
                    t('clips.ai.change.hook_y'),
                    seg.hook_y,
                    (y) => (seg.hook_y = y),
                  )}
                {/if}
                <label class="flex items-center gap-1">
                  <input type="checkbox" bind:checked={seg.subtitles} />
                  {t('clips.ai.change.subtitles')}
                </label>
                {#if seg.subtitles}
                  {@render percent(
                    t('clips.ai.change.subtitles_y'),
                    seg.subtitles_y,
                    (y) => (seg.subtitles_y = y),
                  )}
                {/if}
                <button
                  type="button"
                  class="press text-fg-muted hover:text-danger rounded p-1 disabled:opacity-40"
                  aria-label={t('clips.ai.change.remove', { n: n + 1 })}
                  disabled={p.segments.length < 2}
                  onclick={() => p.segments.splice(n, 1)}
                >
                  <Trash2 size={16} aria-hidden="true" />
                </button>
              </fieldset>
            </li>
          {/each}
        </ol>
        <div class="flex flex-wrap gap-2">
          <button
            type="button"
            class="btn-primary"
            disabled={disabled || sending || !edited}
            onclick={() => send({ plan: $state.snapshot(p) })}
          >
            {t('clips.ai.change.render')}
          </button>
          <button
            type="button"
            class="btn-secondary"
            disabled={!edited}
            onclick={() => (plan = JSON.parse(saved) as AiPlan)}
          >
            {t('clips.ai.change.reset')}
          </button>
        </div>
      </div>
    {/if}
  </details>
  {#if error}
    <p role="alert" class="text-danger break-words">{error}</p>
  {/if}
  {#if notice}
    <p role="status" class="text-fg-muted text-xs">{notice}</p>
  {/if}
</div>
