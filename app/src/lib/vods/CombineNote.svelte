<script lang="ts">
  import type { ReviewClip } from '../api';
  import { t } from '../i18n/index.svelte';
  import { combination, MAX_KEPT, MAX_SPAN } from './combine';
  import { formatTime } from './review';

  /** What comes out when `clips` are combined (#555): `numbers` are theirs, `max` is
   * `clip_max_seconds`, 0 when not known. */
  let { clips, numbers, max }: { clips: ReviewClip[]; numbers: number[]; max: number } = $props();

  const result = $derived(combination(clips));
</script>

<div class="flex min-w-0 flex-col gap-1 text-xs">
  <p class="text-fg-muted">
    {t('combine.length', { length: formatTime(result.seconds) })}
    · {t('combine.first', { n: numbers[result.first] ?? 1 })}
  </p>
  {#if result.problem}
    <p role="alert" class="text-danger">
      {result.problem === 'far'
        ? t('combine.far', { max: MAX_SPAN / 60 })
        : t('combine.long', { max: MAX_KEPT / 60 })}
    </p>
  {:else if max && result.seconds > max}
    <p role="status" class="text-warning">{t('combine.above_max', { max })}</p>
  {/if}
</div>
