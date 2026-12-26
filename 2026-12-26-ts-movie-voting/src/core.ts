// The whole tournament as one pure function: (state, action) -> new state.
// No clock, no network, no randomness, so a saved list of actions always replays to the same state.

export type Choice = 0 | 1;
export type Pair = readonly [string, string];

export interface Match {
  readonly round: number;
  readonly pair: Pair;
  readonly tally: readonly [number, number];
  /** null means a tie: both movies went back in the queue. */
  readonly winner: string | null;
}

export interface State {
  /** Goes up with every match and never restarts, so a late message can always be recognised. */
  readonly round: number;
  readonly pair: Pair | null;
  readonly queue: readonly string[];
  /** voter id -> choice. A Map, because a voter id or movie called "__proto__" breaks a plain object. */
  readonly votes: ReadonlyMap<string, Choice>;
  readonly history: readonly Match[];
  readonly winner: string | null;
}

export type Action =
  | { readonly type: 'start'; readonly round: number; readonly entries: readonly string[] }
  | { readonly type: 'vote'; readonly round: number; readonly voter: string; readonly choice: Choice }
  | { readonly type: 'next'; readonly round: number };

export type Result = { readonly ok: true; readonly state: State } | { readonly ok: false; readonly error: string };

export const LIMITS = { minEntries: 2, maxEntries: 64, maxTitle: 80 } as const;

export const EMPTY: State = {
  round: 0, pair: null, queue: [], votes: new Map(), history: [], winner: null,
};

const fail = (error: string): Result => ({ ok: false, error });

export function tally(votes: ReadonlyMap<string, Choice>): [number, number] {
  const counts: [number, number] = [0, 0];
  for (const choice of votes.values()) counts[choice]++;
  return counts;
}

/** Tidies a list typed by a person, or says what is wrong with it. */
export function cleanEntries(raw: readonly unknown[]): { entries: string[] } | { error: string } {
  const entries: string[] = [];
  const seen = new Set<string>();
  for (const item of raw) {
    if (typeof item !== 'string') return { error: 'Every movie must be text.' };
    const title = item.normalize('NFC').replace(/\s+/g, ' ').trim();
    if (!title) continue;
    if ([...title].length > LIMITS.maxTitle) return { error: `Titles can have at most ${LIMITS.maxTitle} characters.` };
    const key = title.toLowerCase();
    if (seen.has(key)) return { error: `"${title}" is on the list twice.` };
    seen.add(key);
    entries.push(title);
  }
  if (entries.length < LIMITS.minEntries) return { error: `Add at least ${LIMITS.minEntries} movies.` };
  if (entries.length > LIMITS.maxEntries) return { error: `Add at most ${LIMITS.maxEntries} movies.` };
  return { entries };
}

export function reduce(state: State, action: Action): Result {
  switch (action.type) {
    case 'start': {
      if (action.round <= state.round) return fail('That tournament has already been replaced.');
      const cleaned = cleanEntries(action.entries);
      if ('error' in cleaned) return fail(cleaned.error);
      return { ok: true, state: deal({ ...EMPTY, round: action.round }, cleaned.entries) };
    }
    case 'vote': {
      if (!state.pair) return fail('There is nothing to vote on right now.');
      if (action.round !== state.round) return fail('That match is already over.');
      if (state.votes.get(action.voter) === action.choice) return { ok: true, state };
      const votes = new Map(state.votes).set(action.voter, action.choice);
      return { ok: true, state: { ...state, votes } };
    }
    case 'next': {
      if (!state.pair) return fail('There is no match to finish.');
      if (action.round !== state.round) return fail('That match is already over.');
      const counts = tally(state.votes);
      const winner = counts[0] === counts[1] ? null : state.pair[counts[0] > counts[1] ? 0 : 1];
      const match: Match = { round: state.round, pair: state.pair, tally: counts, winner };
      const back = winner === null ? state.pair : [winner];
      const history = [...state.history, match];
      const queue = [...state.queue, ...back];
      if (queue.length === 1) {
        return { ok: true, state: { ...EMPTY, round: state.round, history, winner: queue[0]! } };
      }
      return { ok: true, state: deal({ ...EMPTY, round: state.round + 1, history }, queue) };
    }
  }
}

/** Takes the next two movies off the front of the queue. */
function deal(state: State, queue: readonly string[]): State {
  return { ...state, pair: [queue[0]!, queue[1]!], queue: queue.slice(2) };
}
