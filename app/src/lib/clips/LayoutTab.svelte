<script lang="ts">
  // The Layout tab of the editor (#309): the layout of the selected segments, and the parts of the
  // picture it shows (#310).
  import type { PlanSegment } from '../api';
  import { t } from '../i18n/index.svelte';
  import CropEditor from './CropEditor.svelte';
  import { chooseLook } from './edit/plan';
  import {
    looksOf,
    segments,
    setLook,
    type Look,
    type LookStep,
    type SegmentEdit,
  } from './edit/segments';

  let {
    edit,
    looks = $bindable(),
    selected,
    playhead,
    plan,
    pipeline,
    preview,
  }: {
    edit: SegmentEdit;
    looks: LookStep[];
    /** Selected segments; none: the one at the playhead. */
    selected: number[];
    playhead: number;
    plan: PlanSegment[];
    pipeline: Record<string, unknown>;
    preview: { src: string; offset: number } | null;
  } = $props();

  const CHOICES = [undefined, 'split', 'fullcam', 'blur', 'crop'] as const;

  const segs = $derived(segments(edit));
  /** The targets of a drag: they stay, also when the playhead moves on to the next segment. */
  let held = $state<number[] | null>(null);
  const targets = $derived.by(() => {
    if (held) return held;
    const picked = selected.filter((i) => i < segs.length).sort((a, b) => a - b);
    if (picked.length) return picked;
    const at = segs.findIndex(([, b]) => playhead < b);
    return [at < 0 ? segs.length - 1 : at];
  });
  /** The layout all of them have; null when they differ. */
  const all = $derived(looksOf(edit));
  const current = $derived.by(() => {
    const used = new Set(targets.map((i) => all[i]?.layout));
    return used.size === 1 ? [...used][0] : null;
  });
  /** The first one's look; a changed crop goes to all of them. */
  const look = $derived(all[targets[0] ?? 0] ?? {});
  /** Every segment with this layout. */
  const alike = $derived(all.flatMap((l, i) => (l.layout === current ? [i] : [])));

  const give = (to: number[], next: Look) => (looks = setLook(edit, to, next).looks ?? []);

  function choose(layout: (typeof CHOICES)[number]) {
    let next = edit;
    for (const i of targets) {
      const [a, b] = segs[i] ?? [0, 0];
      next = setLook(next, [i], chooseLook(layout, plan, (a + b) / 2));
    }
    looks = next.looks ?? [];
  }
</script>

<div class="flex flex-col gap-3">
  <p class="text-sm">
    {t(targets.length > 1 ? 'clips.layout.segments' : 'clips.layout.segment', {
      n: targets.map((i) => i + 1).join(', '),
    })}
  </p>
  <div role="group" aria-label={t('clips.edit.tab.layout')} class="flex flex-wrap gap-2">
    {#each CHOICES as layout (layout ?? 'auto')}
      <button
        type="button"
        aria-pressed={current === layout}
        class={current === layout ? 'btn-primary' : 'btn-secondary'}
        onclick={() => choose(layout)}
      >
        {t(`clips.layout.${layout ?? 'auto'}`)}
      </button>
    {/each}
  </div>
  <p class="text-fg-muted text-xs">{t('clips.layout.help')}</p>
  {#if current && current !== 'blur'}
    <CropEditor
      {look}
      {pipeline}
      {preview}
      {playhead}
      onchange={(next) => give(targets, next)}
      ondrag={(active) => (held = active ? targets : null)}
    />
    <p class="text-fg-muted text-xs">{t(preview ? 'clips.crop.help' : 'clips.crop.no_preview')}</p>
    {#if alike.length > targets.length}
      <button type="button" class="btn-secondary self-start" onclick={() => give(alike, look)}>
        {t('clips.crop.all')}
      </button>
    {/if}
  {/if}
</div>
