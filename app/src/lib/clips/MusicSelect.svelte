<script lang="ts">
  // The music of a clip: automatic, no music, or a track (#223). Shared by the review and the
  // clip editor.
  import { t } from '../i18n/index.svelte';
  import ListenButton from './ListenButton.svelte';

  let {
    music,
    noMusic = false,
    tracks,
    paths = {},
    volume = 1,
    onchange,
  }: {
    /** Track name; empty for automatic or none. */
    music: string;
    /** "No music" chosen on purpose; otherwise an empty `music` is automatic. */
    noMusic?: boolean | undefined;
    /** The tracks in the music folder. */
    tracks: string[];
    /** File of each track, for listening. */
    paths?: Record<string, string>;
    /** Listening volume, 0–1 (#321). */
    volume?: number;
    /** The new choice: a track, or none with `noMusic` telling "No music" from automatic. */
    onchange: (music: string, noMusic: boolean) => void;
  } = $props();

  const NONE = '<none>'; // no file name has "<" on Windows
  const value = $derived(music || (noMusic ? NONE : ''));
  // A track that is gone from the folder still shows as chosen
  const shown = $derived(music && !tracks.includes(music) ? [music, ...tracks] : tracks);

  function pick(next: string) {
    onchange(next === NONE ? '' : next, next === NONE);
  }
</script>

<label class="flex flex-col gap-1 text-xs">
  <span class="text-fg-muted">{t('review.field.music')}</span>
  <span class="flex items-center gap-2">
    <select class="input w-64" {value} onchange={(e) => pick(e.currentTarget.value)}>
      <option value="">{t('review.music_auto')}</option>
      <option value={NONE}>{t('review.no_music')}</option>
      {#each shown as name (name)}
        <option value={name}>{name}</option>
      {/each}
    </select>
    {#if music}
      <ListenButton name={music} path={paths[music]} {volume} />
    {/if}
  </span>
</label>
