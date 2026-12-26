// What the browser knows, again as a pure function, so the awkward orderings can be tested without a browser.
import type { Choice } from '../core.ts';
import type { ServerMessage, View } from '../protocol.ts';

export interface Model {
  readonly online: boolean;
  readonly role: 'voter' | 'host' | null;
  readonly view: View | null;
  /** A vote the person has made that the server hasn't confirmed yet. */
  readonly pending: { readonly round: number; readonly choice: Choice } | null;
  readonly error: string | null;
}

export type Event =
  | { type: 'message'; message: ServerMessage }
  | { type: 'offline' }
  | { type: 'picked'; choice: Choice }
  | { type: 'dismissed' };

export const INITIAL: Model = { online: false, role: null, view: null, pending: null, error: null };

export function update(model: Model, event: Event): Model {
  switch (event.type) {
    case 'offline': return { ...model, online: false };
    case 'dismissed': return { ...model, error: null };
    case 'picked':
      if (!model.view?.pair) return model;
      return { ...model, error: null, pending: { round: model.view.round, choice: event.choice } };
    case 'message': {
      const { message } = event;
      if (message.type === 'welcome') return { ...model, online: true, role: message.role, error: null };
      if (message.type === 'error') return { ...model, error: message.message, pending: null };
      const { view } = message;
      const { pending } = model;
      const settled = !pending || !view.pair || pending.round !== view.round || pending.choice === view.myVote;
      return { ...model, view, pending: settled ? null : pending };
    }
  }
}

/** The choice to show as selected: the person's own click wins until the server answers. */
export const shownVote = (model: Model): Choice | null => model.pending?.choice ?? model.view?.myVote ?? null;

/** 0.5 s, 1 s, 2 s ... 15 s, each cut by up to half so a restart isn't met by everyone at the same instant. */
export const retryDelay = (attempt: number, random: number): number =>
  Math.min(15_000, 500 * 2 ** attempt) * (1 - random / 2);
