<script lang="ts">
  import { onDestroy, onMount } from 'svelte';

  import { convertFileSrc } from '@tauri-apps/api/core';

  import {
    assetsApi,
    errorText,
    fontsApi,
    scheduleApi,
    setupApi,
    type AssetFile,
    type Config,
    type FieldError,
    type InstalledFont,
    type SaveError,
  } from '../api';
  import { t as translate } from '../i18n/index.svelte';
  import { en, type MessageKey } from '../i18n/messages';
  import { wizard } from '../wizard/state.svelte';
  import {
    GROUPS,
    APP_DEFAULTS,
    assToHex,
    belongsTo,
    getPath,
    hexToAss,
    numberProblem,
    setPath,
    type Field,
    type Group,
  } from './fields';
  import FontPicker from './FontPicker.svelte';
  import HookPreview from './HookPreview.svelte';
  import SubtitlePreview from './SubtitlePreview.svelte';

  /** Keys built from field paths; the test checks that every one exists. */
  const t = (key: string, vars: Record<string, string | number> = {}) =>
    translate(key as MessageKey, vars);

  let draft = $state<Config | null>(null);
  let baseline = $state('');
  let defaults = $state<Config['pipeline'] | null>(null);
  /** Text as typed in number and list fields, so half-typed values can be shown. */
  let raw = $state<Record<string, string>>({});
  /** Typed numbers that are not allowed (checked here, before the backend sees them). */
  let local = $state<Record<string, { key: string; values?: Record<string, number> }>>({});
  let problems = $state<FieldError[]>([]);
  let error = $state('');
  let notice = $state('');
  let saving = $state(false);
  /** The original pipeline's scheduled task exists (asked before turning the daily check on). */
  let legacyTask = $state(false);
  let confirmLegacy = $state(false);

  /** A translated option label when there is one (`settings.<path>.option.<value>`). */
  function optionLabel(path: string, option: string): string {
    const key = `settings.${path}.option.${option}`;
    return key in en ? t(key) : option;
  }

  /** The description of the chosen option; a value set by hand in the settings file has none. */
  function about(prefix: string, option: string): string {
    const key = `${prefix}.${option}`;
    return key in en ? t(key) : t(`${prefix}.custom`);
  }

  const dirty = $derived(draft !== null && JSON.stringify(draft) !== baseline);
  const localCount = $derived(Object.keys(local).length);
  const allFields = GROUPS.flatMap((g) => g.fields);
  /** Problems no field shows (e.g. the facecam rectangle as a whole). */
  const loose = $derived(problems.filter((p) => !allFields.some((f) => belongsTo(p.path, f))));

  function without<T>(record: Record<string, T>, key: string): Record<string, T> {
    return Object.fromEntries(Object.entries(record).filter(([k]) => k !== key));
  }

  const id = (path: string) => `set-${path.replaceAll('.', '-')}`;
  const value = (path: string) => (draft ? getPath(draft, path) : undefined);
  const fieldProblem = (f: Field) => problems.find((p) => belongsTo(p.path, f))?.message ?? null;

  function set(path: string, next: unknown) {
    if (draft) setPath(draft as unknown as Record<string, unknown>, path, next);
    notice = '';
  }

  /** Fonts in the assets, for the subtitle font choice and the preview. */
  let fonts = $state<AssetFile[]>([]);
  /** CSS family under which each font file was loaded, by path. */
  let loaded = $state<Record<string, string>>({});
  const families = $derived([
    ...new Set(fonts.map((f) => f.family).filter((f): f is string => Boolean(f))),
  ]);
  const subtitles = $derived(
    (draft ? getPath(draft, 'pipeline.subtitles') : {}) as Record<string, unknown>,
  );
  const titleOverlay = $derived(
    ((draft ? getPath(draft, 'pipeline.title_overlay') : null) ?? {}) as Record<string, unknown>,
  );
  /** Fonts installed on the computer (#162). */
  let installedFonts = $state<InstalledFont[]>([]);
  const installedFamilies = $derived(installedFonts.map((f) => f.family));
  type FontRef = { family: string; path: string };

  /** The file of a family as the core finds it: the assets first, then the installed fonts. */
  function fontFile(family: string): FontRef | null {
    const key = family.toLocaleLowerCase();
    if (!key) return null;
    const own = fonts.find((f) => f.family?.toLocaleLowerCase() === key);
    if (own) return { family: own.family ?? family, path: own.path };
    return installedFonts.find((f) => f.family.toLocaleLowerCase() === key) ?? null;
  }

  const subtitleFont = $derived(fontFile(String(subtitles['font'] ?? '')));
  /** The chosen hook font, else the first font file directly in the fonts folder, as the core. */
  const hookFont = $derived.by((): FontRef | null => {
    const chosen = fontFile(String(titleOverlay['font'] ?? ''));
    const first = fonts.find((f) => !f.name.includes('/'));
    return chosen ?? (first ? { family: first.family ?? first.name, path: first.path } : null);
  });

  /** Font files being loaded; not state, only a guard against loading twice. */
  const pending: string[] = [];
  /** Load a font file into the webview for the previews, once. */
  async function useFont(path: string) {
    if (typeof FontFace === 'undefined' || loaded[path] || pending.includes(path)) return;
    pending.push(path);
    const family = `preview-font-${pending.length}`;
    try {
      document.fonts.add(await new FontFace(family, `url("${convertFileSrc(path)}")`).load());
      loaded[path] = family;
    } catch {
      // not loadable in the webview; the preview uses the fallback
    }
  }

  $effect(() => {
    for (const font of [subtitleFont, hookFont]) if (font) void useFont(font.path);
  });

  async function loadFonts() {
    const [own, system] = await Promise.all([
      assetsApi.list().catch(() => null),
      fontsApi.installed().catch(() => []),
    ]);
    // Without them the previews fall back to a system font
    fonts = own ? own.files.filter((f) => f.kind === 'font' && !f.problem) : [];
    installedFonts = system;
  }

  async function load() {
    try {
      const [settings, defs] = await Promise.all([
        setupApi.settingsLoad(),
        setupApi.settingsDefaults(),
      ]);
      draft = settings.config;
      baseline = JSON.stringify(settings.config);
      defaults = defs;
      legacyTask = await scheduleApi.status().then(
        (s) => s.legacy_task,
        () => false,
      );
      problems = settings.problems;
      raw = {};
      local = {};
      error = '';
    } catch (e) {
      error = errorText(e);
    }
  }

  // Check the settings as they are typed (debounced); the backend knows the rules across fields.
  let timer: ReturnType<typeof setTimeout> | undefined;
  let checked = 0;
  $effect(() => {
    if (!draft) return;
    const snapshot = $state.snapshot(draft) as Config;
    clearTimeout(timer);
    timer = setTimeout(async () => {
      const ticket = ++checked;
      try {
        const found = await setupApi.settingsValidate(snapshot);
        if (ticket === checked) problems = found;
      } catch (e) {
        if (ticket === checked) error = errorText(e);
      }
    }, 300);
  });
  onDestroy(() => clearTimeout(timer));

  function onNumber(f: Field, text: string) {
    raw[f.path] = text;
    const problem = numberProblem(f, text);
    if (problem) {
      local[f.path] = problem;
    } else {
      local = without(local, f.path);
      set(f.path, Number(text));
    }
  }

  function onList(f: Field, text: string) {
    raw[f.path] = text;
    set(
      f.path,
      text
        .split('\n')
        .map((line) => line.trim())
        .filter(Boolean),
    );
  }

  function forget(path: string) {
    raw = without(raw, path);
    local = without(local, path);
  }

  function resetGroup(group: Group) {
    if (!defaults) return;
    for (const f of group.fields) {
      const fallback = f.path.startsWith('app.')
        ? (APP_DEFAULTS[f.path] ?? '')
        : getPath({ pipeline: defaults }, f.path);
      set(f.path, structuredClone(fallback));
      forget(f.path);
    }
    notice = t('settings.reset_done', { group: t(`settings.group.${group.id}`) });
  }

  async function pickFolder(f: Field) {
    try {
      const folder = await setupApi.pickFolder();
      if (folder) set(f.path, folder);
    } catch (e) {
      error = errorText(e);
    }
  }

  /** Turning the daily check on while the original task exists needs a yes first. */
  function needsLegacyConfirm(): boolean {
    if (!draft || !legacyTask) return false;
    const before = (JSON.parse(baseline) as Config).app.daily_check ?? 'off';
    const after = draft.app.daily_check ?? 'off';
    return after !== 'off' && after !== before;
  }

  async function save(confirmed = false) {
    if (!draft || localCount) return;
    if (!confirmed && needsLegacyConfirm()) {
      confirmLegacy = true;
      return;
    }
    confirmLegacy = false;
    saving = true;
    try {
      const saved = await setupApi.settingsSave($state.snapshot(draft) as Config);
      draft = saved.config;
      baseline = JSON.stringify(saved.config);
      problems = saved.problems;
      raw = {};
      error = '';
      notice = t('settings.saved');
    } catch (e) {
      const failure = e as SaveError;
      if (failure?.kind === 'invalid') {
        problems = failure.problems;
        error = t('settings.invalid');
      } else {
        error = failure?.kind === 'other' ? failure.message : errorText(e);
      }
    } finally {
      saving = false;
    }
  }

  function discard() {
    draft = JSON.parse(baseline) as Config;
    raw = {};
    local = {};
    notice = '';
    error = '';
  }

  function jump(group: Group) {
    const heading = document.getElementById(`group-${group.id}`);
    heading?.scrollIntoView({ block: 'start' });
    heading?.focus();
  }

  onMount(() => {
    void load();
    void loadFonts();
  });
