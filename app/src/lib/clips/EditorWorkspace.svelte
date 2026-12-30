<script lang="ts">
  // Edit a finished clip and render it again: its times (#128, #172), its hook and its subtitles
  // with a live preview (#131), on a timeline with a player that plays the edit unrendered (#292).
  // The edits go into the VOD's selection, then only this clip is rendered; a deleted VOD is
  // fetched as a section only. Laid out as a workspace (#297): a large monitor, a side panel with
  // tabs, and the timeline across the full width at the bottom. It holds the edit and its undo
  // history; the tabs and the text over the video are components of their own (#305).
  import { Keyboard, Redo2, Undo2 } from '@lucide/svelte';
  import { onMount, tick, untrack, type Snippet } from 'svelte';

  import {
    assetNames,
    assetPaths,
    assetsApi,
    errorText,
    reviewApi,
    setupApi,
    vodsApi,
    type ClipItem,
    type ReviewClip,
    type ReviewWord,
    type StillRequest,
  } from '../api';
  import { previewFonts } from '../fonts.svelte';
  import { t } from '../i18n/index.svelte';
  import { toast } from '../toast.svelte';
  import { failureText } from '../vods/failure';
  import { queue } from '../vods/queue.svelte';
  import { retext, subtitleChunks, wordsText } from '../vods/review';
  import AudioTab from './AudioTab.svelte';
  import ClipMonitor from './ClipMonitor.svelte';
  import ClipTab from './ClipTab.svelte';
  import { EditHistory } from './edit/history';
  import { hookShows, type HookTimes } from './edit/hook';
  import { duckGain, speech } from './edit/mix';
  import {
    cutPauses,
    decidedEdit,
    effectsFrom,
    openPauses,
    pausesInside,
    placeEffects,
    withPauses,
  } from './edit/pauses';
  import { plannedCuts } from './edit/plan';
  import { PLATFORMS, storedPlatform, type PlatformId } from './edit/platforms';
  import { fromStored, toStored, type LookStep } from './edit/segments';
  import { duration, pieces, toOutput } from './edit/time';
  import { outputWords } from './edit/words';
  import LayoutTab from './LayoutTab.svelte';
  import PlatformSelect from './PlatformSelect.svelte';
  import SafeZone from './SafeZone.svelte';
  import ShortcutsDialog from './ShortcutsDialog.svelte';
  import TextOverlay from './TextOverlay.svelte';
  import TextTab from './TextTab.svelte';
  import TranscriptTab from './TranscriptTab.svelte';
  import TrimTimeline from './TrimTimeline.svelte';
  import { loadWaveform, type Waveform } from './edit/waveform';
  import { tooltip } from '../components/tooltip';

  let {
    clip,
    dirty = $bindable(false),
    details,
    finished,
    captionSaved,
  }: {
    clip: ClipItem;
    /** There are edits that were not sent to the renderer yet. */
    dirty?: boolean;
    /** The clip's texts and its export, shown in the Clip tab. */
    details?: Snippet;
    /** A finished video to watch in place of the live preview (#553). */
    finished?: Snippet | undefined;
    /** Resolves once the caption is saved, which goes to the same file. */
    captionSaved: () => Promise<unknown>;
  } = $props();

  const TABS = ['clip', 'layout', 'transcript', 'text', 'audio'] as const;
  type Tab = (typeof TABS)[number];
  let tab = $state<Tab>('clip');
  /** The other tabs need the clip's selection. */
  const offered = (x: Tab) => !!stored || x === 'clip' || x === 'text';
  /** Arrow keys move between the tabs, as in a tab list. */
  function tabKey(e: KeyboardEvent) {
    const shown = TABS.filter(offered);
    const by = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!by) return;
    e.preventDefault();
    tab = shown[(shown.indexOf(tab) + by + shown.length) % shown.length] ?? 'clip';
    document.getElementById(`edit-tab-${tab}`)?.focus();
  }

  // svelte-ignore state_referenced_locally (the parent keys this panel by clip)
  let start = $state(clip.start);
  // svelte-ignore state_referenced_locally
  let end = $state(clip.end);
  let limits = $state<{ min: number; max: number } | null>(null);
  let busy = $state(false);
  let error = $state('');
  /** The clip as stored in the selection, for its subtitle words. */
  let stored = $state<ReviewClip | null>(null);
  /** Ranges cut out by hand (#261); start as stored. */
  let removed = $state<[number, number][]>([]);
  /** Split points on the timeline (#301); stored only where the layout changes. */
  let splits = $state<number[]>([]);
  /** The layouts chosen for the segments (#309); start as stored. */
  let looks = $state<LookStep[]>([]);
  /** The segments selected on the timeline. */
  let selected = $state<number[]>([]);
  /** Centres of hook and subtitles moved by hand (#225); null takes the settings. */
  let hookY = $state<number | null>(null);
  /** When the hook shows (#313), in seconds of the output. */
  let hookTimes = $state<HookTimes>({ start: null, end: null });
  const storedHook = (): HookTimes => ({
    start: stored?.hook_start ?? null,
    end: stored?.hook_end ?? null,
  });
  let subtitleY = $state<number | null>(null);
  // svelte-ignore state_referenced_locally
  let hook = $state(clip.hook);
  let text = $state('');
  /** The subtitle words with their edited times; a change of the text comes on top. */
  let timed = $state.raw<ReviewWord[]>([]);
  let pipeline = $state<Record<string, unknown>>({});
  /** Where the timeline's playhead is, in VOD seconds; the previews show the moment there. */
  // svelte-ignore state_referenced_locally
  let playhead = $state(clip.start);
  let playing = $state(false);
  /** The music as chosen here (#223); starts as stored. */
  let music = $state({ name: '', none: false });
  /** The clip's own music loudness (#260); null takes the setting. */
  let musicLufs = $state<number | null>(null);
  /** A pause cut was accepted or rejected (#315): the editor's cuts are all there are. */
  let decided = $state(false);
  let rejected = $state<[number, number][]>([]);
  /** Second of the track the music starts at (#314). */
  let musicOffset = $state(0);
  let tracks = $state<string[]>([]);
  let tracksKnown = $state(false);
  let effectNames = $state<string[]>([]);
  let paths = $state<Record<string, string>>({});
  /** The sound effects as edited here (#223), in VOD seconds: they stay on their moment when the
   * clip's start moves (#440). Start as stored. */
  let placed = $state.raw<ReviewClip['sfx']>([]);
  const storedEffects = () => placeEffects($state.snapshot(stored?.sfx ?? []), stored?.start ?? 0);
  /** Those the clip plays; their times count from its start. */
  const effects = $derived(effectsFrom(placed, start));
  const setEffects = (next: ReviewClip['sfx']) => (placed = placeEffects(next, start, placed));

  const storedCuts = () => fromStored($state.snapshot(stored?.segments ?? []));

  /** Everything but the times and the hook's text as stored: on opening and on a reset. */
  function useStored() {
    useWords(stored?.words ?? []);
    removed = $state.snapshot(stored?.removed ?? []) as [number, number][];
    ({ splits, looks } = storedCuts());
    hookY = stored?.hook_y ?? null;
    hookTimes = storedHook();
    subtitleY = stored?.subtitle_y ?? null;
    music = { name: stored?.music ?? '', none: !!stored?.no_music };
    musicLufs = stored?.music_lufs ?? null;
    musicOffset = stored?.music_offset ?? 0;
    decided = !!stored?.cuts_decided;
    rejected = [];
    placed = storedEffects();
  }

  onMount(async () => {
    void previewFonts.refresh();
    assetsApi
      .list()
      .then((view) => {
        tracks = assetNames(view, 'music');
        tracksKnown = true;
        effectNames = assetNames(view, 'sfx');
        paths = assetPaths(view);
      })
      .catch(() => {}); // the stored track still shows
    try {
      pipeline = (await setupApi.settingsLoad()).config.pipeline as Record<string, unknown>;
      limits = {
        min: Number(pipeline['clip_min_seconds'] ?? 0),
        max: Number(pipeline['clip_max_seconds'] ?? 0),
      };
    } catch {
      limits = null; // the core checks the limits again
    }
    try {
      stored = (await reviewApi.load(clip.vod_id))[clip.index - 1] ?? null;
      useStored();
    } catch {
      stored = null; // the text fields stay hidden; the times can still be changed
    }
    history.reset(snapshot());
    ready = true;
  });

  // Undo and redo (#296): every edit is a snapshot; a drag or typing in one field is one step.
  const snapshot = () => ({
    start,
    end,
    removed,
    decided,
    rejected,
    splits,
    looks,
    hook,
    text,
    timed,
    hookY,
    hookTimes,
    subtitleY,
    music,
    musicLufs,
    musicOffset,
    placed,
  });
  type Snapshot = ReturnType<typeof snapshot>;
  const history = new EditHistory<Snapshot>(snapshot());
  let ready = $state(false);
  let canUndo = $state(false);
  let canRedo = $state(false);
  let panel: HTMLElement | undefined = $state();
  /** Counts pointer presses in the editor; a press is one step however far it drags. */
  let press = 0;
  let pressing = false;
  /** Typing in one text field is one step until something else changes. */
  const fieldIds = new WeakMap<Element, number>();
  let fields = 0;

  function group(): string | undefined {
    if (pressing) return `press ${press}`;
    const el = document.activeElement;
    if (!isTextField(el)) return undefined;
    if (!fieldIds.has(el)) fieldIds.set(el, ++fields);
    return `field ${fieldIds.get(el)}`;
  }

  /** The panel's own events; listened for on the window so the section stays a plain region. */
  const inPanel = (e: Event) => e.target instanceof Node && !!panel?.contains(e.target);

  function isTextField(el: Element | null | undefined): el is HTMLElement {
    if (el instanceof HTMLTextAreaElement) return true;
    return el instanceof HTMLInputElement && ['text', 'search', ''].includes(el.type);
  }

  $effect(() => {
    const now = snapshot();
    if (!ready) return;
    untrack(() => {
      history.record(now, group());
      canUndo = history.canUndo;
      canRedo = history.canRedo;
    });
  });

  function restore(s: Snapshot | null) {
    if (!s) return;
    ({
      start,
      end,
      removed,
      decided,
      rejected,
      splits,
      looks,
      hook,
      text,
      timed,
      hookY,
      hookTimes,
      subtitleY,
      music,
      musicLufs,
      musicOffset,
      placed,
    } = s);
    canUndo = history.canUndo;
    canRedo = history.canRedo;
  }

  let monitor: ClipMonitor | undefined = $state();
  $effect(() => {
    if (finished) untrack(() => monitor?.stop());
  });
  let timeline: TrimTimeline | undefined = $state();
  let shortcuts: ShortcutsDialog | undefined = $state();

  // What happens where (#304): the sound once the preview is loaded, and the chat.
  let wave = $state<Waveform | null>(null);
  let chat = $state<{ from: number; counts: number[] } | null>(null);
  let preview = $state<{ src: string; offset: number } | null>(null);
  async function showWave(src: string, offset: number) {
    preview = { src, offset };
    wave = await loadWaveform(src, offset);
  }
  onMount(() => {
    const from = Math.floor(Math.max(0, clip.start - 30));
    reviewApi
      .chatActivity(clip.vod_id, from, sourceEnd ?? clip.end + 30)
      .then((counts) => (chat = { from, counts }))
      .catch(() => {}); // the timeline works without it
  });

  // Queued from here and failed: say so, and let the same edits be rendered again
  onMount(() =>
    queue.onChanges((changes) => {
      const failed = changes.find((c) => c.partial && c.vod_id === clip.vod_id && c.error);
      if (!failed?.error || !queued) return;
      queued = '';
      error = t('clips.render_failed', { error: failureText(failed.error) });
    }),
  );

  /** Undo and redo, and the editor keys (#303): anywhere in the panel, but not in a field. */
  function shortcut(e: KeyboardEvent) {
    if (!inPanel(e) || e.defaultPrevented) return;
    const target = e.target as Element;
    const mod = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();
    if (mod && !e.altKey && (key === 'z' || key === 'y')) {
      if (isTextField(target)) return; // the field's own undo
      restore(key === 'z' && !e.shiftKey ? history.undo() : history.redo());
    } else if (target.closest('input, textarea, select, [contenteditable="true"]')) {
      return;
    } else if (timeline?.key(e)) {
      // a timeline key
    } else if (mod || e.altKey) {
      return;
    } else if (finished && [' ', 'j', 'k', 'l'].includes(key)) {
      return; // the live preview is out of sight
    } else if (key === ' ') {
      monitor?.toggle();
    } else if (key === 'l') {
      monitor?.forward();
    } else if (key === 'k') {
      monitor?.stop();
    } else if (key === 'j') {
      monitor?.stop();
      playhead = Math.max(0, clip.start - 30, playhead - 1);
    } else if (e.key === '?') {
      shortcuts?.open();
    } else {
      return;
    }
    e.preventDefault();
  }

  const subtitles = $derived((pipeline['subtitles'] ?? {}) as Record<string, unknown>);
  const title = $derived((pipeline['title_overlay'] ?? {}) as Record<string, unknown>);
  const words = $derived(text === wordsText(timed) ? timed : retext(timed, text, start, end));
  const perChunk = $derived(Math.max(1, Number(subtitles['words_per_chunk'] ?? 2)));
  const chunks = $derived(subtitleChunks(words, perChunk));
  /** The part of the subtitles at the playhead, else the last one before it. */
  const shownChunk = $derived(
    chunks.reduce((n, c, i) => ((c[0]?.start ?? 0) <= playhead ? i : n), 0),
  );
  /** Between parts, the Text tab still shows the last one while paused, to place it (#305). */
  const placedChunk = $derived(tab === 'text' && !playing ? (chunks[shownChunk] ?? []) : []);
  const defaultLufs = $derived(
    Number(((pipeline['audio'] ?? {}) as Record<string, unknown>)['music_lufs'] ?? -30),
  );
  /** The music loudness as a player volume, for the monitor and for listening (#321). */
  const musicVolume = $derived(Math.min(1, 10 ** (((musicLufs ?? defaultLufs) + 14) / 20)));
  const audioConfig = $derived((pipeline['audio'] ?? {}) as Record<string, unknown>);
  /** The clip's track is gone from the music folder: the render goes on without it. */
  const musicGone = $derived(
    tracksKnown && !!music.name && audioConfig['music'] !== false && !tracks.includes(music.name),
  );
  const musicChanged = $derived(
    !!stored &&
      (music.name !== (stored.music ?? '') ||
        music.none !== !!stored.no_music ||
        musicOffset !== (stored.music_offset ?? 0) ||
        musicLufs !== (stored.music_lufs ?? null)),
  );
  const sfxChanged = $derived(
    !!stored && JSON.stringify(placed) !== JSON.stringify(storedEffects()),
  );
  const wordsChanged = $derived(
    !!stored && JSON.stringify(words) !== JSON.stringify(stored.words ?? []),
  );

  const round1 = (x: number) => Math.round(x * 10) / 10;
  const length = $derived(round1(end - start));
  /** The cuts inside the clip, as the app stores them. */
  const cutsInside = $derived(
    removed
      .map(([a, b]) => [Math.max(a, start), Math.min(b, end)] as [number, number])
      .filter(([a, b]) => b - a >= 0.2),
  );
  /** What the core cuts out by itself (#308), as suggestions (#315); none with pause cuts off or
   * decided before. */
  const pauseCuts = $derived.by(() => {
    const on = ((pipeline['cuts'] ?? {}) as Record<string, unknown>)['enabled'] === true;
    if (!on || !stored || stored.cuts_decided) return [];
    const all = stored.pause_cuts ?? [];
    const planned = decided
      ? pausesInside(all, stored.end, start, end)
      : plannedCuts(all, stored, start, end);
    return openPauses(planned, removed, rejected);
  });
  /** What the output plays, and how far into it the playhead is. */
  const kept = $derived(pieces(start, end, [...cutsInside, ...pauseCuts]));
  /** The words as the output has them: the render puts them together after the cuts. */
  const inOutput = $derived(outputWords(words, kept));
  /** The part shown in the live preview: none between parts. */
  const liveChunk = $derived.by(() => {
    if (playhead < start || playhead > end) return undefined;
    const at = toOutput(kept, playhead);
    // A part stays a little after its last word, but only until the next one starts
    return subtitleChunks(inOutput, perChunk)
      .filter((c) => at >= (c[0]?.start ?? 0) && at < (c.at(-1)?.end ?? 0) + 0.15)
      .at(-1);
  });
  /** The word of that part the render highlights: until the next one starts. */
  const spokenWord = $derived.by(() => {
    if (!liveChunk) return undefined;
    const at = toOutput(kept, playhead);
    return liveChunk.reduce((n, w, i) => (w.start <= at ? i : n), 0);
  });
  /** The length as rendered: the core cuts the pauses still open, too. */
  const cutLength = $derived(round1(duration(kept)));
  /** When someone speaks, for the ducking (#314). */
  const spoken = $derived(speech(words, kept));
  /** The effects for the monitor, in seconds of the output; one inside a cut is not heard. */
  const heard = $derived(
    effects.flatMap((e) => {
      const file = paths[e.file];
      const vod = start + e.at;
      if (!file || !kept.some(([a, b]) => vod >= a && vod <= b)) return [];
      return [{ at: toOutput(kept, vod), file }];
    }),
  );
  const hookNow = $derived(hookShows(hookTimes, toOutput(kept, playhead)));
  const heightsChanged = $derived(
    !!stored && (hookY !== (stored.hook_y ?? null) || subtitleY !== (stored.subtitle_y ?? null)),
  );
  const hookChanged = $derived(
    !!stored && JSON.stringify(hookTimes) !== JSON.stringify(storedHook()),
  );
  const removedChanged = $derived(
    !!stored && JSON.stringify(cutsInside) !== JSON.stringify(stored.removed ?? []),
  );
  const pausesChanged = $derived(!!stored && decided !== !!stored.cuts_decided);
  const looksChanged = $derived(JSON.stringify(looks) !== JSON.stringify(storedCuts().looks));
  const changed = $derived(
    start !== clip.start ||
      end !== clip.end ||
      hook.trim() !== clip.hook.trim() ||
      wordsChanged ||
      musicChanged ||
      sfxChanged ||
      removedChanged ||
      pausesChanged ||
      looksChanged ||
      hookChanged ||
      heightsChanged,
  );
  /** The edits as text, to tell whether they are the ones already queued. */
  const edits = $derived(
    JSON.stringify([
      start,
      end,
      hook.trim(),
      words,
      music,
      musicLufs,
      musicOffset,
      effects,
      cutsInside,
      decided,
      rejected,
      looks,
      hookY,
      hookTimes,
      subtitleY,
    ]),
  );
  let queued = $state('');
  $effect(() => {
    dirty = changed && edits !== queued;
  });
  /** A Twitch clip can only be shortened (#237): its own length, else the rendered end. */
  const sourceEnd = $derived(
    clip.source === 'twitch_clip' ? (stored?.source_seconds ?? clip.end) : undefined,
  );
  const problem = $derived.by(() => {
    if (start < 0 || end <= start) return t('clips.trim.order');
    if (sourceEnd !== undefined && end > sourceEnd + 0.01)
      return t('clips.trim.source', { max: sourceEnd });
    // A Twitch clip may be shorter than the minimum length from the start
    if (limits?.min && sourceEnd === undefined && length < limits.min)
      return t('clips.trim.short', { min: limits.min });
    if (effects.some((s) => s.at >= length)) return t('clips.trim.sfx_outside');
    if ((hookTimes.start ?? 0) >= duration(kept)) return t('clips.hook.outside');
    return '';
  });
  /** Longer than the automatic selection's limit is allowed by hand (#227): only a note. */
  const note = $derived(
    limits?.max && cutLength > limits.max ? t('clips.trim.long', { max: limits.max }) : '',
  );
  /** Where the clip will be posted (#326): only shows its safe zone and length limit. */
  let platform = $state<PlatformId | ''>(storedPlatform());
  const tooLong = $derived.by(() => {
    if (!platform || duration(kept) <= PLATFORMS[platform].max) return '';
    const { name, max } = PLATFORMS[platform];
    return t('clips.platform.long', { name, max });
  });

  /** Cuts out pauses the core suggests, or keeps them in the clip (#315). */
  function decidePauses(pauses: [number, number][], cut: boolean) {
    decided = true;
    if (cut) ({ start, end, removed } = cutPauses({ start, end, removed }, pauses));
    else rejected = withPauses(rejected, pauses);
  }

  /** The frame at the playhead as the render makes it, with the edits as they are (#316). */
  const still = $derived.by(() => {
    if (!stored) return undefined;
    const request = {
      out: toOutput(kept, playhead),
      duration: duration(kept),
      clip: {
        overlay: hook.trim(),
        hook_y: hookY,
        hook_start: hookTimes.start,
        hook_end: hookTimes.end,
        subtitle_y: subtitleY,
      },
      words: inOutput,
    };
    const at = playhead;
    return (shown: Pick<StillRequest, 'layout' | 'params'>) =>
      reviewApi.still(clip.vod_id, clip.index, at, { ...request, ...shown });
  });

  function useWords(next: ReviewWord[]) {
    timed = next;
    text = wordsText(next);
  }

  /** A word clicked on the subtitle track: its times in the Text tab. */
  async function openWord(i: number) {
    playhead = words[i]?.start ?? playhead;
    tab = 'text';
    await tick();
    document.querySelector<HTMLInputElement>(`#edit-panel [data-word="${i}"]`)?.focus();
  }

  async function renderAgain() {
    busy = true;
    error = '';
    const sent = edits;
    try {
      await captionSaved();
      const clips = await reviewApi.load(clip.vod_id);
      const c = clips[clip.index - 1];
      if (!c) throw new Error(t('clips.trim.gone'));
      if (start !== clip.start || end !== clip.end) c.cut_seconds = null;
      if (wordsChanged) {
        c.words = words;
        c.words_edited = true;
      }
      c.start = start;
      c.end = end;
      c.hook = hook.trim();
      if (musicChanged) {
        c.music = music.name;
        c.no_music = music.none;
        c.music_lufs = musicLufs;
        c.music_offset = musicOffset || null;
      }
      // Always: an earlier render from this editor may have stored them shifted (#315)
      if (stored) c.sfx = effects;
      if (heightsChanged) {
        c.hook_y = hookY;
        c.subtitle_y = subtitleY;
      }
      if (hookChanged) {
        c.hook_start = hookTimes.start;
        c.hook_end = hookTimes.end;
      }
      if (removedChanged) c.removed = $state.snapshot(cutsInside) as [number, number][];
      c.cuts_decided = decided;
      // Without a chosen layout or decided pauses the times say it all (#306)
      const edit = { start, end, removed, splits, looks };
      c.segments =
        looks.length || decided ? toStored(decided ? decidedEdit(edit, pauseCuts) : edit) : [];
      const [first, last] = [c.segments[0], c.segments.at(-1)];
      if (first && last) {
        // A cut at the clip's edge moves the edge, and the effects count from the start
        c.sfx = effectsFrom(placed, first.start);
        [c.start, c.end] = [first.start, last.end];
      }
      await reviewApi.save(clip.vod_id, clips);
      await vodsApi.renderClips(clip.vod_id, [clip.index]);
      queued = sent;
      toast(t('clips.trim.queued'));
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window
  onkeydown={shortcut}
  onpointerdowncapture={(e) => {
    if (!inPanel(e)) return;
    press += 1;
    pressing = true;
  }}
  onpointerup={() => (pressing = false)}
  onpointercancel={() => (pressing = false)}
/>

<section
  bind:this={panel}
  aria-labelledby="trim-title"
  class="workspace grid h-full min-h-0 gap-x-5 gap-y-3 p-4"
>
  <h3 id="trim-title" class="sr-only">{t('clips.edit.title')}</h3>
  {#if finished}
    <div class="min-h-0" style:grid-area="monitor">{@render finished()}</div>
  {/if}
  <!-- Only hidden meanwhile: it keeps the loaded section -->
  <div class="min-h-0" hidden={!!finished} style:grid-area="monitor">
    <ClipMonitor
      bind:this={monitor}
      onsource={showWave}
      vodId={clip.vod_id}
      index={clip.index}
      {start}
      {end}
      cuts={[...cutsInside, ...pauseCuts]}
      plan={stored?.layout_plan ?? []}
      {looks}
      range={{ from: Math.max(0, clip.start - 30), to: sourceEnd ?? clip.end + 30 }}
      {pipeline}
      music={music.none ? null : (paths[music.name] ?? null)}
      volume={musicVolume}
      {musicOffset}
      duck={(out) => (audioConfig['ducking'] === false ? 1 : duckGain(spoken, out))}
      effects={heard}
      effectVolume={Number(audioConfig['sfx_volume'] ?? 0.8)}
      bind:playhead
      bind:playing
      onstill={still}
    >
      <TextOverlay
        {pipeline}
        hook={hookNow ? hook.trim() : ''}
        subtitle={wordsText(liveChunk ?? placedChunk)}
        spoken={spokenWord}
        faded={!liveChunk}
        bind:hookY
        bind:subtitleY
        movable={!!stored}
      />
      {#if platform}<SafeZone {platform} />{/if}
    </ClipMonitor>
  </div>

  <div class="flex min-w-0 flex-col gap-2" style:grid-area="timeline">
    <div class="flex flex-wrap items-center gap-2 text-xs">
      <button
        type="button"
        class="btn-secondary px-2"
        aria-label={t('clips.edit.undo')}
        {@attach tooltip(t('clips.edit.undo_keys'))}
        disabled={!canUndo}
        onclick={() => restore(history.undo())}
      >
        <Undo2 size={14} aria-hidden="true" />
      </button>
      <button
        type="button"
        class="btn-secondary px-2"
        aria-label={t('clips.edit.redo')}
        {@attach tooltip(t('clips.edit.redo_keys'))}
        disabled={!canRedo}
        onclick={() => restore(history.redo())}
      >
        <Redo2 size={14} aria-hidden="true" />
      </button>
      <button
        type="button"
        class="btn-secondary px-2"
        aria-label={t('clips.keys.title')}
        {@attach tooltip(t('clips.keys.button'))}
        onclick={() => shortcuts?.open()}
      >
        <Keyboard size={14} aria-hidden="true" />
      </button>
      <span class="text-fg-muted tabular-nums">
        {cutLength < length
          ? t('clips.trim.length_cut', { s: length, cut: cutLength })
          : t('clips.trim.length', { s: length })}
      </span>
      {#if problem}
        <p role="alert" class="text-danger">{problem}</p>
      {:else if note}
        <p class="text-fg-muted">{note}</p>
      {/if}
      <label class="flex items-center gap-1">
        {t('clips.platform.label')}
        <PlatformSelect bind:value={platform} />
      </label>
      {#if tooLong}
        <p role="status" class="text-danger">{tooLong}</p>
      {/if}
      {#if musicGone}
        <p class="text-danger">
          {t('clips.music.gone', { name: music.name, tab: t('clips.edit.tab.audio') })}
        </p>
      {/if}
      <span class="ml-auto"></span>
      {#if error}
        <p role="alert" class="text-danger break-words">{error}</p>
      {/if}
      {#if changed}
        <button
          type="button"
          class="btn-secondary"
          onclick={() => {
            start = clip.start;
            end = clip.end;
            hook = clip.hook;
            useStored();
          }}
        >
          {t('clips.trim.reset')}
        </button>
      {/if}
      <button
        type="button"
        class="btn-primary"
        disabled={!changed || !!problem || busy}
        onclick={renderAgain}
      >
        {t('clips.trim.render')}
      </button>
    </div>
    <TrimTimeline
      bind:this={timeline}
      bind:start
      bind:end
      bind:removed
      bind:splits
      bind:looks
      bind:selected
      bind:playhead
      marks={words.flatMap((w) => [w.start, w.end])}
      original={clip}
      length={sourceEnd}
      invalid={!!problem}
      hook={stored && title['enabled'] !== false ? hook.trim() : ''}
      {hookTimes}
      onhook={(times) => (hookTimes = times)}
      {kept}
      pauses={pauseCuts}
      onpauses={decidePauses}
      {chunks}
      onwords={useWords}
      onopen={openWord}
      music={music.none ? '' : music.name}
      musicOffset={stored && music.name ? musicOffset : null}
      ducking={audioConfig['ducking'] !== false}
      onoffset={(offset) => (musicOffset = offset)}
      {effects}
      oneffects={setEffects}
      {wave}
      {chat}
      {preview}
    />
  </div>

  <div class="flex min-h-0 min-w-0 flex-col" style:grid-area="panel">
    <div
      role="tablist"
      aria-label={t('clips.edit.tabs')}
      class="border-line flex gap-1 border-b"
      tabindex="-1"
      onkeydown={tabKey}
    >
      {#each TABS as name (name)}
        {#if offered(name)}
          <button
            type="button"
            role="tab"
            id="edit-tab-{name}"
            aria-selected={tab === name}
            aria-controls="edit-panel"
            tabindex={tab === name ? 0 : -1}
            class="hit-left-1 -mb-px border-b-2 px-3 py-1.5 text-sm {tab === name
              ? 'border-accent text-fg'
              : 'text-fg-muted hover:text-fg border-transparent'}"
            onclick={() => (tab = name)}
          >
            {t(`clips.edit.tab.${name}`)}
          </button>
        {/if}
      {/each}
    </div>
    <div
      role="tabpanel"
      id="edit-panel"
      aria-labelledby="edit-tab-{tab}"
      class="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto pt-4 pr-1"
    >
      {#if tab === 'clip'}
        <ClipTab bind:start bind:end twitchClip={sourceEnd !== undefined} {details} />
      {:else if tab === 'layout'}
        <LayoutTab
          edit={{ start, end, removed, splits, looks }}
          bind:looks
          {selected}
          {playhead}
          plan={stored?.layout_plan ?? []}
          {pipeline}
          {preview}
        />
      {:else if tab === 'transcript'}
        <TranscriptTab
          edit={{ start, end, removed, splits, looks }}
          {words}
          language={String(pipeline['language'] ?? '')}
          bind:playhead
          onedit={(e) => {
            ({ start, end, removed, splits } = e);
            looks = e.looks ?? [];
          }}
        />
      {:else if tab === 'text'}
        <TextTab
          bind:hook
          bind:text
          bind:timed
          bind:hookY
          bind:hookTimes
          bind:subtitleY
          bind:playhead
          {start}
          {end}
          {words}
          {chunks}
          {shownChunk}
          editable={!!stored}
          hookOff={title['enabled'] === false}
          subtitlesOff={subtitles['enabled'] === false}
        />
      {:else if stored}
        <AudioTab
          bind:music
          bind:musicLufs
          bind:musicOffset
          addAt={Math.max(0, Math.round((Math.min(playhead, end - 0.05) - start) * 100) / 100)}
          bind:effects={() => effects, setEffects}
          {defaultLufs}
          {musicVolume}
          {tracks}
          {effectNames}
          {paths}
        />
      {/if}
    </div>
  </div>
</section>

<ShortcutsDialog bind:this={shortcuts} />

<style>
  .workspace {
    grid-template-columns: auto minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr) auto;
    grid-template-areas:
      'monitor panel'
      'timeline timeline';
  }
</style>
