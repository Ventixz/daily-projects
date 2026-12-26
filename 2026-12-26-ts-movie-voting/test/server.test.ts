import test, { beforeEach, afterEach } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { WebSocket } from 'ws';
import type { ClientMessage, ServerMessage, View } from '../src/protocol.ts';
import { startServer, type Options, type Running } from '../src/server/server.ts';

let dir: string, server: Running;
const sockets: WebSocket[] = [];
const boot = async (over: Partial<Options> = {}) => { server = await startServer({ dataDir: dir, broadcastMs: 5, ...over }); };
beforeEach(async () => { dir = fs.mkdtempSync(path.join(os.tmpdir(), 'vote-')); await boot(); });
afterEach(async () => {
  sockets.splice(0).forEach((s) => s.terminate());
  await server.close();
  fs.rmSync(dir, { recursive: true });
});

class Peer {
  inbox: ServerMessage[] = [];
  closed: number | null = null;
  #wake = () => {};
  socket: WebSocket;
  constructor() {
    this.socket = new WebSocket(`ws://127.0.0.1:${server.port}/ws`);
    sockets.push(this.socket);
    this.socket.on('message', (d) => { this.inbox.push(JSON.parse(d.toString())); this.#wake(); });
    this.socket.on('close', (code) => { this.closed = code; this.#wake(); });
    this.socket.on('error', () => {});
  }
  open() { return new Promise((r) => this.socket.once('open', r)); }
  send(m: ClientMessage | string | Buffer) { this.socket.send(typeof m === 'string' || Buffer.isBuffer(m) ? m : JSON.stringify(m)); }
  async until<T>(find: () => T | null | undefined | false, what: string): Promise<T> {
    const deadline = Date.now() + 3000;
    for (;;) {
      const found = find();
      if (found) return found;
      assert.ok(Date.now() < deadline, `timed out waiting for ${what}`);
      await new Promise<void>((r) => { const t = setTimeout(r, 50); this.#wake = () => { clearTimeout(t); r(); }; });
    }
  }
  view(match: (v: View) => boolean, what = 'a view') {
    return this.until(() => { const v = this.latest; return v && match(v) && v; }, what);
  }
  get latest(): View | undefined { const m = this.inbox.findLast((x) => x.type === 'state'); return m?.type === 'state' ? m.view : undefined; }
  error(pattern: RegExp) {
    return this.until(() => { const i = this.inbox.findIndex((m) => m.type === 'error' && pattern.test(m.message)); return i >= 0 && this.inbox.splice(i, 1); }, `error ${pattern}`);
  }
  get welcome() { const m = this.inbox.find((x) => x.type === 'welcome'); assert.ok(m?.type === 'welcome'); return m; }
}
const join = async (hello: { token?: string; host?: string } = {}) => {
  const peer = new Peer();
  await peer.open();
  peer.send({ type: 'hello', ...hello });
  await peer.view(() => true);
  return peer;
};
const joinHost = () => join({ host: server.hostKey });

test('a whole evening: start, vote, change, tie, winner', async () => {
  const [host, ann, bo] = [await joinHost(), await join(), await join()];
  host.send({ type: 'start', entries: ['Alien', 'Heat', 'Ran'] });
  await ann.view((v) => v.round === 1);
  ann.send({ type: 'vote', round: 1, choice: 0 });
  bo.send({ type: 'vote', round: 1, choice: 0 });
  ann.send({ type: 'vote', round: 1, choice: 1 });
  await host.view((v) => v.tally![0] === 1 && v.tally![1] === 1);
  assert.equal((await ann.view((v) => v.myVote === 1)).voteCount, 2);
  assert.equal((await bo.view((v) => v.myVote === 0)).tally, undefined);
  host.send({ type: 'next', round: 1 });
  assert.deepEqual((await bo.view((v) => v.round === 2)).pair, ['Ran', 'Alien']);
  bo.send({ type: 'vote', round: 2, choice: 1 });
  await host.view((v) => v.voteCount === 1);
  host.send({ type: 'next', round: 2 });
  await bo.view((v) => v.round === 3 && v.pair![0] === 'Heat');
  bo.send({ type: 'vote', round: 3, choice: 0 });
  await host.view((v) => v.round === 3 && v.voteCount === 1);
  host.send({ type: 'next', round: 3 });
  assert.equal((await ann.view((v) => v.winner !== null)).winner, 'Heat');
});

test('voters cannot run the tournament, and the host cannot vote', async () => {
  const [host, voter] = [await joinHost(), await join()];
  assert.equal(host.welcome.role, 'host');
  assert.equal(voter.welcome.role, 'voter');
  voter.send({ type: 'start', entries: ['A', 'B'] });
  await voter.error(/Only the host/);
  host.send({ type: 'start', entries: ['A', 'B'] });
  await voter.view((v) => v.round === 1);
  voter.send({ type: 'next', round: 1 });
  await voter.error(/Only the host/);
  host.send({ type: 'vote', round: 1, choice: 0 });
  await host.error(/can't vote/);
  assert.equal(server.state().round, 1);
  assert.equal(server.state().votes.size, 0);
});

test('a wrong host key joins as a voter and is told so', async () => {
  const peer = await join({ host: 'guess' });
  assert.equal(peer.welcome.role, 'voter');
  await peer.error(/host link is not valid/);
});

test('one token is one voter, in any number of tabs; a made-up token is a new voter', async () => {
  const host = await joinHost();
  host.send({ type: 'start', entries: ['A', 'B'] });
  const one = await join();
  const { token } = one.welcome;
  const two = await join({ token });
  const fake = await join({ token: 'me.signature' });
  assert.equal(two.welcome.token, token);
  assert.notEqual(fake.welcome.token, 'me.signature');
  await two.view((v) => v.round === 1);
  one.send({ type: 'vote', round: 1, choice: 0 });
  await two.view((v) => v.myVote === 0);
  two.send({ type: 'vote', round: 1, choice: 1 });
  await one.view((v) => v.myVote === 1);
  assert.equal(server.state().votes.size, 1);
});

test('two clicks on "End match" end one match', async () => {
  const host = await joinHost();
  host.send({ type: 'start', entries: ['A', 'B', 'C', 'D'] });
  await host.view((v) => v.round === 1);
  host.send({ type: 'next', round: 1 });
  host.send({ type: 'next', round: 1 });
  await host.error(/already over/);
  assert.equal(server.state().round, 2);
});

test('a restart keeps votes, voters and the host link', async () => {
  const [host, voter] = [await joinHost(), await join()];
  host.send({ type: 'start', entries: ['A', 'B'] });
  await voter.view((v) => v.round === 1);
  voter.send({ type: 'vote', round: 1, choice: 1 });
  await voter.view((v) => v.myVote === 1);
  const { hostKey } = server;
  await server.close();
  await boot();
  assert.equal(server.hostKey, hostKey);
  const back = await join({ token: voter.welcome.token });
  assert.equal(back.latest!.myVote, 1);
  back.send({ type: 'vote', round: 1, choice: 0 });
  await back.view((v) => v.myVote === 0);
  assert.equal(server.state().votes.size, 1);
});

test('a vote that could not be saved does not count', async (t) => {
  const [host, voter] = [await joinHost(), await join()];
  host.send({ type: 'start', entries: ['A', 'B'] });
  await voter.view((v) => v.round === 1);
  t.mock.method(console, 'error', () => {});
  const broken = t.mock.method(fs, 'writeSync', () => { throw new Error('ENOSPC'); });
  voter.send({ type: 'vote', round: 1, choice: 0 });
  await voter.error(/couldn't save/);
  assert.equal(server.state().votes.size, 0);
  broken.mock.restore();
  voter.send({ type: 'vote', round: 1, choice: 0 });
  await voter.view((v) => v.myVote === 0);
});

test('200 votes at once go out as a few updates', async () => {
  await server.close();
  await boot({ broadcastMs: 100 });
  const host = await joinHost();
  host.send({ type: 'start', entries: ['A', 'B'] });
  const crowd = await Promise.all(Array.from({ length: 200 }, () => join()));
  await Promise.all(crowd.map((p) => p.view((v) => v.round === 1)));
  const before = host.inbox.length;
  crowd.forEach((p, i) => p.send({ type: 'vote', round: 1, choice: i % 4 ? 1 : 0 }));
  const view = await host.view((v) => v.voteCount === 200);
  assert.deepEqual(view.tally, [50, 150]);
  await new Promise((r) => setTimeout(r, 200)); // stragglers count too
  assert.ok(host.inbox.length - before <= 20, `${host.inbox.length - before} updates`);
});

test('bad input is answered or disconnected, and the server carries on', async () => {
  const peer = await join();
  peer.send('not json');
  await peer.error(/didn't understand/);
  peer.send({ type: 'hello' });
  await peer.error(/Already connected/);
  const early = new Peer(); await early.open();
  early.send({ type: 'vote', round: 1, choice: 0 });
  await early.error(/hello first/);
  const binary = await join(); binary.send(Buffer.from('{}'));
  assert.equal(await binary.until(() => binary.closed, 'close'), 1003);
  const huge = await join(); huge.send('x'.repeat(40_000));
  assert.equal(await huge.until(() => huge.closed, 'close'), 1009);
  const flood = await join(); for (let i = 0; i < 100; i++) flood.send('x');
  assert.equal(await flood.until(() => flood.closed, 'close'), 1008);
  await join();
});

test('silent connections are dropped', async () => {
  await server.close();
  await boot({ helloMs: 50, heartbeatMs: 60 });
  const silent = new Peer(); await silent.open();
  assert.equal(await silent.until(() => silent.closed, 'close'), 1008);
  const well = await join();
  const asleep = await join();
  asleep.socket.pong = () => {}; // ws answers pings through this method
  await asleep.until(() => asleep.closed, 'close');
  assert.equal(well.closed, null);
});

test('a client that stops reading is dropped instead of filling memory', async () => {
  await server.close();
  await boot({ broadcastMs: 0 });
  const [host, stuck] = [await joinHost(), await joinHost()];
  const crowd = await Promise.all(Array.from({ length: 20 }, () => join()));
  // The longest legal titles make each host update about 20 KB.
  host.send({ type: 'start', entries: Array.from({ length: 64 }, (_, i) => String(i).padStart(2, '0') + '🎬'.repeat(78)) });
  await Promise.all([stuck, ...crowd].map((p) => p.view((v) => v.round === 1)));
  stuck.socket.pause();
  for (let i = 0; i < 28; i++) {
    for (const p of crowd) {
      p.send({ type: 'vote', round: 1, choice: (i % 2) as 0 | 1 });
      await p.view((v) => v.myVote === i % 2);
    }
  }
  stuck.socket.resume();
  await stuck.until(() => stuck.closed, 'close');
  assert.equal(host.closed, null);
});

test('only the three public files are served', async () => {
  const get = (p: string, method = 'GET') => fetch(`http://127.0.0.1:${server.port}${p}`, { method });
  const page = await get('/?x=1');
  assert.equal(page.status, 200);
  assert.match(page.headers.get('content-security-policy')!, /default-src 'none'/);
  assert.match(await page.text(), /Movie Night/);
  assert.equal((await get('/app.js')).headers.get('content-type'), 'text/javascript; charset=utf-8');
  for (const p of ['/secret', '/../data/secret', '/%2e%2e/package.json', '/constructor', '/__proto__']) assert.equal((await get(p)).status, 404, p);
  assert.equal((await get('/', 'POST')).status, 405);
});

test('a port that is taken is an error, not a crash', async () => {
  const other = fs.mkdtempSync(path.join(os.tmpdir(), 'vote-'));
  await assert.rejects(startServer({ dataDir: other, port: server.port }), /EADDRINUSE/);
  fs.rmSync(other, { recursive: true });
});
