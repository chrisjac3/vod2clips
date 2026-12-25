export const VIEWS = [
  'dashboard',
  'vods',
  'review',
  'clips',
  'assets',
  'references',
  'settings',
  'logs',
] as const;
export type View = (typeof VIEWS)[number];

let view = $state<View>('dashboard');
/** A VOD whose clip review should open in the review tab (#169). */
let review = $state<string | null>(null);
/** Asked before the view changes: true when it takes over and calls `go` itself, or never. */
let guard: ((go: () => void) => boolean) | null = null;

function leave(go: () => void) {
  if (!guard?.(go)) go();
}

export const nav = {
  get view(): View {
    return view;
  },
  go(next: View) {
    if (next !== view) leave(() => (view = next));
  },
  /** Let a view with unsaved edits ask first; null when it closes. */
  setGuard(next: typeof guard) {
    guard = next;
  },
  get review(): string | null {
    return review;
  },
  /** Open the review tab with the review of this VOD. */
  openReview(vodId: string) {
    leave(() => {
      review = vodId;
      view = 'review';
    });
  },
  /** The review tab took the request. */
  takeReview(): string | null {
    const id = review;
    review = null;
    return id;
  },
};
