<script lang="ts">
  // Shorten or extend a finished clip and render it again (#128). The new times go into the VOD's
  // selection, then only this clip is rendered; a deleted VOD is fetched as a section only.
  import { onMount } from 'svelte';

  import { errorText, reviewApi, setupApi, vodsApi, type ClipItem } from '../api';
  import { t } from '../i18n/index.svelte';
  import { formatTime, parseTime } from '../vods/review';
  import TrimTimeline from './TrimTimeline.svelte';

  let { clip }: { clip: ClipItem } = $props();

  // svelte-ignore state_referenced_locally (the parent keys this panel by clip)
  let start = $state(clip.start);
  // svelte-ignore state_referenced_locally
  let end = $state(clip.end);
  const startText = $derived(formatTime(start));
  const endText = $derived(formatTime(end));
  let limits = $state<{ min: number; max: number } | null>(null);
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');

  onMount(async () => {
    try {
      const p = (await setupApi.settingsLoad()).config.pipeline as Record<string, unknown>;
      limits = { min: Number(p['clip_min_seconds'] ?? 0), max: Number(p['clip_max_seconds'] ?? 0) };
    } catch {
      limits = null; // the core checks the limits again
    }
  });

  const round1 = (x: number) => Math.round(x * 10) / 10;
  const length = $derived(round1(end - start));
  const changed = $derived(start !== clip.start || end !== clip.end);
  const problem = $derived.by(() => {
    if (start < 0 || end <= start) return t('clips.trim.order');
    if (limits?.min && length < limits.min) return t('clips.trim.short', { min: limits.min });
    if (limits?.max && length > limits.max) return t('clips.trim.long', { max: limits.max });
    return '';
  });

  function nudge(edge: 'start' | 'end', by: number) {
    if (edge === 'start') start = Math.max(0, round1(start + by));
    else end = round1(end + by);
  }

  function typed(edge: 'start' | 'end', text: string) {
    const v = parseTime(text);
    if (v === null) return;
    if (edge === 'start') start = v;
    else end = v;
  }

  async function renderAgain() {
    busy = true;
    error = '';
    notice = '';
    try {
      const clips = await reviewApi.load(clip.vod_id);
      const c = clips[clip.index - 1];
      if (!c) throw new Error(t('clips.trim.gone'));
      c.start = start;
      c.end = end;
      c.cut_seconds = null;
      await reviewApi.save(clip.vod_id, clips);
      await vodsApi.renderClips(clip.vod_id, [clip.index]);
      notice = t('clips.trim.queued');
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<section aria-labelledby="trim-title" class="border-line flex flex-col gap-3 border-t pt-3">
  <h3 id="trim-title" class="text-fg text-sm font-medium">{t('clips.trim.title')}</h3>
  <TrimTimeline bind:start bind:end original={clip} invalid={!!problem} />
  <p class="text-fg-muted text-xs">{t('clips.trim.drag')}</p>
  {#each [{ edge: 'start', label: t('clips.trim.start'), text: startText }, { edge: 'end', label: t('clips.trim.end'), text: endText }] as row (row.edge)}
    {@const edge = row.edge as 'start' | 'end'}
    <div class="flex flex-col gap-1">
      <label class="text-fg-muted text-xs" for="trim-{edge}">{row.label}</label>
      <div class="flex items-center gap-1">
        <button
          type="button"
          class="btn-secondary px-2"
          aria-label={t('clips.trim.earlier', { what: row.label, s: 5 })}
          onclick={() => nudge(edge, -5)}
        >
          −5
        </button>
        <button
          type="button"
          class="btn-secondary px-2"
          aria-label={t('clips.trim.earlier', { what: row.label, s: 1 })}
          onclick={() => nudge(edge, -1)}
        >
          −1
        </button>
        <input
          id="trim-{edge}"
          class="input w-24 text-center font-mono text-sm"
          value={row.text}
          onchange={(e) => typed(edge, e.currentTarget.value)}
        />
        <button
          type="button"
          class="btn-secondary px-2"
          aria-label={t('clips.trim.later', { what: row.label, s: 1 })}
          onclick={() => nudge(edge, 1)}
        >
          +1
        </button>
        <button
          type="button"
          class="btn-secondary px-2"
          aria-label={t('clips.trim.later', { what: row.label, s: 5 })}
          onclick={() => nudge(edge, 5)}
        >
          +5
        </button>
      </div>
    </div>
  {/each}
  <p class="text-fg-muted text-xs tabular-nums">{t('clips.trim.length', { s: length })}</p>
  {#if problem}
    <p role="alert" class="text-danger text-xs">{problem}</p>
  {/if}
  <div class="flex gap-2">
    <button
      type="button"
      class="btn-primary"
      disabled={!changed || !!problem || busy}
      onclick={renderAgain}
    >
      {t('clips.trim.render')}
    </button>
    {#if changed}
      <button
        type="button"
        class="btn-secondary"
        onclick={() => {
          start = clip.start;
          end = clip.end;
        }}
      >
        {t('clips.trim.reset')}
      </button>
    {/if}
  </div>
  {#if error}
    <p role="alert" class="text-danger text-xs break-words">{error}</p>
  {/if}
  {#if notice}
    <p role="status" class="text-fg-muted text-xs">{notice}</p>
  {/if}
</section>
