import assert from "node:assert/strict";
import { test } from "node:test";
import { compose, fromWire, insert, make, retain, toWire, transform, after, del } from "../web/ot.js";
import { Connection } from "../web/connection.js";
import { Session } from "../web/session.js";
import { difference, replaceRange, setHeading, splitLine, toLines, toggleInline, typingAttrs, endOfChange } from "../web/lines.js";
import { doc, key, random, randomEdit, text } from "./helpers.mjs";

const EMPTY = [{ i: "\n" }];

/** The server's part of the protocol, in memory. */
class Server {
  doc = fromWire(EMPTY);
  log = [];
  seqs = new Map();
  submit(client, { seq, rev, op }) {
    if (seq <= (this.seqs.get(client) ?? 0)) return;
    op = fromWire(op);
    for (const e of this.log.slice(rev)) [, op] = transform(e.op, op);
    this.doc = compose(this.doc, op);
    this.seqs.set(client, seq);
    this.log.push({ client, seq, op });
  }
}

test("everyone ends up with the same document", () => {
  for (let seed = 0; seed < 1500; seed++) {
    const r = random(seed);
    const server = new Server();
    const tabs = [0, 1, 2].map((id) => ({ id, s: new Session({ rev: 0, content: EMPTY }) }));
    const step = ({ id, s }) => {
      // Any of these can happen at any time, so messages are late, repeated
      // and answered in bursts.
      if (r.chance(0.5)) s.edit(randomEdit(r, s.doc), null);
      else if (r.chance(0.2)) r.chance(0.6) ? s.undo() : s.redo();
      if (r.chance(0.5) && s.outgoing()) server.submit(id, s.outgoing());
      if (r.chance(0.5)) catchUp({ id, s }, r.int(4));
    };
    const catchUp = ({ id, s }, n) => {
      // Starts a little early now and then, as after a reconnect.
      for (let rev = Math.max(0, s.rev - r.int(2)); n > 0 && rev < server.log.length; rev++, n--) {
        const e = server.log[rev];
        s.receive({ type: "op", rev: rev + 1, client: e.client, mine: e.client === id, seq: e.seq, op: toWire(e.op) });
      }
    };
    for (let i = 0; i < 60; i++) step(r.pick(tabs));
    while (tabs.some(({ s }) => !s.saved || s.rev < server.log.length)) {
      for (const t of tabs) {
        if (t.s.outgoing()) server.submit(t.id, t.s.outgoing());
        catchUp(t, Infinity);
      }
    }
    for (const { s } of tabs) assert.equal(key(s.doc), key(server.doc), `seed ${seed}`);
    assert.ok(text(server.doc).endsWith("\n"));
  }
});

const open = (d = doc(["\n"]), more = {}) => new Session({ rev: 0, content: toWire(d), ...more });
const type = (s, at, t, now) => s.edit(make(retain(at), insert(t), retain(after(s.doc) - at)), "type", now);
const from = (s, op, client = "x") => s.receive({ type: "op", rev: s.rev + 1, client, op: toWire(op) });

test("one edit is in flight at a time, and the rest is sent as one", () => {
  let sent = 0;
  const s = new Session({ rev: 0, content: EMPTY }, { send: () => sent++ });
  type(s, 0, "a"); type(s, 1, "b"); type(s, 2, "c");
  assert.equal(sent, 1);
  assert.deepEqual(s.outgoing(), { seq: 1, rev: 0, op: [{ i: "a" }, { r: 1 }] });
  s.receive({ type: "op", rev: 1, mine: true, seq: 1 });
  assert.deepEqual(s.outgoing(), { seq: 2, rev: 1, op: [{ r: 1 }, { i: "bc" }, { r: 1 }] });
  s.receive({ type: "op", rev: 2, mine: true, seq: 2 });
  assert.ok(s.saved);
  assert.equal(sent, 2);
});

