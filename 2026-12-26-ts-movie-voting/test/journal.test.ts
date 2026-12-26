import test, { beforeEach, afterEach } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { EMPTY, reduce, type Action, type State } from '../src/core.ts';
import { Identity } from '../src/server/identity.ts';
import { Journal } from '../src/server/journal.ts';

let dir: string, file: string;
beforeEach(() => { dir = fs.mkdtempSync(path.join(os.tmpdir(), 'vote-')); file = path.join(dir, 'deep', 'journal.jsonl'); });
afterEach(() => fs.rmSync(dir, { recursive: true }));

const ACTIONS: Action[] = [
  { type: 'start', round: 7, entries: ['Amélie', 'Heat', 'Ran'] },
  { type: 'vote', round: 7, voter: 'v', choice: 0 },
  { type: 'next', round: 7 },
  { type: 'vote', round: 8, voter: 'v', choice: 1 },
];
const replay = (actions: Action[]) => actions.reduce((s: State, a) => {
  const r = reduce(s, a); assert.ok(r.ok); return r.state;
}, EMPTY);
const write = (actions: Action[]) => { const j = new Journal(file); actions.forEach((a) => j.append(a)); j.close(); };
const recover = () => { const j = new Journal(file); j.close(); return j.recovered; };

test('reopening gives back the same state', () => {
  assert.deepEqual(recover(), EMPTY);
  write(ACTIONS);
  assert.deepEqual(recover(), replay(ACTIONS));
});

test('a crash at any byte loses only the line being written', () => {
  write(ACTIONS);
  const whole = fs.readFileSync(file);
  for (let cut = 0; cut <= whole.length; cut++) {
    fs.writeFileSync(file, whole.subarray(0, cut));
    const lines = whole.subarray(0, cut).filter((b) => b === 10).length;
    const expected = replay(ACTIONS.slice(0, lines));
    assert.deepEqual(recover(), expected, `cut at ${cut}`);
    if (lines === 3) { // and the next line must not be glued to the torn one
      write([ACTIONS[3]!]);
      assert.deepEqual(recover(), replay(ACTIONS), `append after a cut at ${cut}`);
    }
  }
});

test('a half-finished write is taken back, so the next line is still readable', (t) => {
  const journal = new Journal(file);
  journal.append(ACTIONS[0]!);
  const real = fs.writeSync;
  let calls = 0;
  const full = t.mock.method(fs, 'writeSync', (fd: number, line: Buffer) => {
    if (calls++) throw new Error('ENOSPC');
    return real(fd, line, 0, 9);
  });
  assert.throws(() => journal.append(ACTIONS[1]!), /ENOSPC/);
  full.mock.restore();
  journal.append(ACTIONS[1]!);
  journal.close();
  assert.deepEqual(recover(), replay(ACTIONS.slice(0, 2)));
});

test('damage in the middle stops the server with the line number', () => {
  write(ACTIONS);
  const lines = fs.readFileSync(file, 'utf8').split('\n');
  fs.writeFileSync(file, [lines[0], 'garbage', ...lines.slice(2)].join('\n'));
  assert.throws(recover, /journal\.jsonl:2 can't be replayed/);
  fs.writeFileSync(file, [...lines.slice(1)].join('\n'));
  assert.throws(recover, /:1 can't be replayed: There is nothing to vote on/);
});

test('a new tournament replaces the old lines', () => {
  const again: Action = { type: 'start', round: 9, entries: ['X', 'Y'] };
  const vote: Action = { type: 'vote', round: 9, voter: 'w', choice: 1 };
  write([...ACTIONS, again, vote]);
  assert.equal(fs.readFileSync(file, 'utf8').trim().split('\n').length, 2);
  assert.deepEqual(recover(), replay([again, vote]));
  assert.deepEqual(fs.readdirSync(path.dirname(file)), ['journal.jsonl']);
});

test('voter tokens can be checked but not made up', () => {
  const identity = Identity.load(path.join(dir, 'secret'));
  const { voter, token } = identity.issue();
  assert.equal(identity.check(token), voter);
  assert.equal(Identity.load(path.join(dir, 'secret')).check(token), voter);
  assert.equal(new Identity('other').check(token), null);
  for (const bad of ['', '.', voter, `${voter}.`, `x${token}`, `${token}x`, `host.${identity.hostKey}`]) assert.equal(identity.check(bad), null, bad);
  assert.ok(identity.isHost(identity.hostKey));
  assert.ok(!identity.isHost(token));
  assert.ok(!identity.isHost(''));
  assert.equal(fs.statSync(path.join(dir, 'secret')).mode & 0o777, 0o600);
});

test('a damaged secret is reported, not used', () => {
  fs.writeFileSync(path.join(dir, 'secret'), '');
  assert.throws(() => Identity.load(path.join(dir, 'secret')), /damaged/);
});
