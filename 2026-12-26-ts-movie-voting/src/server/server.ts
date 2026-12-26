import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import type { AddressInfo } from 'node:net';
import { WebSocketServer, type WebSocket } from 'ws';
import { reduce, type Action, type State } from '../core.ts';
import { parseClientMessage, viewFor, type ServerMessage } from '../protocol.ts';
import { Identity } from './identity.ts';
import { Journal } from './journal.ts';

const PUBLIC = path.join(import.meta.dirname, '../../public');
const FILES = new Map<string, [file: string, type: string]>([
  ['/', ['index.html', 'text/html; charset=utf-8']],
  ['/app.js', ['app.js', 'text/javascript; charset=utf-8']],
  ['/style.css', ['style.css', 'text/css; charset=utf-8']],
]);
const HEADERS = {
  'content-security-policy': "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
  'x-content-type-options': 'nosniff',
  'referrer-policy': 'no-referrer',
  'cache-control': 'no-cache',
};

export interface Options {
  dataDir: string;
  port?: number;
  address?: string;
  /** Changes within this window go out as one update, so 500 votes at once isn't 500 × 500 messages. */
  broadcastMs?: number;
  helloMs?: number;
  heartbeatMs?: number;
}

interface Client {
  socket: WebSocket;
  who: { voter: string; host: boolean } | null;
  alive: boolean;
  /** Messages this client may still send. Refills with time. */
  budget: number;
  refilled: number;
}

const BURST = 30;
const PER_SECOND = 10;
const MAX_BACKLOG = 1 << 20;

export interface Running {
  port: number;
  hostKey: string;
  state(): State;
  close(): Promise<void>;
}

export async function startServer(options: Options): Promise<Running> {
  const { dataDir, port = 0, address = '127.0.0.1', broadcastMs = 50, helloMs = 5000, heartbeatMs = 30_000 } = options;
  const identity = Identity.load(path.join(dataDir, 'secret'));
  const journal = new Journal(path.join(dataDir, 'journal.jsonl'));
  let state = journal.recovered;
  const clients = new Set<Client>();
  let pending: NodeJS.Timeout | null = null;

  const send = (client: Client, message: ServerMessage) => {
    if (client.socket.readyState !== client.socket.OPEN) return;
    // A phone that stopped reading would otherwise have every update queued for it in our memory.
    if (client.socket.bufferedAmount > MAX_BACKLOG) return client.socket.terminate();
    client.socket.send(JSON.stringify(message));
  };
  const sendState = (client: Client) => {
    if (client.who) send(client, { type: 'state', view: viewFor(state, client.who) });
  };
  const broadcastSoon = () => {
    pending ??= setTimeout(() => {
      pending = null;
      for (const client of clients) sendState(client);
    }, broadcastMs);
  };

  /** Check, then save, then change. A failed save leaves the tournament as it was. */
  const apply = (action: Action): string | null => {
    const result = reduce(state, action);
    if (!result.ok) return result.error;
    if (result.state === state) return null;
    try {
      journal.append(action);
    } catch (error) {
      console.error('Could not save:', error);
      return "The server couldn't save that. Please try again.";
    }
    state = result.state;
    broadcastSoon();
    return null;
  };

  const handle = (client: Client, text: string): string | null => {
    const message = parseClientMessage(text);
    if (!message) return "The server didn't understand that message.";
    if (message.type === 'hello') {
      if (client.who) return 'Already connected.';
      const known = message.token === undefined ? null : identity.check(message.token);
      const { voter, token } = known === null ? identity.issue() : { voter: known, token: message.token! };
      const host = message.host !== undefined && identity.isHost(message.host);
      client.who = { voter, host };
      send(client, { type: 'welcome', role: host ? 'host' : 'voter', token });
      sendState(client);
      return message.host !== undefined && !host ? 'That host link is not valid.' : null;
    }
    if (!client.who) return 'Say hello first.';
    if (message.type === 'vote') {
      if (client.who.host) return "The host screen can't vote.";
      return apply({ type: 'vote', round: message.round, voter: client.who.voter, choice: message.choice });
    }
    if (!client.who.host) return 'Only the host can do that.';
    if (message.type === 'next') return apply({ type: 'next', round: message.round });
    return apply({ type: 'start', round: state.round + 1, entries: message.entries });
  };

  const spend = (client: Client): boolean => {
    const now = performance.now();
    client.budget = Math.min(BURST, client.budget + ((now - client.refilled) / 1000) * PER_SECOND);
    client.refilled = now;
    if (client.budget < 1) return false;
    client.budget--;
    return true;
  };

  const web = http.createServer((req, res) => {
    const found = FILES.get((req.url ?? '').split('?')[0]!);
    if (!found || (req.method !== 'GET' && req.method !== 'HEAD')) {
      res.writeHead(found ? 405 : 404, { ...HEADERS, 'content-type': 'text/plain' }).end(found ? 'Method not allowed\n' : 'Not found\n');
      return;
    }
    fs.readFile(path.join(PUBLIC, found[0]), (error, body) => {
      if (error) res.writeHead(500, HEADERS).end('Run "npm run build" first.\n');
      else res.writeHead(200, { ...HEADERS, 'content-type': found[1] }).end(req.method === 'HEAD' ? undefined : body);
    });
  });

  // 64 titles of 80 characters fit in 32 KiB even at 4 bytes a character.
  const sockets = new WebSocketServer({ server: web, path: '/ws', maxPayload: 32 * 1024 });
  sockets.on('error', () => { /* listen errors are reported through the HTTP server below */ });
  sockets.on('connection', (socket) => {
    const client: Client = { socket, who: null, alive: true, budget: BURST, refilled: performance.now() };
    clients.add(client);
    const helloTimer = setTimeout(() => { if (!client.who) socket.close(1008, 'no hello'); }, helloMs);
    socket.on('pong', () => { client.alive = true; });
    socket.on('error', () => { /* 'close' always follows */ });
    socket.on('close', () => { clearTimeout(helloTimer); clients.delete(client); });
    socket.on('message', (data, isBinary) => {
      if (isBinary) return socket.close(1003, 'text only');
      if (!spend(client)) return socket.close(1008, 'too many messages');
      const error = handle(client, data.toString());
      if (error !== null) send(client, { type: 'error', message: error });
    });
  });

  // A laptop that went to sleep never says goodbye; it just stops answering pings.
  const heartbeat = setInterval(() => {
    for (const client of clients) {
      if (!client.alive) { client.socket.terminate(); continue; }
      client.alive = false;
      client.socket.ping();
    }
  }, heartbeatMs);

  const stop = () => { clearInterval(heartbeat); if (pending) clearTimeout(pending); journal.close(); };
  try {
    await new Promise<void>((resolve, reject) => web.once('error', reject).listen(port, address, resolve));
  } catch (error) {
    stop();
    throw error;
  }

  return {
    port: (web.address() as AddressInfo).port,
    hostKey: identity.hostKey,
    state: () => state,
    close: async () => {
      const closed = new Promise<void>((resolve) => web.close(() => resolve()));
      for (const client of clients) client.socket.terminate();
      sockets.close();
      web.closeAllConnections();
      await closed;
      stop();
    },
  };
}
