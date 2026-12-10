<script lang="ts">
  import { CircleAlert, CircleCheck, CircleHelp } from '@lucide/svelte';

  import { t } from '../i18n/index.svelte';

  // `ok`: true = fine, false = needs attention, null = unknown.
  let { ok, label, detail = '' }: { ok: boolean | null; label: string; detail?: string } = $props();
</script>

<li class="bg-surface-2 flex items-start gap-3 rounded-lg px-4 py-3">
  {#if ok === true}
    <CircleCheck class="text-success mt-0.5 shrink-0" size={18} aria-hidden="true" />
    <span class="sr-only">{t('wizard.ok')}:</span>
  {:else if ok === false}
    <CircleAlert class="text-warning mt-0.5 shrink-0" size={18} aria-hidden="true" />
    <span class="sr-only">{t('wizard.attention')}:</span>
  {:else}
    <CircleHelp class="text-fg-muted mt-0.5 shrink-0" size={18} aria-hidden="true" />
  {/if}
  <div class="min-w-0">
    <p class="text-fg text-sm">{label}</p>
    {#if detail}<p class="text-fg-muted text-xs break-words">{detail}</p>{/if}
  </div>
</li>
