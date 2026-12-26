// What travels over the socket, and what each side is allowed to see.
import { tally, type Choice, type Match, type Pair, type State } from './core.ts';

export type ClientMessage =
  | { type: 'hello'; token?: string; host?: string }
  | { type: 'vote'; round: number; choice: Choice }
  | { type: 'next'; round: number }
  | { type: 'start'; entries: string[] };

export interface View {
  round: number;
  pair: Pair | null;
  winner: string | null;
  /** Movies still in the running, including the two on screen. */
  remaining: number;
  voteCount: number;
  myVote: Choice | null;
  /** Host only. Voters never receive the live score, so it can't sway them. */
  tally?: [number, number];
  history?: readonly Match[];
  queue?: readonly string[];
}

export type ServerMessage =
  | { type: 'welcome'; role: 'voter' | 'host'; token: string }
  | { type: 'state'; view: View }
  | { type: 'error'; message: string };

const HISTORY_SHOWN = 100;

export function viewFor(state: State, who: { voter: string; host: boolean }): View {
  const view: View = {
    round: state.round,
    pair: state.pair,
    winner: state.winner,
    remaining: state.queue.length + (state.pair ? 2 : 0) + (state.winner === null ? 0 : 1),
    voteCount: state.votes.size,
    myVote: state.votes.get(who.voter) ?? null,
  };
  if (who.host) {
    view.tally = tally(state.votes);
    view.history = state.history.slice(-HISTORY_SHOWN);
    view.queue = state.queue;
  }
  return view;
}

/** Turns untrusted text into a message, or null. Only the known fields are copied across. */
export function parseClientMessage(text: string): ClientMessage | null {
  let data: unknown;
  try { data = JSON.parse(text); } catch { return null; }
  if (typeof data !== 'object' || data === null) return null;
  const m = data as Record<string, unknown>;
  const round = m.round;
  switch (m.type) {
    case 'hello': {
      const hello: ClientMessage = { type: 'hello' };
      if (typeof m.token === 'string') hello.token = m.token;
      if (typeof m.host === 'string') hello.host = m.host;
      return hello;
    }
    case 'vote':
      if (!Number.isSafeInteger(round) || (m.choice !== 0 && m.choice !== 1)) return null;
      return { type: 'vote', round: round as number, choice: m.choice };
    case 'next':
      return Number.isSafeInteger(round) ? { type: 'next', round: round as number } : null;
    case 'start':
      if (!Array.isArray(m.entries) || !m.entries.every((e) => typeof e === 'string')) return null;
      return { type: 'start', entries: m.entries };
    default:
      return null;
  }
}
