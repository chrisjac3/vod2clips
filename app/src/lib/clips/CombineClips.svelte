<script lang="ts">
  import { errorText, reviewApi, setupApi, vodsApi, type ClipItem, type ReviewClip } from '../api';
  import { t } from '../i18n/index.svelte';
  import { toast } from '../toast.svelte';
  import { combination } from '../vods/combine';
  import CombineNote from '../vods/CombineNote.svelte';
  import { queue } from '../vods/queue.svelte';

  /** Combine the marked clips of one VOD (#555): the first click says what comes out, the second
   * combines them and renders the result. */
  let { list, disabled, ondone }: { list: ClipItem[]; disabled: boolean; ondone: () => void } =
    $props();

  let found = $state<{ clips: ReviewClip[]; numbers: number[]; max: number } | null>(null);
  let busy = $state(false);
  let error = $state('');

  const vodId = $derived(list[0]?.vod_id ?? '');

  async function run(work: () => Promise<void>) {
    busy = true;
    error = '';
    try {
      await work();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  const ask = () =>
    run(async () => {
      const [all, settings] = await Promise.all([
        reviewApi.load(vodId),
        setupApi.settingsLoad().catch(() => null), // only for the note about the length
      ]);
      const numbers = list.map((c) => c.index).sort((a, b) => a - b);
      const clips = numbers.flatMap((n) => all[n - 1] ?? []);
      if (clips.length < numbers.length) throw new Error(t('combine.gone'));
      found = { clips, numbers, max: Number(settings?.config.pipeline.clip_max_seconds ?? 0) };
    });

  const combine = (numbers: number[]) =>
    run(async () => {
      const number = await reviewApi.combine(vodId, numbers);
      queue.jobs = await vodsApi.renderClips(vodId, [number]);
      toast(t('combine.queued', { n: number }));
      ondone();
    });
</script>

<button
  type="button"
  class="btn-secondary"
  disabled={disabled || busy}
  aria-expanded={!!found}
  onclick={() => (found ? (found = null) : ask())}
>
  {t('combine.do')}
</button>
{#if error}
  <p role="alert" class="text-danger order-last basis-full text-xs break-words">{error}</p>
{/if}
{#if found}
  {const { clips, numbers, max } = $derived(found)}
  <div class="border-line order-last flex basis-full flex-wrap items-center gap-3 border-t pt-2">
    <div class="flex min-w-0 flex-1 flex-col gap-1">
      <CombineNote {clips} {numbers} {max} />
      <p class="text-fg-muted text-xs">{t('combine.stay')}</p>
    </div>
    <button
      type="button"
      class="btn-primary"
      disabled={disabled || busy || !!combination(clips).problem}
      onclick={() => combine(numbers)}
    >
      {t('combine.render')}
    </button>
  </div>
{/if}
