<script lang="ts">
  // The part of the picture a platform does not cover (#326), over a preview of the 1080×1920 frame.
  import { t } from '../i18n/index.svelte';
  import { H, W } from './edit/layout';
  import { PLATFORMS, safeZone, type PlatformId } from './edit/platforms';

  let {
    platform,
    width = 216,
  }: { platform: PlatformId; /** Of the preview, in px. */ width?: number } = $props();

  const zone = $derived(safeZone(PLATFORMS[platform].margins).map((v) => (v * width) / W));
</script>

<div
  class="pointer-events-none absolute top-0 left-0 overflow-hidden rounded-lg"
  style:width="{width}px"
  style:height="{(width * H) / W}px"
>
  <div
    role="img"
    aria-label={t('clips.platform.zone', { name: PLATFORMS[platform].name })}
    class="absolute rounded-sm border border-dashed border-white/80"
    style:left="{zone[0]}px"
    style:top="{zone[1]}px"
    style:width="{zone[2]}px"
    style:height="{zone[3]}px"
    style:box-shadow="0 0 0 {width * 2}px rgb(220 38 38 / 25%)"
  ></div>
</div>
