<script lang="ts">
  import { convertFileSrc } from '@tauri-apps/api/core';
  import { onDestroy, onMount } from 'svelte';

  import {
    assetsApi,
    errorText,
    setupApi,
    type AddReport,
    type AssetFile,
    type AssetKind,
    type AssetsView,
  } from '../api';
  import { ChevronRight, FolderOpen } from '@lucide/svelte';

  import Loading from '../components/Loading.svelte';
  import { t } from '../i18n/index.svelte';

  const KINDS: AssetKind[] = ['music', 'sfx', 'overlay', 'font'];

  let view = $state<AssetsView | null>(null);
  let kind = $state<AssetKind>('music');
  let report = $state<AddReport | null>(null);
  let error = $state('');
  let busy = $state(false);
  let dragging = $state(false);
  /** The file whose remove button was pressed once and now asks to confirm. */
  let confirming = $state<string | null>(null);
  /** Collapsed folders (#217), by kind and name; kept across tabs and reloads of the list. */
  let collapsed = $state<Record<string, boolean>>({});

  const files = $derived(view?.files.filter((f) => f.kind === kind) ?? []);
  const count = (k: AssetKind) => view?.files.filter((f) => f.kind === k).length ?? 0;
  /** The core sets the hook in the first font (by name) directly in the fonts folder. */
  const hookFont = $derived(
    view?.files.find((f) => f.kind === 'font' && !f.name.includes('/'))?.path ?? null,
  );
  const isActive = (f: AssetFile) =>
    f.path === hookFont || (f.kind === 'overlay' && `overlay/${f.name}` === view?.active_overlay);

  /** Loose files first, then each folder (e.g. one added with "Add folder") with its files (#161). */
  const groups = $derived.by(() => {
    const loose: AssetFile[] = [];
    const folders: Record<string, AssetFile[]> = {};
    for (const f of files) {
      const slash = f.name.indexOf('/');
      if (slash < 0) loose.push(f);
      else (folders[f.name.slice(0, slash)] ??= []).push(f);
    }
    return {
      loose,
      folders: Object.entries(folders)
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([name, files]) => ({ name, files, active: files.some(isActive) })),
    };
  });

  async function load() {
    try {
      view = await assetsApi.list();
      error = '';
    } catch (e) {
      error = errorText(e);
    }
  }

  async function add(paths: string[]) {
    if (paths.length === 0) return;
    busy = true;
    try {
      report = await assetsApi.add(kind, paths);
      error = '';
      await load();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  async function pickFiles() {
    try {
      await add(await assetsApi.pick(kind));
    } catch (e) {
      error = errorText(e);
    }
  }

  async function pickFolder() {
    try {
      const folder = await setupApi.pickFolder();
      if (folder) await add([folder]);
    } catch (e) {
      error = errorText(e);
    }
  }

  async function remove(file: AssetFile) {
    if (confirming !== file.path) {
      confirming = file.path;
      return;
    }
    confirming = null;
    try {
      await assetsApi.remove(file.kind, file.name);
      report = null;
      await load();
    } catch (e) {
      error = errorText(e);
    }
  }

  async function useOverlay(file: AssetFile) {
    try {
      await assetsApi.useOverlay(file.name);
      await load();
    } catch (e) {
      error = errorText(e);
    }
  }

  async function removeFolder(folder: string) {
    const key = `folder:${folder}`;
    if (confirming !== key) {
      confirming = key;
      return;
    }
    confirming = null;
    try {
      await assetsApi.removeFolder(kind, folder);
      report = null;
      await load();
    } catch (e) {
      error = errorText(e);
    }
  }

  async function openFolder() {
    try {
      await assetsApi.openFolder(kind);
    } catch (e) {
      error = errorText(e);
    }
  }

  function select(next: AssetKind) {
    kind = next;
    report = null;
    confirming = null;
  }

  function onTabKey(event: KeyboardEvent) {
    const step = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
    if (!step) return;
    event.preventDefault();
    const next = KINDS[(KINDS.indexOf(kind) + step + KINDS.length) % KINDS.length] ?? 'music';
    select(next);
    document.getElementById(`assets-tab-${next}`)?.focus();
  }

  const size = (bytes: number) =>
    bytes >= 1024 ** 2
      ? `${(bytes / 1024 ** 2).toFixed(1)} MB`
      : `${Math.max(1, Math.round(bytes / 1024))} KB`;

  // Font previews: each font file is loaded once under its own family name.
  const fontFamilies = $state<Record<string, string>>({});
  $effect(() => {
    if (typeof FontFace === 'undefined') return;
    for (const f of view?.files ?? []) {
      if (f.kind !== 'font' || f.problem || fontFamilies[f.path]) continue;
      const family = `asset-font-${Object.keys(fontFamilies).length}`;
      fontFamilies[f.path] = family;
      new FontFace(family, `url("${convertFileSrc(f.path)}")`)
        .load()
        .then((face) => document.fonts.add(face))
        .catch(() => {});
    }
  });

  // Files dropped onto the window go to the open tab.
  let gone = false;
  let unlisten: (() => void) | undefined;
  onMount(async () => {
    void load();
    try {
      const { getCurrentWebview } = await import('@tauri-apps/api/webview');
      if (gone) return;
      const off = await getCurrentWebview().onDragDropEvent((event) => {
        const p = event.payload;
        dragging = p.type === 'enter' || p.type === 'over';
        if (p.type === 'drop') void add(p.paths);
      });
      // Left meanwhile: files dropped on another view must not land in the assets
      if (gone) off();
      else unlisten = off;
    } catch {
      // not in the app (browser preview): no drag and drop
    }
  });
  onDestroy(() => {
    gone = true;
    unlisten?.();
  });
</script>

<div class="flex flex-col gap-4">
  <div role="tablist" aria-label={t('assets.kinds')} class="border-line flex gap-1 border-b">
    {#each KINDS as k (k)}
      <button
        type="button"
        role="tab"
        id="assets-tab-{k}"
        aria-selected={kind === k}
        aria-controls="assets-panel"
        tabindex={kind === k ? 0 : -1}
        class="hit-left-1 -mb-px border-b-2 px-3 py-2 text-sm {kind === k
          ? 'border-accent text-fg'
          : 'text-fg-muted hover:text-fg border-transparent'}"
        onclick={() => select(k)}
        onkeydown={onTabKey}
      >
        {t(`assets.kind.${k}`)}
        {#if view}
          <span class="text-fg-muted ml-1 tabular-nums">{count(k)}</span>
        {/if}
      </button>
    {/each}
  </div>

  <div
    id="assets-panel"
    role="tabpanel"
    aria-labelledby="assets-tab-{kind}"
    class="flex flex-col gap-4 rounded-lg {dragging
      ? 'ring-accent ring-2 ring-offset-4 ring-offset-transparent'
      : ''}"
  >
    <p class="text-fg-muted text-sm">{t(`assets.hint.${kind}`)}</p>

    <div class="flex flex-wrap gap-2">
      <button type="button" class="btn-primary" disabled={busy} onclick={pickFiles}>
        {t('assets.add_files')}
      </button>
      <button type="button" class="btn-secondary" disabled={busy} onclick={pickFolder}>
        {t('assets.add_folder')}
      </button>
      <button type="button" class="btn-secondary" onclick={openFolder}>
        {t('assets.open_folder')}
      </button>
      <span class="text-fg-muted self-center text-xs">{t('assets.drop')}</span>
    </div>

    {#if error}
      <p role="alert" class="text-danger text-sm break-words">{error}</p>
    {/if}

    {#if report}
      <div role="status" class="bg-surface-2 rounded-lg p-3 text-sm">
        <p class="text-fg">
          {t('assets.report', { added: report.added.length, unchanged: report.unchanged.length })}
        </p>
        {#if report.rejected.length}
          <p class="text-danger mt-2">{t('assets.rejected', { n: report.rejected.length })}</p>
          <ul class="text-fg-muted mt-1 max-h-32 overflow-auto text-xs">
            {#each report.rejected as r (r.file)}
              <li><span class="text-fg">{r.file}</span>: {r.reason}</li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}

    {#if !view}
      {#if !error}
        <Loading />
      {/if}
    {:else if files.length === 0}
      <p class="text-fg-muted py-8 text-center text-sm">{t(`assets.empty.${kind}`)}</p>
    {:else}
      {#if kind === 'overlay' && !view.active_overlay}
        <p role="status" class="text-warning text-sm">{t('assets.overlay_none')}</p>
      {/if}
      <ul class="divide-line divide-y">
        {#each groups.loose as file (file.path)}
          {@render fileRow(file)}
        {/each}
        {#each groups.folders as folder (folder.name)}
          {const asking = $derived(confirming === `folder:${folder.name}`)}
          {const key = $derived(`${kind}:${folder.name}`)}
          {const listId = $derived(`assets-folder-${kind}-${groups.folders.indexOf(folder)}`)}
          <li class="py-2.5">
            <div class="flex items-center gap-3">
              <div class="min-w-0 flex-1">
                <button
                  type="button"
                  class="hover:bg-surface flex w-full min-w-0 items-center gap-2 rounded text-left"
                  aria-expanded={!collapsed[key]}
                  aria-controls={listId}
                  onclick={() => (collapsed[key] = !collapsed[key])}
                >
                  <ChevronRight
                    size={14}
                    class="text-fg-muted shrink-0 transition-transform {collapsed[key]
                      ? ''
                      : 'rotate-90'}"
                    aria-hidden="true"
                  />
                  <FolderOpen size={16} class="text-fg-muted shrink-0" aria-hidden="true" />
                  <span class="min-w-0">
                    <span class="text-fg block truncate text-sm font-medium" title={folder.name}>
                      {folder.name}
                    </span>
                    <span class="text-fg-muted block text-xs">
                      {t('assets.folder_files', { n: folder.files.length })}
                    </span>
                  </span>
                </button>
                {#if asking && folder.active}
                  <p class="text-warning text-xs">
                    {t(kind === 'font' ? 'assets.folder_in_use_hook' : 'assets.folder_in_use')}
                  </p>
                {/if}
              </div>
              <button
                type="button"
                class={asking ? 'btn-danger' : 'btn-secondary'}
                aria-label={asking
                  ? t('assets.remove_folder_confirm_label', {
                      name: folder.name,
                      n: folder.files.length,
                    })
                  : t('assets.remove_folder_label', { name: folder.name })}
                onclick={() => removeFolder(folder.name)}
              >
                {asking ? t('assets.remove_confirm') : t('assets.remove_folder')}
              </button>
            </div>
            {#if !collapsed[key]}
              <ul id={listId} class="divide-line border-line mt-2 ml-2 divide-y border-l pl-4">
                {#each folder.files as file (file.path)}
                  {@render fileRow(file, file.name.slice(folder.name.length + 1))}
                {/each}
              </ul>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</div>

{#snippet fileRow(file: AssetFile, shown = file.name)}
  <li class="flex items-center gap-4 py-2.5">
    {#if kind === 'overlay'}
      <img
        src={convertFileSrc(file.path)}
        alt=""
        class="bg-surface-2 aspect-[9/16] w-12 shrink-0 rounded object-contain"
      />
    {/if}
    <div class="min-w-0 flex-1">
      <p class="text-fg truncate text-sm" title={file.name}>
        {shown}
        {#if isActive(file)}
          <span class="bg-accent/20 text-fg ml-2 rounded px-1.5 py-0.5 text-xs">
            {t(kind === 'font' ? 'assets.in_use_hook' : 'assets.in_use')}
          </span>
        {/if}
      </p>
      <p class="text-fg-muted text-xs tabular-nums">{size(file.size)}</p>
      {#if file.problem}
        <p class="text-danger text-xs">{file.problem}</p>
      {/if}
      {#if kind === 'font' && fontFamilies[file.path]}
        <p class="text-fg mt-1 text-lg" style="font-family: {fontFamilies[file.path]}">
          {t('assets.font_sample')}
        </p>
      {/if}
    </div>
    {#if kind === 'music' || kind === 'sfx'}
      <audio
        controls
        preload="none"
        src={convertFileSrc(file.path)}
        class="h-8 w-64 shrink-0"
        aria-label={t('assets.play', { name: file.name })}
      ></audio>
    {/if}
    {#if kind === 'overlay' && !file.problem && !isActive(file)}
      <button
        type="button"
        class="btn-secondary"
        aria-label={t('assets.use_overlay_label', { name: file.name })}
        onclick={() => useOverlay(file)}
      >
        {t('assets.use_overlay')}
      </button>
    {/if}
    <button
      type="button"
      class={confirming === file.path ? 'btn-danger' : 'btn-secondary'}
      aria-label={confirming === file.path
        ? t('assets.remove_confirm_label', { name: file.name })
        : t('assets.remove_label', { name: file.name })}
      onclick={() => remove(file)}
    >
      {confirming === file.path ? t('assets.remove_confirm') : t('assets.remove')}
    </button>
  </li>
{/snippet}
