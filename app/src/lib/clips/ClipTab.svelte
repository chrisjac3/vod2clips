<script lang="ts">
  // The Clip tab of the editor: start and end as text (#128), and the rendered clip with its export.
  import type { Snippet } from 'svelte';

  import { t } from '../i18n/index.svelte';
  import { formatTime, parseTime } from '../vods/review';

  let {
    start = $bindable(),
    end = $bindable(),
    twitchClip = false,
    details,
  }: {
    /** VOD seconds; seconds of the clip for a Twitch clip. */
    start: number;
    end: number;
    twitchClip?: boolean;
    details: Snippet | undefined;
  } = $props();

  const rows = $derived([
    {
      edge: 'start' as const,
      label: t(twitchClip ? 'clips.trim.start_clip' : 'clips.trim.start'),
      text: formatTime(start),
    },
    {
      edge: 'end' as const,
      label: t(twitchClip ? 'clips.trim.end_clip' : 'clips.trim.end'),
      text: formatTime(end),
    },
  ]);

  const round1 = (x: number) => Math.round(x * 10) / 10;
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
</script>

<div class="flex flex-col gap-2">
  <p class="text-fg-muted text-xs">{t('clips.trim.drag')}</p>
  <div class="flex flex-wrap gap-x-8 gap-y-3">
    {#each rows as { edge, label, text } (edge)}
      <div class="flex flex-col gap-1">
        <label class="text-fg-muted text-xs" for="trim-{edge}">{label}</label>
        <div class="flex items-center gap-1">
          <button
            type="button"
            class="btn-secondary px-2"
            aria-label={t('clips.trim.earlier', { what: label, s: 5 })}
            onclick={() => nudge(edge, -5)}
          >
            −5
          </button>
          <button
            type="button"
            class="btn-secondary px-2"
            aria-label={t('clips.trim.earlier', { what: label, s: 1 })}
            onclick={() => nudge(edge, -1)}
          >
            −1
          </button>
          <input
            id="trim-{edge}"
            class="input w-24 px-1 text-center font-mono text-sm"
            value={text}
            onchange={(e) => typed(edge, e.currentTarget.value)}
          />
          <button
            type="button"
            class="btn-secondary px-2"
            aria-label={t('clips.trim.later', { what: label, s: 1 })}
            onclick={() => nudge(edge, 1)}
          >
            +1
          </button>
          <button
            type="button"
            class="btn-secondary px-2"
            aria-label={t('clips.trim.later', { what: label, s: 5 })}
            onclick={() => nudge(edge, 5)}
          >
            +5
          </button>
        </div>
      </div>
    {/each}
  </div>
</div>
{@render details?.()}
