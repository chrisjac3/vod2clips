import { render, screen } from '@testing-library/svelte';
import { expect, it } from 'vitest';

import App from './App.svelte';

it('renders the app title as the main heading', () => {
  render(App);
  expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('VOD2Clips');
});
