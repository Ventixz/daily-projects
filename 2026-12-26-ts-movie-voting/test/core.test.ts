import test from 'node:test';
import assert from 'node:assert/strict';
import { cleanEntries, EMPTY, reduce, tally, type Action, type State } from '../src/core.ts';
import { parseClientMessage, viewFor } from '../src/protocol.ts';

const must = (state: State, action: Action): State => {
  const result = reduce(state, action);
  assert.ok(result.ok, result.ok ? '' : result.error);
  return result.state;
};
const refused = (state: State, action: Action, pattern: RegExp) => {
  const result = reduce(state, action);
  assert.ok(!result.ok);
  assert.match(result.error, pattern);
};
const start = (...entries: string[]) => must(EMPTY, { type: 'start', round: 1, entries });
const vote = (s: State, voter: string, choice: 0 | 1) => must(s, { type: 'vote', round: s.round, voter, choice });
const next = (s: State) => must(s, { type: 'next', round: s.round });

test('start puts the first two movies up and queues the rest in order', () => {
  const s = start('A', 'B', 'C', 'D');
  assert.deepEqual(s.pair, ['A', 'B']);
  assert.deepEqual(s.queue, ['C', 'D']);
  assert.equal(s.round, 1);
});

test('the winner goes to the back of the queue, and votes start again from zero', () => {
  let s = next(vote(start('A', 'B', 'C', 'D'), 'v', 1));
  assert.deepEqual(s.pair, ['C', 'D']);
  assert.deepEqual(s.queue, ['B']);
  assert.equal(s.votes.size, 0);
  assert.equal(s.round, 2);
  assert.deepEqual(s.history, [{ round: 1, pair: ['A', 'B'], tally: [0, 1], winner: 'B' }]);
});

test('a tie, including no votes at all, sends both movies back', () => {
  const s = next(start('A', 'B', 'C'));
  assert.deepEqual(s.pair, ['C', 'A']);
  assert.deepEqual(s.queue, ['B']);
  assert.equal(s.history[0]!.winner, null);
});

test('a tied final is played again with a new round number', () => {
  let s = next(vote(vote(start('A', 'B'), 'v', 0), 'w', 1));
  assert.deepEqual(s.pair, ['A', 'B']);
  assert.equal(s.round, 2);
  s = next(vote(s, 'v', 0));
  assert.equal(s.winner, 'A');
  assert.equal(s.pair, null);
  assert.equal(s.history.length, 2);
});

test('one voter has one vote, and can change it', () => {
  let s = start('A', 'B');
  s = vote(s, 'v', 0);
  s = vote(s, 'v', 0);
  assert.deepEqual(tally(s.votes), [1, 0]);
  s = vote(s, 'v', 1);
  assert.deepEqual(tally(s.votes), [0, 1]);
});

test('repeating the same vote returns the same state, so nothing is saved or sent', () => {
  const s = vote(start('A', 'B'), 'v', 0);
  assert.equal(vote(s, 'v', 0), s);
});

test('late messages from an earlier round are refused', () => {
  const s = next(vote(start('A', 'B', 'C'), 'v', 0)); // C against A: "vote for A" would still make sense
  refused(s, { type: 'vote', round: 1, voter: 'w', choice: 0 }, /already over/);
  refused(s, { type: 'next', round: 1 }, /already over/);
  refused(s, { type: 'start', round: 2, entries: ['X', 'Y'] }, /already been replaced/);
});

test('there is nothing to do before the start or after the end', () => {
  for (const s of [EMPTY, next(vote(start('A', 'B'), 'v', 0))]) {
    refused(s, { type: 'vote', round: s.round, voter: 'v', choice: 0 }, /nothing to vote on/);
    refused(s, { type: 'next', round: s.round }, /no match/);
  }
});

test('awkward names are only names', () => {
  let s = start('__proto__', 'constructor');
  s = vote(vote(vote(s, '__proto__', 0), 'constructor', 0), 'toString', 1);
  assert.deepEqual(tally(s.votes), [2, 1]);
  assert.equal(next(s).winner, '__proto__');
});

