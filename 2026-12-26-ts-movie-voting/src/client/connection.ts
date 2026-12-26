import type { Choice } from '../core.ts';
import type { ClientMessage, ServerMessage } from '../protocol.ts';
import { INITIAL, retryDelay, update, type Event, type Model } from './model.ts';

const TOKEN = 'movie-voting-token';
const HOST = 'movie-voting-host';

/** Private browsing can make storage throw. Voting still works then, until the page is reloaded. */
function storage(area: 'localStorage' | 'sessionStorage') {
  const memory = new Map<string, string>();
  return {
    get(key: string) { try { return window[area].getItem(key) ?? memory.get(key) ?? null; } catch { return memory.get(key) ?? null; } },
    set(key: string, value: string) { memory.set(key, value); try { window[area].setItem(key, value); } catch { /* memory has it */ } },
  };
}

export class Connection {
  #model: Model = INITIAL;
  #listeners = new Set<() => void>();
  #socket: WebSocket | null = null;
  #attempt = 0;
  #timer: number | undefined;
  #local = storage('localStorage');
  #session = storage('sessionStorage');

  constructor() {
    this.#takeHostKey();
    // Opening the host link in a tab that already shows the page only changes the part after '#'.
    addEventListener('hashchange', () => { if (this.#takeHostKey()) this.#socket?.close(); });
    addEventListener('online', () => { if (!this.#socket) this.#open(); });
    this.#open();
  }

  subscribe = (listener: () => void) => {
    this.#listeners.add(listener);
    return () => { this.#listeners.delete(listener); };
  };
  snapshot = () => this.#model;

  vote(choice: Choice) { this.#dispatch({ type: 'picked', choice }); this.#sendPending(); }
  next(round: number) { this.dismiss(); this.#send({ type: 'next', round }); }
  start(entries: string[]) { this.dismiss(); this.#send({ type: 'start', entries }); }
  dismiss() { this.#dispatch({ type: 'dismissed' }); }

  /** Moves the key out of the address bar, which is about to be on a projector. */
  #takeHostKey(): boolean {
    const key = new URLSearchParams(location.hash.slice(1)).get('host');
    if (!key) return false;
    this.#session.set(HOST, key);
    history.replaceState(null, '', location.pathname);
    return true;
  }

  #dispatch(event: Event) {
    this.#model = update(this.#model, event);
    for (const listener of this.#listeners) listener();
  }

  #send(message: ClientMessage) {
    if (this.#socket?.readyState === WebSocket.OPEN) this.#socket.send(JSON.stringify(message));
  }

  #sendPending() {
    const { pending, online } = this.#model;
    if (pending && online) this.#send({ type: 'vote', ...pending });
  }

  #open() {
    clearTimeout(this.#timer);
    const socket = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws`);
    this.#socket = socket;
    let resend = false;
    socket.onopen = () => {
      const hello: ClientMessage = { type: 'hello' };
      const token = this.#local.get(TOKEN);
      const host = this.#session.get(HOST);
      if (token) hello.token = token;
      if (host) hello.host = host;
      this.#send(hello);
    };
    socket.onmessage = ({ data }) => {
      const message = JSON.parse(data as string) as ServerMessage;
      this.#dispatch({ type: 'message', message });
      if (message.type === 'welcome') {
        this.#attempt = 0;
        this.#local.set(TOKEN, message.token);
        resend = true;
      } else if (message.type === 'state' && resend) {
        // Only now is it known whether a vote made while offline is still for the current match.
        resend = false;
        this.#sendPending();
      }
    };
    socket.onclose = () => {
      this.#socket = null;
      this.#dispatch({ type: 'offline' });
      this.#timer = window.setTimeout(() => this.#open(), retryDelay(this.#attempt++, Math.random()));
    };
  }
}
