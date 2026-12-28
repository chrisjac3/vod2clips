<script lang="ts">
  // Asked once in installs set up before the camera question existed (#133): until it is answered,
  // the face detection works as before.
  import { onMount } from 'svelte';

  import { saveErrorText, setupApi } from '../api';
  import { t } from '../i18n/index.svelte';
  import CameraChoice from './CameraChoice.svelte';
  import { answered, cameraOf, withCamera, type CameraSource, type Corner } from './camera';

  let open = $state(false);
  let source = $state<CameraSource>('none');
  let corner = $state<Corner | ''>('');
  let error = $state('');
  const complete = $derived(answered({ source, corner }));

  onMount(async () => {
    try {
      const settings = await setupApi.settingsLoad();
      open = settings.exists && cameraOf(settings.config).source === '';
    } catch {
      open = false;
    }
  });

  async function save() {
    error = '';
    try {
      const current = await setupApi.settingsLoad();
      withCamera(current.config, { source, corner });
      await setupApi.settingsSave(current.config);
      open = false;
    } catch (e) {
      error = saveErrorText(e);
    }
  }
</script>

{#if open}
  <section
    aria-labelledby="camera-prompt"
    class="border-accent bg-surface-2 rounded-card border p-5"
  >
    <h2 id="camera-prompt" class="text-fg mb-1 font-semibold">{t('camera.prompt.title')}</h2>
    <p class="text-fg-muted mb-4 text-sm">{t('camera.prompt.intro')}</p>
    <CameraChoice bind:source bind:corner hideQuestion />
    {#if error}
      <p role="alert" class="text-danger mt-3 text-sm break-words">{error}</p>
    {/if}
    <button type="button" class="btn-primary mt-4" disabled={!complete} onclick={save}>
      {t('camera.prompt.save')}
    </button>
  </section>
{/if}