test('reducing never changes the old state', () => {
  const s = vote(start('A', 'B', 'C'), 'v', 0);
  const before = structuredClone(s);
  vote(s, 'w', 1); vote(s, 'v', 1); next(s);
  assert.deepEqual(s, before);
});

test('entry lists are tidied and checked', () => {
  assert.deepEqual(cleanEntries(['  The   Thing ', '', 'Cafe\u0301']), { entries: ['The Thing', 'Caf\u00e9'] });
  const error = (raw: unknown[]) => { const r = cleanEntries(raw); assert.ok('error' in r); return r.error; };
  assert.match(error(['Alien', ' ALIEN']), /twice/);
  assert.match(error(['Alien', ' ']), /at least 2/);
  assert.match(error(Array.from({ length: 65 }, (_, i) => `m${i}`)), /at most 64/);
  assert.match(error(['a', 'x'.repeat(81)]), /80 characters/);
  assert.match(error(['a', 5]), /text/);
  assert.ok('entries' in cleanEntries(['a', '🎬'.repeat(80)]));
});

test('any tournament: n movies need exactly n - 1 decided matches, and each loser loses once', () => {
  let seed = 42;
  const random = (n: number) => { seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return Math.floor((seed / 2 ** 32) * n); };
  for (let run = 0; run < 2000; run++) {
    const n = 2 + random(19);
    const entries = Array.from({ length: n }, (_, i) => `m${i}`);
    let s = start(...entries);
    while (s.winner === null) {
      const inPlay = [...s.pair!, ...s.queue];
      assert.equal(new Set(inPlay).size, inPlay.length);
      // The host's own count, kept apart from the reducer's.
      const counts = [0, 0];
      for (let v = random(5); v >= 0; v--) { const c = random(2) as 0 | 1; s = vote(s, `v${v}`, c); counts[c]!++; }
      const { pair } = s;
      s = next(s);
      const last = s.history.at(-1)!;
      assert.deepEqual(last.tally, counts);
      assert.equal(last.winner, counts[0] === counts[1] ? null : pair![counts[0]! > counts[1]! ? 0 : 1]);
    }
    const decided = s.history.filter((m) => m.winner !== null);
    assert.equal(decided.length, n - 1);
    const losers = decided.map((m) => m.pair.find((t) => t !== m.winner)!);
    assert.deepEqual([...losers, s.winner].sort(), [...entries].sort());
  }
});

test('voters are not sent the score, the results or the queue', () => {
  const s = vote(vote(next(start('A', 'B', 'C')), 'v', 1), 'w', 1);
  const voter = viewFor(s, { voter: 'v', host: false });
  assert.deepEqual(voter, { round: 2, pair: ['C', 'A'], winner: null, remaining: 3, voteCount: 2, myVote: 1 });
  const host = viewFor(s, { voter: 'h', host: true });
  assert.deepEqual(host.tally, [0, 2]);
  assert.equal(host.history!.length, 1);
  assert.deepEqual(host.queue, ['B']);
  assert.doesNotMatch(JSON.stringify(host), /"v"|"w"/); // nobody learns who voted
});

test('bad messages are refused and unknown fields are dropped', () => {
  for (const bad of ['', '{', 'null', '[]', '7', '{"type":"x"}', '{"type":"vote","round":1}', '{"type":"vote","round":1,"choice":2}',
    '{"type":"vote","round":"1","choice":0}', '{"type":"vote","round":1.5,"choice":0}', '{"type":"next"}', '{"type":"start","entries":"ab"}',
    '{"type":"start","entries":["a",1]}']) assert.equal(parseClientMessage(bad), null, bad);
  assert.deepEqual(parseClientMessage('{"type":"vote","round":1,"choice":0,"voter":"someone else"}'), { type: 'vote', round: 1, choice: 0 });
});
