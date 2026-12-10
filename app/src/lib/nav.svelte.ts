export const VIEWS = ['dashboard', 'vods', 'clips', 'assets', 'settings', 'logs'] as const;
export type View = (typeof VIEWS)[number];

let view = $state<View>('dashboard');
/** A VOD whose clip review should open in the VODs view. */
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
  /** Open the VODs view with the review of this VOD. */
  openReview(vodId: string) {
    review = vodId;
    view = 'vods';
  },
  /** The VODs view took the review request. */
  takeReview(): string | null {
    const id = review;
    review = null;
    return id;
  },
};
