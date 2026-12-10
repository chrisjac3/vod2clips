import { mount } from 'svelte';

import App from './App.svelte';
import './app.css';

const target = document.getElementById('app');
if (!target) throw new Error('Mount point #app missing');

// In a plain browser during development there is no Tauri backend: use the fake one.
if (import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)) {
  const { installDevMocks } = await import('./dev-mocks');
  installDevMocks();
}

export default mount(App, { target });
