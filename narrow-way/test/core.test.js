const test = require("node:test");
const assert = require("node:assert/strict");
const NW = require("../core.js");

const P = Object.fromEntries(NW.BANK.map((p) => [p.id, p]));
const m = (id, text) => NW.match(P[id], text).name || null;

test("no alias collides across two answers in one prompt", () => {
  const bad = NW.BANK.flatMap((p) => p.collisions.map((c) => `${p.id} -> ${c}`));
  assert.deepEqual(bad, []);
});

test("every prompt has unique ids, a question, a reference and enough answers", () => {
  const ids = new Set();
  for (const p of NW.BANK) {
    assert.ok(!ids.has(p.id), p.id); ids.add(p.id);
    assert.ok(p.q && p.ref && p.g, p.id);
    assert.ok(p.names.length >= 5, `${p.id} has ${p.names.length}`);
  }
  assert.ok(NW.BANK.length >= 30);
});

test("normalisation: case, punctuation, numbers, titles, plurals", () => {
  assert.equal(m("books", "first corinthians"), "1 Corinthians");
  assert.equal(m("books", "I Samuel"), "1 Samuel");
  assert.equal(m("books", "  2nd   KINGS "), "2 Kings");
  assert.equal(m("books", "The Book of Revelations"), "Revelation");
  assert.equal(m("books", "psalm"), "Psalms");
  assert.equal(m("books", "Song of Songs"), "Song of Solomon");
  assert.equal(m("books", "Ecclesiasticus"), "Sirach");
  assert.equal(m("apostles", "St. Peter"), "Peter");
  assert.equal(m("apostles", "Cephas"), "Peter");
  assert.equal(m("apostles", "Nathanael"), "Bartholomew");
  assert.equal(m("apostles", "Judas"), "Judas Iscariot");
  assert.equal(m("plagues", "lice"), "Gnats");
  assert.equal(m("plagues", "frog"), "Frogs");
  assert.equal(m("plagues", "death of the first-born"), "Death of the firstborn");
  assert.equal(m("fruit", "longsuffering"), "Patience");
  assert.equal(m("fruit", "Self Control"), "Self-control");
  assert.equal(m("kings", "King Jeroboam II"), "Jeroboam II");
  assert.equal(m("kings", "jeroboam"), "Jeroboam");
  assert.equal(m("mountains", "Mt. Sinai"), "Sinai");
  assert.equal(m("mountains", "Mount of Olives"), "Mount of Olives");
  assert.equal(m("prophets", "Elias"), "Elijah");
  assert.equal(m("raised", "Jairus' daughter"), "Jairus's daughter");
  assert.equal(m("miracles", "Feeding of the 5,000"), "Feeding the 5,000");
  assert.equal(m("miracles", "Jesus healed ten lepers"), "Ten lepers");
  assert.equal(m("miracles", "raising of Lazarus"), "Raising Lazarus");
  assert.equal(m("parables", "The Parable of the Good Samaritan"), "Good Samaritan");
  assert.equal(m("commandments", "Thou shalt not kill"), "Do not murder");
  assert.equal(m("commandments", "Thou shalt have no other gods before me"), "No other gods");
  assert.equal(m("commandments", "Honour thy father and thy mother"), "Honour your parents");
  assert.equal(m("commandments", "Remember the sabbath day, to keep it holy"), "Keep the Sabbath");
  assert.equal(m("commandments", "Thou shalt not bear false witness against thy neighbour"), "Do not lie");
  assert.equal(m("iam", "I am the bread of life"), "Bread of life");
  assert.equal(m("iam", "the way, the truth, and the life"), "Way, the truth and the life");
  assert.equal(m("animals", "lions"), "Lion");
  assert.equal(m("animals", "a whale"), "Great fish");
  assert.equal(m("food", "fishes"), "Fish");
});

