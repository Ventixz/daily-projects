// Moves a Session's messages over HTTP: one long response that streams
// everything down, and a POST per edit going up. Works in Node too.

const SILENCE_MS = 30_000; // the server says something every 10 s
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const backoff = (n) => Math.min(250 * 2 ** n, 8000) * (0.5 + Math.random() / 2);

export const newSecret = () =>
  Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");

export class Connection {
  /**
   * base is ".../api/docs/<id>". receive(msg) gets each message, status(online)
   * is told when the stream comes and goes, and fatal(text) when trying again
   * can't help.
   */
  constructor({ base, session, receive, status = () => {}, fatal, fetch = globalThis.fetch.bind(globalThis) }) {
    Object.assign(this, { base, session, receive, status, fetch });
    this.fatal = (text) => {
      if (this.closed) return;
      this.close();
      fatal(text);
    };
    this.secret = newSecret();
    this.closed = false;
    this.sending = false;
    this.caret = null;
    this.caretBusy = false;
  }

  close() {
    this.closed = true;
    this.abort?.abort();
  }

  async listen() {
    for (let failures = 0; !this.closed; failures++) {
      const abort = (this.abort = new AbortController());
      let timer;
      const alive = () => {
        clearTimeout(timer);
        timer = setTimeout(() => abort.abort(), SILENCE_MS);
      };
      try {
        alive();
        const res = await this.fetch(`${this.base}/stream?rev=${this.session.rev}`, {
          headers: { "X-Client": this.secret }, signal: abort.signal,
        });
        if (res.status >= 400 && res.status < 500) return this.fatal(await problem(res));
        if (!res.ok) throw new Error(`status ${res.status}`);
        const decoder = new TextDecoder();
        let text = "";
        for (const reader = res.body.getReader(); ;) {
          const { done, value } = await reader.read();
          if (done) break;
          alive();
          const lines = (text + decoder.decode(value, { stream: true })).split("\n");
          text = lines.pop();
          for (const line of lines) {
            if (this.closed) return;
            const msg = JSON.parse(line);
            if (msg.type === "live") {
              failures = 0;
              this.status(true);
            } else if (msg.type !== "beat") {
              try {
                this.receive(msg);
              } catch (err) {
                // Our copy can't be trusted any more; reconnecting won't mend it.
                console.error(err);
                return this.fatal("This tab lost track of the document.");
              }
            }
          }
        }
      } catch { /* offline, or cut off: try again */ } finally {
        clearTimeout(timer);
        abort.abort();
      }
      if (this.closed) return;
      this.status(false);
      await sleep(backoff(failures));
    }
  }

  /**
   * Delivers session.outgoing(), however many tries it takes. A lost answer is
   * no problem: the server ignores a seq it already has. The edit counts as
   * accepted only when it comes back on the stream.
   */
  async push() {
    if (this.sending) return;
    this.sending = true;
    let delivered = 0;
    for (let failures = 0; !this.closed;) {
      const out = this.session.outgoing();
      if (!out || out.seq === delivered) break;
      try {
        const res = await this.#post("ops", out);
        if (res.ok) {
          delivered = out.seq;
          failures = 0;
          continue; // the next edit may have been waiting already
        }
        if (res.status >= 400 && res.status < 500) {
          this.fatal(await problem(res));
          break;
        }
      } catch { /* offline */ }
      await sleep(backoff(failures++));
    }
    this.sending = false;
  }

  /** Tells the others where our caret is; only the latest position matters. */
  async sendCaret(caret) {
    this.caret = caret;
    if (this.caretBusy) return;
    this.caretBusy = true;
    while (this.caret && !this.closed) {
      const c = this.caret;
      this.caret = null;
      try {
        await this.#post("caret", c);
      } catch { /* the next move will do */ }
      await sleep(60);
    }
    this.caretBusy = false;
  }

  #post(what, body) {
    return this.fetch(`${this.base}/${what}`, {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Client": this.secret },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(SILENCE_MS),
    });
  }
}

async function problem(res) {
  try {
    return (await res.json()).error;
  } catch {
    return `The server answered with status ${res.status}.`;
  }
}
