// One browser tab's copy of the document, and the bookkeeping that keeps it in
// step with the server. No DOM and no network in here, so the tests can run
// thousands of them against each other.
//
// Local edits show at once. They reach the server one at a time:
//
//   server's document (rev) → inflight → buffer → what's on the screen
//
// inflight has been sent and not yet come back; buffer collects everything
// typed in the meantime. An edit from someone else applies to the server's
// document, so it is transformed past both before it touches the screen.

import { after, before, compose, fromWire, invert, isNoop, move, toWire, transform } from "./ot.js";

const GROUP_MS = 800; // typing without a pause this long is one undo step
const MAX_UNDO = 200;

export class Session {
  /**
   * send() is called when there is something new in outgoing().
   * changed(op, local) is called after the document changed.
   */
  constructor({ rev, content, maxLen = Infinity }, { send = () => {}, changed = () => {} } = {}) {
    this.rev = rev;
    this.doc = fromWire(content);
    this.maxLen = maxLen;
    this.send = send;
    this.changed = changed;
    this.seq = 0;
    this.inflight = null;
    this.buffer = null;
    this.undos = [];
    this.redos = [];
    this.carets = new Map(); // other people's, in positions of this.doc
    this.group = null;
  }

  get saved() {
    return !this.inflight && !this.buffer;
  }

  /** What to POST. Asked for afresh on every retry, since rev moves on. */
  outgoing() {
    return this.inflight && { seq: this.seq, rev: this.rev, op: toWire(this.inflight) };
  }

  /** Applies a local edit. kind groups undo steps: runs of one kind merge. */
  edit(op, kind = null, now = Date.now()) {
    if (isNoop(op)) return true;
    if (this.#tooLong(op)) return false;
    const undo = invert(op, this.doc);
    const g = this.group;
    if (kind && g?.kind === kind && now - g.at < GROUP_MS && this.undos.length) {
      this.undos.push(compose(undo, this.undos.pop()));
    } else {
      this.undos.push(undo);
      if (this.undos.length > MAX_UNDO) this.undos.shift();
    }
    this.group = { kind, at: now };
    this.redos = [];
    this.#applyLocal(op);
    return true;
  }

  undo() { return this.#travel(this.undos, this.redos); }
  redo() { return this.#travel(this.redos, this.undos); }

  // Returns the op it applied, or null if there was nothing (left) to do.
  #travel(from, to) {
    this.group = null;
    while (from.length) {
      const op = from.at(-1);
      if (!isNoop(op) && this.#tooLong(op)) return null;
      from.pop();
      if (isNoop(op)) continue; // others have already undone it, so to speak
      to.push(invert(op, this.doc));
      this.#applyLocal(op);
      return op;
    }
    return null;
  }

  #tooLong(op) {
    return after(op) > this.maxLen && after(op) > before(op);
  }

  #applyLocal(op) {
    this.doc = compose(this.doc, op);
    this.buffer = this.buffer ? compose(this.buffer, op) : op;
    this.#moveCarets(op, null);
    this.#flush();
    this.changed(op, true);
  }

  #flush() {
    if (this.inflight || !this.buffer) return;
    if (!isNoop(this.buffer)) {
      this.inflight = this.buffer;
      this.seq++;
    }
    this.buffer = null;
    if (this.inflight) this.send();
  }

  /** Handles one message of the server's stream. */
  receive(msg) {
    if (msg.type === "op") this.#receiveOp(msg);
    else if (msg.type === "caret") this.#receiveCaret(msg);
  }

  #receiveOp(msg) {
    if (msg.rev <= this.rev) return; // seen before a reconnect
    this.rev = msg.rev;
    if (msg.mine) {
      if (!this.inflight || msg.seq !== this.seq) throw new Error("the server confirmed an edit that wasn't sent");
      this.inflight = null;
      this.#flush();
      this.changed(null, false);
      return;
    }
    let op = fromWire(msg.op);
    if (this.inflight) [op, this.inflight] = transform(op, this.inflight);
    if (this.buffer) [op, this.buffer] = transform(op, this.buffer);
    this.doc = compose(this.doc, op);
    this.undos = follow(this.undos, op);
    this.redos = follow(this.redos, op);
    this.#moveCarets(op, msg.client);
    this.changed(op, false);
  }

  #receiveCaret({ client, name, anchor, head, gone }) {
    if (gone) this.carets.delete(client);
    else {
      for (const op of [this.inflight, this.buffer]) {
        if (op) [anchor, head] = [move(op, anchor, false), move(op, head, false)];
      }
      this.carets.set(client, { name, anchor, head });
    }
    this.changed(null, false);
  }

  #moveCarets(op, author) {
    for (const [id, c] of this.carets) {
      c.anchor = move(op, c.anchor, id === author);
      c.head = move(op, c.head, id === author);
    }
  }
}

// Works someone else's edit into an undo stack. The top step applies to the
// document as it is now; each one below applies after those above it have run,
// so the edit is carried down past each step in turn.
function follow(stack, op) {
  const out = new Array(stack.length);
  for (let i = stack.length - 1; i >= 0; i--) [op, out[i]] = transform(op, stack[i]);
  return out;
}