test("typos within edit distance are forgiven, wild guesses are not", () => {
  assert.equal(m("books", "Deuteronmy"), "Deuteronomy");
  assert.equal(m("books", "Leviticuss"), "Leviticus");
  assert.equal(m("apostles", "Bartholemew"), "Bartholomew");
  assert.equal(m("judges", "Jeptha"), "Jephthah");
  assert.equal(m("books", "Hezekiah"), null);
  assert.equal(m("books", "Gen"), null);
  assert.equal(m("jacob", "Moses"), null);
  assert.equal(m("apostles", "Paul"), null);
  assert.equal(m("books", ""), null);
  assert.equal(m("books", "!!!"), null);
});

test("a tie between two answers is rejected as ambiguous", () => {
  const r = NW.match(P.books, "5 kings"); // one edit from 1, 2, 3 and 4 Kings
  assert.equal(r.i, -1);
  assert.equal(NW.match(P.books, "3 kings").name, "1 Kings"); // Douay name, exact
  assert.equal(NW.match(P.onechapter, "John").i, -1); // 2 John or 3 John?
});

test("metres are bounded, monotonic in share, and the summit is reachable", () => {
  const { stepMax, minFrac, perDay, summit } = NW.CFG;
  let last = Infinity;
  for (let s = 0.0005; s <= 1; s *= 1.3) {
    const v = NW.metresFor(s);
    assert.ok(v >= Math.round(stepMax * minFrac) && v <= stepMax, `${s} -> ${v}`);
    assert.ok(v <= last); last = v;
  }
  assert.equal(NW.metresFor(0.01), stepMax);
  assert.equal(NW.metresFor(1), Math.round(stepMax * minFrac));
  assert.ok(stepMax * perDay >= summit);
});

test("cold start: top-of-mind answers score less than obscure ones", () => {
  const p = P.books;
  const gen = NW.score(p, NW.match(p, "Genesis").i, {}, 0);
  const exo = NW.score(p, NW.match(p, "Exodus").i, {}, 0);
  const obad = NW.score(p, NW.match(p, "Obadiah").i, {}, 0);
  assert.ok(gen < exo && exo < obad, `${gen} ${exo} ${obad}`);
  assert.equal(obad, NW.CFG.stepMax);
  assert.equal(NW.score(p, -1, {}, 0), 0);
});

test("real counts take over from the prior as climbers arrive", () => {
  const p = P.judges;
  const ibzan = NW.match(p, "Ibzan").i;
  const fresh = NW.score(p, ibzan, {}, 0);
  const crowded = NW.score(p, ibzan, { [ibzan]: 40 }, 50);
  assert.equal(fresh, NW.CFG.stepMax);
  assert.ok(crowded < 120, `crowded Ibzan scored ${crowded}`);
});

test("daily pick is deterministic, seven long, one prompt per group", () => {
  for (const key of ["2026-12-02", "2026-12-03", "2027-01-01", "2030-06-15"]) {
    const a = NW.daily(key), b = NW.daily(key);
    assert.deepEqual(a.map((p) => p.id), b.map((p) => p.id));
    assert.equal(a.length, NW.CFG.perDay);
    assert.equal(new Set(a.map((p) => p.g)).size, a.length);
  }
  assert.notDeepEqual(NW.daily("2026-12-02").map((p) => p.id), NW.daily("2026-12-03").map((p) => p.id));
});

test("tally skips the viewer, timeouts and junk; streak counts back from today", () => {
  const recs = [
    { id: "me", a: [1, 1, 1, 1, 1, 1, 1] },
    { id: "u1", a: [2, -1, 3, null] },
    { id: "u2", a: [2, 4, "x"] },
    null, { id: "u3" },
  ];
  const { counts, totals } = NW.tally(recs, "me");
  assert.deepEqual(counts[0], { 2: 2 });
  assert.deepEqual(totals.slice(0, 3), [2, 1, 1]);
  assert.equal(NW.streak({ "2026-12-02": 1, "2026-12-01": 1, "2026-11-29": 1 }, "2026-12-02"), 2);
  assert.equal(NW.streak({}, "2026-12-02"), 0);
});