test("typing and deleting again leaves nothing to send", () => {
  const s = open();
  type(s, 0, "a"); type(s, 1, "b");
  s.undo();
  s.receive({ type: "op", rev: 1, mine: true, seq: 1 });
  assert.equal(text(s.doc), "\n");
  assert.deepEqual(s.outgoing().op, [{ d: 1 }, { r: 1 }]);
  type(s, 0, "z", 1);
  s.edit(make(del(1), retain(1)));
  s.receive({ type: "op", rev: 2, mine: true, seq: 2 });
  assert.ok(s.saved);
});

test("an accepted edit is not sent again while waiting to see it on the stream", async () => {
  const s = open();
  let posts = 0;
  const fetch = async () => {
    if (++posts === 1) throw new TypeError("offline");
    if (posts === 5) connection.close(); // or this would go on for ever
    return { ok: true };
  };
  const connection = new Connection({ base: "", session: s, fetch, fatal: assert.fail });
  type(s, 0, "a");
  await connection.push();
  assert.equal(posts, 2);
});

test("undo takes back only your own edits", () => {
  const s = open(doc(["one\n"]));
  type(s, 3, " two", 0);
  from(s, make(insert("zero "), retain(4)));
  type(s, 12, "!", 5000);
  assert.equal(text(s.doc), "zero one two!\n");
  s.undo();
  assert.equal(text(s.doc), "zero one two\n");
  s.undo();
  assert.equal(text(s.doc), "zero one\n");
  assert.equal(s.undo(), null);
  from(s, make(retain(8), insert("?"), retain(after(s.doc) - 8)));
  s.redo(); s.redo();
  assert.equal(text(s.doc).replace("?", ""), "zero one two!\n");
  assert.equal(s.redo(), null);
});

test("undo skips steps that others have already undone", () => {
  const s = open(doc(["ab\n"]));
  type(s, 0, "x", 0);
  type(s, 3, "y", 5000);
  s.receive({ type: "op", rev: 1, mine: true, seq: 1 });
  s.receive({ type: "op", rev: 2, mine: true, seq: 2 });
  from(s, make(retain(3), del(1), retain(1)));
  s.undo();
  assert.equal(text(s.doc), "ab\n");
});

test("quick typing is one undo step; a pause or another kind starts a new one", () => {
  const s = open();
  type(s, 0, "a", 0); type(s, 1, "b", 500); type(s, 2, "c", 1000); type(s, 3, "d", 3000);
  s.edit(make(retain(3), del(1), retain(1)), "erase", 3100);
  const seen = [];
  while (s.undo()) seen.push(text(s.doc));
  assert.deepEqual(seen, ["abcd\n", "abc\n", "\n"]);
  while (s.redo()) seen.push(text(s.doc));
  assert.deepEqual(seen.slice(3), ["abc\n", "abcd\n", "abc\n"]);
  s.undo();
  type(s, 0, "z", 9000);
  assert.equal(s.redo(), null, "a new edit ends redoing");
});

test("the length limit refuses growth, not repair", () => {
  const s = open(doc(["abcdef\n"]), { maxLen: 7 });
  assert.equal(type(s, 0, "x"), false);
  assert.ok(s.saved);
  assert.equal(s.edit(make(del(2), retain(5))), true);
  assert.equal(type(s, 0, "xy"), true);
  s.undos.push(make(insert("too long"), retain(7)));
  assert.equal(s.undo(), null);
  assert.equal(text(s.doc), "xycdef\n");
});

test("other people's carets follow the text, past edits still on their way", () => {
  const s = open(doc(["abc\n"]));
  type(s, 0, "12"); // in flight
  type(s, 2, "3"); // waiting
  s.receive({ type: "caret", client: "x", name: "X", anchor: 1, head: 2 });
  assert.deepEqual(s.carets.get("x"), { name: "X", anchor: 4, head: 5 });
  from(s, make(retain(2), insert("Q"), retain(2)), "x");
  assert.deepEqual(s.carets.get("x"), { name: "X", anchor: 4, head: 6 });
  s.receive({ type: "caret", client: "x", gone: true });
  assert.equal(s.carets.size, 0);
});

