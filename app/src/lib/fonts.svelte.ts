// Font files for the subtitle and hook previews (#162, #131): the fonts in the assets and the
// fonts installed on the computer, found the way the core finds them, and loaded into the webview.
import { convertFileSrc } from '@tauri-apps/api/core';

import { assetsApi, fontsApi, type AssetFile, type InstalledFont } from './api';

export type FontRef = { family: string; path: string };

class PreviewFonts {
  /** Usable font files in the assets. */
  own = $state<AssetFile[]>([]);
  installed = $state<InstalledFont[]>([]);
  /** CSS family under which a font file was loaded, by path. */
  loaded = $state<Record<string, string>>({});
  /** Font files being loaded; not state, only a guard against loading twice. */
  #pending: string[] = [];

  /** Read both lists again; without them the previews fall back to a system font. */
  async refresh() {
    const [own, installed] = await Promise.all([
      assetsApi.list().catch(() => null),
      fontsApi.installed().catch(() => []),
    ]);
    this.own = own ? own.files.filter((f) => f.kind === 'font' && !f.problem) : [];
    this.installed = installed;
  }

  /** The file of a family: the assets first, then the installed fonts. */
  file(family: string): FontRef | null {
    const key = family.toLocaleLowerCase();
    if (!key) return null;
    const own = this.own.find((f) => f.family?.toLocaleLowerCase() === key);
    if (own) return { family: own.family ?? family, path: own.path };
    return this.installed.find((f) => f.family.toLocaleLowerCase() === key) ?? null;
  }

  /** The hook's font as the core picks it: the chosen one, else the first asset font. */
  hook(chosen: string): FontRef | null {
    const first = this.own.find((f) => !f.name.includes('/'));
    return (
      this.file(chosen) ?? (first ? { family: first.family ?? first.name, path: first.path } : null)
    );
  }

  /** The CSS family of a loaded font, or null while it is not (yet) loaded. */
  css(font: FontRef | null): string | null {
    return font ? (this.loaded[font.path] ?? null) : null;
  }

  /** Load a font file into the webview, once. */
  async use(font: FontRef | null) {
    const path = font?.path;
    if (!path || typeof FontFace === 'undefined') return;
    if (this.loaded[path] || this.#pending.includes(path)) return;
    this.#pending.push(path);
    const family = `preview-font-${this.#pending.length}`;
    try {
      document.fonts.add(await new FontFace(family, `url("${convertFileSrc(path)}")`).load());
      this.loaded[path] = family;
    } catch {
      // not loadable in the webview; the preview uses the fallback
    }
  }
}

export const previewFonts = new PreviewFonts();
