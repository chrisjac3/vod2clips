<script lang="ts">
  import { errorText, setupApi, type ImportReport } from '../api';
  import { t } from '../i18n/index.svelte';
  import Check from './Check.svelte';

  let { ready = $bindable(false), busy = $bindable(false) }: { ready?: boolean; busy?: boolean } =
    $props();

  let report = $state<ImportReport | null>(null);
  let error = $state('');

  async function choose() {
    error = '';
    const folder = await setupApi.pickFolder().catch((e: unknown) => {
      error = errorText(e);
      return null;
    });
    if (!folder) return;
    busy = true;
    try {
      report = (await setupApi.importInstallation(folder)).report;
      ready = true;
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<p class="text-fg-muted mb-4 text-sm">{t('wizard.import.intro')}</p>
{#if report}
  <ul class="mb-4 flex flex-col gap-2">
    <Check ok={true} label={t('wizard.import.copied', { n: report.copied.length })} />
    <Check ok={true} label={t('wizard.import.done_vods', { n: report.done_vods.length })} />
    {#if report.unchanged.length}
      <Check ok={true} label={t('wizard.import.unchanged', { n: report.unchanged.length })} />
    {/if}
    {#if report.conflicts.length}
      <Check
        ok={false}
        label={t('wizard.import.conflicts', { n: report.conflicts.length })}
        detail={report.conflicts.join(', ')}
      />
    {/if}
    {#if report.skipped.length}
      <Check
        ok={null}
        label={t('wizard.import.skipped', { n: report.skipped.length })}
        detail={report.skipped.map((s) => `${s.path} (${s.reason})`).join(', ')}
      />
    {/if}
    {#if report.config_problems.length}
      <Check
        ok={false}
        label={t('wizard.import.problems')}
        detail={report.config_problems.map((p) => `${p.path}: ${p.message}`).join('; ')}
      />
    {/if}
  </ul>
  {#if report.scheduled_task}
    <p role="alert" class="border-warning text-fg mb-4 rounded-lg border px-4 py-3 text-sm">
      {t('wizard.import.scheduled_task')}
    </p>
  {/if}
{/if}
{#if error}
  <p role="alert" class="text-danger mb-3 text-sm break-words">{error}</p>
{/if}
<button type="button" class="btn-secondary" disabled={busy} onclick={choose}>
  {busy ? t('wizard.import.running') : t('wizard.import.choose')}
</button>
