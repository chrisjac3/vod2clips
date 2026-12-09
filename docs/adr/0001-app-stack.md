# 0001 App stack: Tauri 2, Rust, Svelte 5

- Status: Accepted
- Date: 2026-12-09

## Context
The app wraps an existing Python pipeline and must stay small (installer < 15 MB, idle < 150 MB RAM, start < 1.5 s). It ships on Windows first, with macOS and Linux later.

## Decision
- Shell: Tauri 2 with the system WebView2. Backend in Rust (tokio, serde, thiserror for library errors, anyhow at the command boundary, tracing for logs).
- Frontend: Svelte 5 (runes) with TypeScript `strict`, Vite, Tailwind CSS 4 with design tokens as CSS variables, Lucide icons. No component library.
- Package manager: pnpm. i18n with a small typed dictionary (de, en), language follows the OS and can be changed.
- Layout: `app/` (frontend), `src-tauri/` (Rust), `core/` (Python), `protocol/` (schema).

## Consequences
- No bundled Chromium keeps the installer small. WebView2 is checked in the first-run wizard.
- Svelte without a UI kit means we own focus handling and keyboard navigation. Each view needs keyboard tests.
