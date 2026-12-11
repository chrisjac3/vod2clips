<script lang="ts">
  // How the streamer is shown and where the camera sits (#133). Used by the wizard step and by the
  // one-time question for installs that were set up before the question existed.
  import { t } from '../i18n/index.svelte';
  import { CAMERA_SOURCES, CORNERS, type CameraSource, type Corner } from './camera';

  let {
    source = $bindable<CameraSource>('none'),
    corner = $bindable<Corner | ''>(''),
    hideQuestion = false,
  }: {
    source?: CameraSource;
    corner?: Corner | '';
    /** The surrounding card already asks the question as its heading (#146). */
    hideQuestion?: boolean;
  } = $props();
</script>

<fieldset class="mb-4">
  <legend class={hideQuestion ? 'sr-only' : 'text-fg mb-2 text-sm font-medium'}>
    {t('camera.source.question')}
  </legend>
  <div class="flex flex-col gap-2">
    {#each CAMERA_SOURCES as value (value)}
      <label class="text-fg flex items-center gap-2 text-sm">
        <input type="radio" name="camera-source" {value} bind:group={source} />
        {t(`camera.source.${value}`)}
      </label>
    {/each}
  </div>
</fieldset>
{#if source !== 'none'}
  <fieldset>
    <legend class="text-fg mb-2 text-sm font-medium">{t('camera.corner.question')}</legend>
    <div class="grid w-72 grid-cols-2 gap-2">
      {#each CORNERS as value (value)}
        <label
          class="border-line text-fg flex items-center gap-2 rounded-lg border px-3 py-2 text-sm"
        >
          <input type="radio" name="camera-corner" {value} bind:group={corner} />
          {t(`camera.corner.${value}`)}
        </label>
      {/each}
    </div>
  </fieldset>
{/if}
