<script lang="ts">
  import { Check as CheckIcon } from '@lucide/svelte';
  import { tick, type Component } from 'svelte';

  import { t } from '../i18n/index.svelte';
  import type { MessageKey } from '../i18n/messages';
  import CameraStep from './CameraStep.svelte';
  import ClaudeStep from './ClaudeStep.svelte';
  import { downloads } from './downloads.svelte';
  import OutputStep from './OutputStep.svelte';
  import Progress from './Progress.svelte';
  import RuntimeStep from './RuntimeStep.svelte';
  import SystemStep from './SystemStep.svelte';
  import ToolsStep from './ToolsStep.svelte';
  import TwitchStep from './TwitchStep.svelte';
  import { STEPS, wizard, type Step } from './state.svelte';

  const views: Record<
    Step,
    { component: Component<{ ready?: boolean; busy?: boolean }>; skippable: boolean }
  > = {
    system: { component: SystemStep, skippable: false },
    runtime: { component: RuntimeStep, skippable: true },
    tools: { component: ToolsStep, skippable: true },
    twitch: { component: TwitchStep, skippable: true },
    claude: { component: ClaudeStep, skippable: true },
    camera: { component: CameraStep, skippable: false },
    output: { component: OutputStep, skippable: false },
  };

  let ready = $state(false);
  let busy = $state(false);
  let heading = $state<HTMLHeadingElement>();
  const current = $derived(views[wizard.step]);
  const last = $derived(wizard.index === STEPS.length - 1);

  // New step: not ready until it says so, and the heading gets focus for screen readers.
  $effect(() => {
    void wizard.step;
    ready = false;
    busy = false;
    void tick().then(() => heading?.focus());
  });
</script>

<div class="flex h-full">
  <nav aria-label={t('wizard.steps')} class="border-line bg-surface w-60 shrink-0 border-r p-6">
    <p class="text-fg mb-6 text-sm font-semibold">{t('wizard.title')}</p>
    <ol class="flex flex-col gap-1">
      {#each STEPS as step, i (step)}
        {const state = $derived(wizard.state(step))}
        <li
          aria-current={step === wizard.step ? 'step' : undefined}
          class="flex items-center gap-3 rounded-lg px-3 py-2 text-sm {step === wizard.step
            ? 'bg-surface-2 text-fg'
            : 'text-fg-muted'}"
        >
          <span
            class="flex size-6 shrink-0 items-center justify-center rounded-full text-xs {state ===
            'done'
              ? 'bg-accent text-accent-fg'
              : 'border-line border'}"
          >
            {#if state === 'done'}<CheckIcon size={14} aria-hidden="true" />{:else}{i + 1}{/if}
          </span>
          <span>{t(`wizard.${step}.title` as MessageKey)}</span>
          {#if state === 'skipped'}<span class="text-xs">({t('wizard.skipped')})</span>{/if}
        </li>
      {/each}
    </ol>
    <button
      type="button"
      class="text-fg-muted hover:text-fg mt-6 text-xs underline disabled:opacity-40"
      disabled={busy}
      onclick={() => wizard.dismiss()}
    >
      {t('wizard.later')}
    </button>
    {#if wizard.step !== 'tools'}
      <!-- The tools step shows them itself -->
      <div class="mt-6 flex flex-col gap-3">
        {#if downloads.tools.running}
          <Progress
            label={t('wizard.background.tools')}
            pct={downloads.tools.progress?.pct ?? null}
          />
        {/if}
        {#if downloads.model.state === 'running'}
          <Progress label={t('wizard.tools.whisper')} pct={downloads.model.progress?.pct ?? null} />
        {/if}
      </div>
    {/if}
  </nav>
  <main class="flex min-w-0 flex-1 flex-col">
    <div class="flex-1 overflow-auto p-8">
      <p class="text-fg-muted mb-1 text-xs">
        {t('wizard.progress', { n: wizard.index + 1, total: STEPS.length })}
      </p>
      <h1 bind:this={heading} tabindex="-1" class="text-fg mb-4 text-xl font-semibold outline-none">
        {t(`wizard.${wizard.step}.title` as MessageKey)}
      </h1>
      <div class="max-w-xl">
        {#key wizard.step}
          <current.component bind:ready bind:busy />
        {/key}
      </div>
    </div>
    <footer class="border-line flex items-center gap-2 border-t px-8 py-4">
      <button
        type="button"
        class="btn-secondary"
        disabled={wizard.index === 0 || busy}
        onclick={() => wizard.back()}
      >
        {t('wizard.back')}
      </button>
      <span class="flex-1"></span>
      {#if current.skippable && !ready && !busy}
        <button type="button" class="btn-secondary" onclick={() => wizard.complete('skipped')}>
          {t('wizard.skip')}
        </button>
      {/if}
      <button
        type="button"
        class="btn-primary"
        disabled={!ready}
        onclick={() => wizard.complete('done')}
      >
        {last ? t('wizard.finish') : t('wizard.next')}
      </button>
    </footer>
  </main>
</div>
