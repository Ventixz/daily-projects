import { after, compose, make, retain, insert, del } from "../web/ot.js";

/** A small seeded generator, so that a failure can be replayed. */
export function random(seed) {
  let s = seed >>> 0;
  const next = () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32;
  };
  const int = (n) => Math.floor(next() * n);
  return { int, chance: (p) => next() < p, pick: (xs) => xs[int(xs.length)] };
}

export function randomEdit(r, doc) {
  const total = after(doc);
  const from = r.int(total), n = r.int(Math.min(6, total - from));
  const rest = (k) => retain(total - from - k);
  switch (r.int(5)) {
    case 0: return make(retain(from), del(n), rest(n));
    case 1: return make(retain(from), retain(n, { [r.pick(["b", "i", "u"])]: r.pick([1, -1]) }), rest(n));
    default: return make(retain(from), insert(r.pick(["a", "bc", "é😀", "x\ny"]), r.pick([{}, { b: 1 }])), rest(0));
  }
}

export const key = (doc) => JSON.stringify(doc.map(({ i, a = {} }) => [i.join(""), a.b ?? 0, a.i ?? 0, a.u ?? 0, a.h ?? 0]));
export const doc = (...parts) => make(...parts.map(([text, a]) => insert(text, a)));
export const text = (d) => d.flatMap((c) => c.i).join("");
export { compose };
