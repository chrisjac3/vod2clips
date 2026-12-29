<script lang="ts">
  // The running job's steps like a wizard (#171): done steps stay visible, the current one is
  // marked, and "Step 3 of 7" says how many are left. `compact` is a thin segmented bar.
  import { Check, Minus } from '@lucide/svelte';

  import { t } from '../i18n/index.svelte';
  import type { MessageKey } from '../i18n/messages';
  import type { Step } from './steps';
  import { tooltip } from '../components/tooltip';
  import { pop } from '../motion';

  let {
    steps,
    position,
    compact = false,
  }: { steps: Step[]; position: number; compact?: boolean } = $props();

  const label = (s: Step) => t(`steps.stage.${s.stage}` as MessageKey);
  const stateText = (s: Step) => t(`steps.state.${s.state}` as MessageKey);
</script>

{#if steps.length}
  {#if compact}
    <div class="flex items-center gap-2">
      <ol aria-label={t('steps.count', { n: position, total: steps.length })} class="flex gap-0.5">
        {#each steps as s (s.stage)}
          <li
            {@attach tooltip(`${label(s)}: ${stateText(s)}`)}
            class="h-1.5 w-4 rounded-full {s.state === 'done'
              ? 'bg-success'
              : s.state === 'current'
                ? 'bg-accent'
                : s.state === 'skipped'
                  ? 'bg-fg-muted/40'
                  : 'bg-line'}"
          >
            <span class="sr-only">{label(s)}: {stateText(s)}</span>
          </li>
        {/each}
      </ol>
      <span class="text-fg-muted text-xs whitespace-nowrap">
        {t('steps.count', { n: position, total: steps.length })}
      </span>
    </div>
  {:else}
    <div class="flex flex-col gap-2">
      <p class="text-fg-muted text-xs">{t('steps.count', { n: position, total: steps.length })}</p>
      <ol class="flex flex-wrap gap-x-4 gap-y-2" aria-label={t('steps.label')}>
        {#each steps as s, i (s.stage)}
          <li
            class="flex items-center gap-1.5 text-xs {s.state === 'current'
              ? 'text-fg font-medium'
              : 'text-fg-muted'}"
            aria-current={s.state === 'current' ? 'step' : undefined}
          >
            <span
              aria-hidden="true"
              class="flex size-5 shrink-0 items-center justify-center rounded-full text-[10px] tabular-nums {s.state ===
              'done'
                ? 'bg-success/20 text-success'
                : s.state === 'current'
                  ? 'bg-accent text-accent-fg'
                  : 'bg-line'}"
            >
              {#if s.state === 'done'}
                <span in:pop><Check size={12} /></span>
              {:else if s.state === 'skipped'}
                <Minus size={12} />
              {:else}
                {i + 1}
              {/if}
            </span>
            <span class={s.state === 'skipped' ? 'line-through' : ''}>{label(s)}</span>
            <span class="sr-only">({stateText(s)})</span>
          </li>
        {/each}
      </ol>
    </div>
  {/if}
{/if}
