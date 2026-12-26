import test from 'node:test';
import assert from 'node:assert/strict';
import { INITIAL, retryDelay, shownVote, update, type Event, type Model } from '../src/client/model.ts';
import type { View } from '../src/protocol.ts';

const view = (over: Partial<View> = {}): Event => ({
  type: 'message',
  message: { type: 'state', view: { round: 1, pair: ['A', 'B'], winner: null, remaining: 2, voteCount: 0, myVote: null, ...over } },
});
const welcome: Event = { type: 'message', message: { type: 'welcome', role: 'voter', token: 't' } };
const run = (...events: Event[]): Model => events.reduce(update, INITIAL);

test('a click shows at once and is settled by the server', () => {
  const clicked = run(welcome, view(), { type: 'picked', choice: 1 });
  assert.equal(shownVote(clicked), 1);
  const done = update(clicked, view({ myVote: 1 }));
  assert.equal(done.pending, null);
  assert.equal(shownVote(done), 1);
});

test("someone else's vote doesn't make an unconfirmed click flicker", () => {
  assert.equal(shownVote(run(welcome, view(), { type: 'picked', choice: 1 }, view({ voteCount: 1 }))), 1);
  assert.equal(shownVote(run(welcome, view({ myVote: 0 }), { type: 'picked', choice: 1 }, view({ myVote: 0 }))), 1);
});

test('a vote made offline is dropped if the match has moved on', () => {
  const offline = run(welcome, view(), { type: 'offline' }, { type: 'picked', choice: 0 });
  assert.equal(offline.online, false);
  assert.deepEqual(update(offline, view()).pending, { round: 1, choice: 0 });
  assert.equal(update(offline, view({ round: 2 })).pending, null);
  assert.equal(update(offline, view({ pair: null, winner: 'A' })).pending, null);
});

test('a refused vote goes back to what the server has', () => {
  const m = run(welcome, view({ myVote: 0 }), { type: 'picked', choice: 1 }, { type: 'message', message: { type: 'error', message: 'no' } });
  assert.equal(shownVote(m), 0);
  assert.equal(m.error, 'no');
  assert.equal(update(m, { type: 'dismissed' }).error, null);
});

test('there is nothing to pick between matches', () => {
  assert.equal(run(welcome, { type: 'picked', choice: 0 }).pending, null);
  assert.equal(run(welcome, view({ pair: null }), { type: 'picked', choice: 0 }).pending, null);
});

test('retries back off to a limit and are spread out', () => {
  assert.deepEqual([0, 1, 2, 3].map((n) => retryDelay(n, 0)), [500, 1000, 2000, 4000]);
  assert.equal(retryDelay(50, 0), 15_000);
  assert.equal(retryDelay(50, 1), 7_500);
});