</script>

{#snippet field(f: Field)}
  {@const problem = local[f.path]
    ? t(local[f.path]?.key ?? '', local[f.path]?.values ?? {})
    : fieldProblem(f)}
  {@const describedBy = `${id(f.path)}-help${f.type === 'select' && f.about ? ` ${id(f.path)}-about` : ''}${problem ? ` ${id(f.path)}-err` : ''}`}
  <div class="grid grid-cols-[minmax(0,16rem)_minmax(0,1fr)] items-start gap-x-6 gap-y-1 py-3">
    {#if f.type === 'bool'}
      <span class="text-fg pt-0.5 text-sm" id="{id(f.path)}-label">{t(`settings.${f.path}`)}</span>
      <label class="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          id={id(f.path)}
          class="accent-accent"
          checked={value(f.path) === true}
          aria-labelledby="{id(f.path)}-label"
          aria-describedby={describedBy}
          onchange={(e) => set(f.path, e.currentTarget.checked)}
        />
        <span class="text-fg-muted">
          {value(f.path) === true ? t('settings.on') : t('settings.off')}
        </span>
      </label>
    {:else}
      <label class="text-fg pt-2 text-sm" for={id(f.path)}>{t(`settings.${f.path}`)}</label>
      <div class="flex items-center gap-2">
        {#if f.type === 'int' || f.type === 'float'}
          <input
            type="number"
            id={id(f.path)}
            class="input w-36"
            value={raw[f.path] ?? String(value(f.path) ?? '')}
            min={f.min}
            max={f.max}
            step={f.type === 'float' ? f.step : 1}
            aria-invalid={problem ? true : undefined}
            aria-describedby={describedBy}
            oninput={(e) => onNumber(f, e.currentTarget.value)}
          />
          {#if f.unit}<span class="text-fg-muted text-sm">{f.unit}</span>{/if}
        {:else if f.type === 'select'}
          {@const current = String(value(f.path) ?? '')}
          <select
            id={id(f.path)}
            class="input {f.recommended ? 'w-64' : 'w-48'}"
            value={current}
            aria-invalid={problem ? true : undefined}
            aria-describedby={describedBy}
            onchange={(e) => set(f.path, e.currentTarget.value)}
          >
            {#each [...new Set([...f.options, current])].filter(Boolean) as option (option)}
              <option value={option}>
                {option === f.recommended
                  ? t('settings.recommended', { option: optionLabel(f.path, option) })
                  : optionLabel(f.path, option)}
              </option>
            {/each}
          </select>
        {:else if f.type === 'list'}
          <textarea
            id={id(f.path)}
            class="input min-h-24 w-full font-mono text-xs"
            value={raw[f.path] ?? ((value(f.path) as string[] | undefined) ?? []).join('\n')}
            aria-invalid={problem ? true : undefined}
            aria-describedby={describedBy}
            oninput={(e) => onList(f, e.currentTarget.value)}></textarea>
        {:else if f.type === 'color'}
          {@const ass = String(value(f.path) ?? '&H00FFFFFF')}
          <input
            type="color"
            id={id(f.path)}
            class="h-9 w-14 cursor-pointer rounded border-0 bg-transparent"
            value={assToHex(ass)}
            aria-invalid={problem ? true : undefined}
            aria-describedby={describedBy}
            oninput={(e) => set(f.path, hexToAss(e.currentTarget.value, ass))}
          />
          <code class="text-fg-muted text-xs">{ass}</code>
        {:else if f.type === 'font'}
          <FontPicker
            id={id(f.path)}
            value={String(value(f.path) ?? '')}
            mine={families}
            installed={installedFamilies}
            autoLabel={f.auto ? t('settings.fonts.auto') : null}
            {describedBy}
            invalid={!!problem}
            onchange={(family) => set(f.path, family)}
          />
        {:else if f.type === 'folder'}
          {@const folder = String(value(f.path) ?? '')}
          <input
            id={id(f.path)}
            class="input w-full"
            readonly
            value={folder}
            placeholder={t('settings.default_folder')}
            aria-describedby={describedBy}
          />
          <button type="button" class="btn-secondary shrink-0" onclick={() => pickFolder(f)}>
            {t('settings.choose')}
          </button>
          {#if folder}
            <button type="button" class="btn-secondary shrink-0" onclick={() => set(f.path, '')}>
              {t('settings.use_default')}
            </button>
          {/if}
        {:else if f.type === 'time'}
          <input
            id={id(f.path)}
            type="time"
            class="input w-32"
            value={String(value(f.path) ?? '')}
            aria-invalid={problem ? true : undefined}
            aria-describedby={describedBy}
            oninput={(e) => set(f.path, e.currentTarget.value)}
          />
        {:else}
          <input
            id={id(f.path)}
            class="input w-full max-w-md"
            value={String(value(f.path) ?? '')}
            aria-invalid={problem ? true : undefined}
            aria-describedby={describedBy}
            oninput={(e) => set(f.path, e.currentTarget.value)}
          />
        {/if}
      </div>
    {/if}
    <p id="{id(f.path)}-help" class="text-fg-muted col-start-2 text-xs">
      {t(`settings.${f.path}.help`)}
    </p>
    {#if f.type === 'select' && f.about}
      <p id="{id(f.path)}-about" class="text-fg col-start-2 text-xs">
        {about(f.about, String(value(f.path) ?? ''))}
      </p>
    {/if}
    {#if problem}
      <p id="{id(f.path)}-err" class="text-danger col-start-2 text-xs">{problem}</p>
    {/if}
  </div>
{/snippet}

<div class="-mt-14 mb-6 flex justify-end">
  <button type="button" class="btn-secondary" onclick={() => wizard.restart()}>
    {t('view.settings.wizard')}
  </button>
</div>

{#if error}
  <p role="alert" class="text-danger mb-4 text-sm break-words">{error}</p>
{/if}

{#if draft}
  <div class="flex gap-8 pb-8">
    <nav aria-label={t('settings.groups')} class="sticky top-0 w-44 shrink-0 self-start">
      <ul class="flex flex-col gap-0.5 text-sm">
        {#each GROUPS as group (group.id)}
          {@const count =
            problems.filter((p) => group.fields.some((f) => belongsTo(p.path, f))).length +
            group.fields.filter((f) => local[f.path]).length}
          <li>
            <button
              type="button"
              class="text-fg-muted hover:text-fg hover:bg-surface-2 flex w-full justify-between rounded px-2 py-1 text-left"
              onclick={() => jump(group)}
            >
              {t(`settings.group.${group.id}`)}
              {#if count}
                <span
                  class="text-danger tabular-nums"
                  aria-label={t('settings.problems', { n: count })}
                >
                  {count}
                </span>
              {/if}
            </button>
          </li>
        {/each}
      </ul>
    </nav>

    <div class="flex min-w-0 flex-1 flex-col gap-8">
      {#if loose.length}
        <ul class="text-danger text-sm">
          {#each loose as p (p.path)}
            <li>{p.path}: {p.message}</li>
          {/each}
        </ul>
      {/if}
      {#each GROUPS as group (group.id)}
        <section aria-labelledby="group-{group.id}">
          <div class="border-line flex items-center justify-between border-b pb-2">
            <h2 id="group-{group.id}" tabindex="-1" class="text-fg text-base font-medium">
              {t(`settings.group.${group.id}`)}
            </h2>
            <button
              type="button"
              class="text-fg-muted hover:text-fg text-xs underline-offset-2 hover:underline"
              onclick={() => resetGroup(group)}
            >
              {t('settings.reset', { group: t(`settings.group.${group.id}`) })}
            </button>
          </div>
          <p class="text-fg-muted mt-2 text-sm">{t(`settings.group.${group.id}.help`)}</p>
          {#if group.id === 'subtitles'}
            <div class="mt-4 flex items-start gap-6">
              <SubtitlePreview
                {subtitles}
                splitHeight={Number(value('pipeline.split_cam_height') ?? 620)}
                family={subtitleFont ? (loaded[subtitleFont.path] ?? null) : null}
                sample={t('settings.preview.sample')}
                label={t('settings.preview.label')}
                offLabel={t('settings.preview.off')}
              />
              <div class="text-fg-muted flex max-w-xs flex-col gap-2 text-xs">
                <p>{t('settings.preview.hint')}</p>
                {#if !subtitleFont}
                  <p class="text-danger">
                    {t('settings.preview.no_font', { font: String(subtitles['font'] ?? '') })}
                  </p>
                {/if}
              </div>
            </div>
          {/if}
          {#if group.id === 'title'}
            <div class="mt-4 flex items-start gap-6">
              <HookPreview
                title={titleOverlay}
                splitHeight={Number(value('pipeline.split_cam_height') ?? 620)}
                family={hookFont ? (loaded[hookFont.path] ?? null) : null}
                text={t('settings.hook_preview.sample')}
                label={t('settings.hook_preview.label')}
                offLabel={t('settings.hook_preview.off')}
              />
              <div class="text-fg-muted flex max-w-xs flex-col gap-2 text-xs">
                <p>{t('settings.hook_preview.hint')}</p>
                <p>
                  {hookFont
                    ? t(
                        titleOverlay['font']
                          ? 'settings.hook_preview.font_chosen'
                          : 'settings.hook_preview.font',
                        { font: hookFont.family },
                      )
                    : t('settings.hook_preview.no_font')}
                </p>
              </div>
            </div>
          {/if}
          <div class="divide-line divide-y">
            {#each group.fields as f (f.path)}
              {@render field(f)}
            {/each}
          </div>
        </section>
      {/each}
    </div>
  </div>

  {#if confirmLegacy}
    <div
      role="alertdialog"
      aria-labelledby="legacy-title"
      class="border-warning mt-6 rounded-lg border px-4 py-3"
    >
      <p id="legacy-title" class="text-fg text-sm font-semibold">{t('settings.legacy.title')}</p>
      <p class="text-fg-muted mt-1 text-sm">{t('settings.legacy.body')}</p>
      <div class="mt-3 flex gap-3">
        <button type="button" class="btn-primary" onclick={() => save(true)}>
          {t('settings.legacy.confirm')}
        </button>
        <button type="button" class="btn-secondary" onclick={() => (confirmLegacy = false)}>
          {t('settings.legacy.cancel')}
        </button>
      </div>
    </div>
  {/if}

  <div
    class="bg-surface border-line sticky -bottom-8 -mx-8 -mb-8 flex items-center justify-end gap-3 border-t px-8 py-3"
  >
    <p role="status" class="text-fg-muted mr-auto text-sm">
      {#if localCount || problems.length}
        <span class="text-danger">
          {t('settings.problems', { n: localCount + problems.length })}
        </span>
      {:else if notice}
        {notice}
      {:else if dirty}
        {t('settings.unsaved')}
      {/if}
    </p>
    <button type="button" class="btn-secondary" disabled={!dirty || saving} onclick={discard}>
      {t('settings.discard')}
    </button>
    <button
      type="button"
      class="btn-primary"
      disabled={!dirty || saving || localCount > 0}
      onclick={() => save()}
    >
      {t('settings.save')}
    </button>
  </div>
{/if}
