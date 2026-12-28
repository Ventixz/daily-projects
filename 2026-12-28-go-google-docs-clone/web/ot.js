// Operational transformation for text with formatting: the same algorithm as
// ot/op.go, checked against it by TestJavaScriptAgrees. See that file for what
// the pieces mean.
//
// An op is an array of components:
//   {r: n, a?}      keep n characters, perhaps changing formatting
//   {i: chars, a?}  insert; chars is an array of single code points
//   {d: n}          delete n characters
// a is {b, i, u, h}; 0 or missing = says nothing, -1 = remove.

const KEYS = ["b", "i", "u", "h"];

const zip = (a = {}, b = {}, f) => {
  const out = {};
  for (const k of KEYS) {
    const v = f(a[k] ?? 0, b[k] ?? 0);
    if (v) out[k] = v;
  }
  return out;
};
const then = (a, b) => zip(a, b, (x, y) => y || x);
const without = (a, b) => zip(a, b, (x, y) => (y ? 0 : x));
const settled = (a) => zip(a, a, (x) => Math.max(x, 0));
const undoing = (a, old) =>
  zip(a, old, (x, was) => (x === 0 || Math.max(x, 0) === was ? 0 : was || -1));
export const sameAttrs = (a = {}, b = {}) => KEYS.every((k) => (a[k] ?? 0) === (b[k] ?? 0));

const size = (c) => (c ? (c.r ?? 0) + (c.d ?? 0) + (c.i?.length ?? 0) : 0);

const withAttrs = (c, a) => {
  const { a: _, ...rest } = c;
  return a && KEYS.some((k) => a[k]) ? { ...rest, a } : rest;
};

function split(c, n) {
  if (c.r) return [{ ...c, r: n }, { ...c, r: c.r - n }];
  if (c.d) return [{ d: n }, { d: c.d - n }];
  return [{ ...c, i: c.i.slice(0, n) }, { ...c, i: c.i.slice(n) }];
}

// Which op an array of characters was made for. That op may grow it in place;
// for any other op it's shared, and joining copies it first.
const owner = new WeakMap();

function push(op, c) {
  if (!size(c)) return;
  let at = op.length;
  if (c.i && op[at - 1]?.d) at--;
  const p = op[at - 1];
  if (p) {
    if (c.d && p.d) return void (op[at - 1] = { d: p.d + c.d });
    if (c.r && p.r && sameAttrs(p.a, c.a)) return void (op[at - 1] = { ...p, r: p.r + c.r });
    if (c.i && p.i && sameAttrs(p.a, c.a)) {
      if (owner.get(p.i) !== op) {
        op[at - 1] = { ...p, i: p.i.slice() };
        owner.set(op[at - 1].i, op);
      }
      for (const ch of c.i) op[at - 1].i.push(ch);
      return;
    }
  }
  op.splice(at, 0, c);
}

export const retain = (n, a) => withAttrs({ r: n }, a);
export const insert = (text, a) => withAttrs({ i: chars(text) }, a);
export const del = (n) => ({ d: n });
/** Splits text into code points. Half an emoji becomes U+FFFD, as it would in Go. */
export const chars = (text) => Array.from(text.toWellFormed());

/** Joins components into an op. (Takes an array: spreading 200,000 arguments overflows the stack.) */
export function build(components) {
  const op = [];
  for (const c of components) push(op, c.a ? withAttrs(c, c.a) : c);
  return op;
}
export const make = (...components) => build(components);

export const fromWire = (op) => build(op.map((c) => (c.i ? insert(c.i, c.a) : c)));
export const toWire = (op) => op.map((c) => (c.i ? { ...c, i: c.i.join("") } : c));

export const before = (op) => op.reduce((n, c) => n + (c.r ?? 0) + (c.d ?? 0), 0);
export const after = (op) => op.reduce((n, c) => n + (c.r ?? 0) + (c.i?.length ?? 0), 0);
export const isNoop = (op) => op.every((c) => c.r && !c.a);

class Cursor {
  constructor(op) {
    this.op = op;
    this.next = 0;
    this.cur = null;
  }
  peek() {
    if (!size(this.cur)) this.cur = this.op[this.next++] ?? null;
    return this.cur;
  }
  take(n) {
    const c = this.peek();
    if (size(c) === n) {
      this.cur = null;
      return c;
    }
    const [head, tail] = split(c, n);
    this.cur = tail;
    return head;
  }
}

export function compose(a, b) {
  if (after(a) !== before(b)) throw new Error("compose: lengths differ");
  const out = [];
  const x = new Cursor(a), y = new Cursor(b);
  for (;;) {
    const p = x.peek(), q = y.peek();
    if (p?.d) { push(out, x.take(p.d)); continue; }
    if (q?.i) { push(out, y.take(q.i.length)); continue; }
    if (!p) return out;
    const n = Math.min(size(p), size(q));
    const c = x.take(n), d = y.take(n);
    if (d.r) {
      const merged = then(c.a, d.a);
      push(out, withAttrs(c, c.i ? settled(merged) : merged));
    } else if (c.r) push(out, d);
  }
}

/** Returns [first', second'] so that first·second' equals second·first'. */
export function transform(first, second) {
  if (before(first) !== before(second)) throw new Error("transform: lengths differ");
  const f = [], s = [];
  const x = new Cursor(first), y = new Cursor(second);
  for (;;) {
    const p = x.peek(), q = y.peek();
    if (p?.i) { push(s, { r: p.i.length }); push(f, x.take(p.i.length)); continue; }
    if (q?.i) { push(f, { r: q.i.length }); push(s, y.take(q.i.length)); continue; }
    if (!p) return [f, s];
    const n = Math.min(size(p), size(q));
    const c = x.take(n), d = y.take(n);
    if (c.d && d.d) continue;
    if (c.d) push(f, c);
    else if (d.d) push(s, d);
    else {
      push(f, withAttrs(c, without(c.a, d.a)));
      push(s, d);
    }
  }
}

export function invert(op, doc) {
  if (before(op) !== after(doc)) throw new Error("invert: lengths differ");
  const out = [];
  const d = new Cursor(doc);
  for (const c of op) {
    if (c.i) { push(out, { d: c.i.length }); continue; }
    for (let left = size(c); left > 0;) {
      const old = d.take(Math.min(left, size(d.peek())));
      left -= old.i.length;
      push(out, c.d ? old : withAttrs({ r: old.i.length }, undoing(c.a, old.a)));
    }
  }
  return out;
}

export function move(op, pos, own) {
  let at = 0, out = pos;
  for (const c of op) {
    if (at > pos) break;
    if (c.i) {
      if (at < pos || own) out += c.i.length;
    } else if (c.d) {
      out -= Math.min(c.d, pos - at);
      at += c.d;
    } else at += c.r;
  }
  return out;
}