// -------------------------------------------------------------- lines.js

const does = (d, op) => key(compose(d, op));
const T = (...parts) => key(doc(...parts));

test("lines", () => {
  const d = doc(["one\n", { h: 1 }], ["b😀", { b: 1 }], ["x\n\n"]);
  assert.deepEqual(toLines(d).map(({ start, length, h, runs }) => [start, length, h, runs.map((r) => r.text)]),
    [[0, 3, 1, ["one"]], [4, 3, 0, ["b😀", "x"]], [8, 0, 0, []]]);
});

test("Enter ends a heading, but splits one in the middle", () => {
  const H = { h: 2 };
  const d = doc(["Title"], ["\n", H], ["x\n"]);
  assert.equal(does(d, splitLine(d, toLines(d), 5, 5)), T(["Title"], ["\n", H], ["\nx\n"]));
  assert.equal(does(d, splitLine(d, toLines(d), 2, 2)), T(["Ti"], ["\n", H], ["tle"], ["\n", H], ["x\n"]));
  assert.equal(does(d, splitLine(d, toLines(d), 0, 0)), T(["\nTitle"], ["\n", H], ["x\n"]));
});

test("joining lines keeps the first line's style", () => {
  const d = doc(["AB"], ["\n", { h: 1 }], ["cd\n"]);
  const cut = (a, b, t = "") => does(d, replaceRange(d, toLines(d), a, b, t));
  assert.equal(cut(2, 3), T(["ABcd"], ["\n", { h: 1 }]));
  assert.equal(cut(0, 3), T(["cd\n"]));
  assert.equal(cut(1, 1, "\r\nx"), T(["A"], ["\n", { h: 1 }], ["xB"], ["\n", { h: 1 }], ["cd\n"]));
  assert.equal(cut(4, 4, "\0\x07"), key(d));
});

test("formatting commands", () => {
  const d = doc(["ab", { b: 1 }], ["cd\nef\n"]);
  assert.equal(does(d, toggleInline(d, 0, 4, "b")), T(["abcd", { b: 1 }], ["\nef\n"]));
  assert.equal(does(d, toggleInline(d, 0, 2, "b")), T(["abcd\nef\n"]));
  assert.equal(does(d, setHeading(d, toLines(d), 1, 5, 3)),
    T(["ab", { b: 1 }], ["cd"], ["\n", { h: 3 }], ["ef"], ["\n", { h: 3 }]));
  assert.deepEqual([0, 2, 3, 5].map((p) => typingAttrs(d, toLines(d), p).b ?? 0), [1, 1, 0, 0]);
  const two = doc(["a\n"], ["b\n", { b: 1 }]); // at the start of a line, the character after counts
  assert.deepEqual(typingAttrs(two, toLines(two), 2), { b: 1 });
});

test("restoring an old version", () => {
  const r = random(9);
  let a = fromWire(EMPTY), b = a;
  for (let i = 0; i < 3000; i++) {
    a = compose(a, randomEdit(r, a));
    if (r.chance(0.1)) b = a;
    if (after(a) > 60) a = fromWire(EMPTY);
    assert.equal(does(a, difference(a, b)), key(b));
  }
  const op = difference(doc(["abXde\n"]), doc(["abYde\n"]));
  assert.deepEqual(toWire(op), [{ r: 2 }, { i: "Y" }, { d: 1 }, { r: 3 }]);
  assert.equal(endOfChange(op), 3);
});

test("a big document stays quick", () => {
  const lines = "lorem ipsum dolor\n".repeat(10_000);
  const d = doc([lines, {}]);
  const start = performance.now();
  compose(doc(["\n"]), difference(doc(["\n"]), d));
  replaceRange(d, toLines(d), 5, 5, lines, { b: 1 });
  assert.ok(performance.now() - start < 3000, `${performance.now() - start} ms`);
});
