export const VIEWS = ['dashboard', 'vods', 'clips', 'assets', 'settings', 'logs'] as const;
export type View = (typeof VIEWS)[number];

let view = $state<View>('dashboard');

export const nav = {
  get view(): View {
    return view;
  },
  go(next: View) {
    view = next;
  },
};
