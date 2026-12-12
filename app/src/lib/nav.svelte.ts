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

export const nav = {
  get view(): View {
    return view;
  },
  go(next: View) {
    view = next;
  },
  get review(): string | null {
    return review;
  },
  /** Open the review tab with the review of this VOD. */
  openReview(vodId: string) {
    review = vodId;
    view = 'review';
  },
  /** The review tab took the request. */
  takeReview(): string | null {
    const id = review;
    review = null;
    return id;
  },
};
