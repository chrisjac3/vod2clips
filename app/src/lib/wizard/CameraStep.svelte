<script lang="ts">
  import { onMount } from 'svelte';

  import { saveErrorText, setupApi } from '../api';
  import CameraChoice from '../camera/CameraChoice.svelte';
  import { answered, cameraOf, withCamera, type CameraSource, type Corner } from '../camera/camera';
  import Loading from '../components/Loading.svelte';
  import { t } from '../i18n/index.svelte';

  let { ready = $bindable(false) }: { ready?: boolean; busy?: boolean } = $props();

  let source = $state<CameraSource>('none');
  let corner = $state<Corner | ''>('');
  let loaded = $state(false);
  let error = $state('');

  onMount(async () => {
    try {
      const c = cameraOf((await setupApi.settingsLoad()).config);
      if (c.source) source = c.source;
      corner = c.corner;
    } catch {
      // Defaults stay; saving reports a problem.
    }
    loaded = true;
  });

  // Every change is saved, so "Next" needs nothing more than a complete answer.
  $effect(() => {
    const answer = { source, corner };
    if (!loaded || !answered(answer)) {
      ready = false;
      return;
    }
    void (async () => {
      error = '';
      try {
        const current = await setupApi.settingsLoad();
        withCamera(current.config, answer);
        await setupApi.settingsSave(current.config);
        ready = true;
      } catch (e) {
        error = saveErrorText(e);
        ready = false;
      }
    })();
  });
</script>

<p class="text-fg-muted mb-4 text-sm">{t('wizard.camera.intro')}</p>
{#if loaded}
  <CameraChoice bind:source bind:corner />
{:else}
  <Loading />
{/if}
{#if error}
  <p role="alert" class="text-danger mt-3 text-sm break-words">{error}</p>
{/if}
