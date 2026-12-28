// Run by TestJavaScriptAgrees in ot/op_test.go: does web/ot.js give the same
// ops as the Go code for every case on standard input?
import { createInterface } from "node:readline";
import { compose, fromWire, invert, move, toWire, transform } from "../web/ot.js";

const KEYS = ["b", "i", "u", "h"];
const plain = (op) => JSON.stringify(toWire(op).map(({ r, i, d, a }) => [r, i, d, a && KEYS.map((k) => a[k] ?? 0)]));
let n = 0;
for await (const line of createInterface({ input: process.stdin })) {
  const c = JSON.parse(line);
  const [doc, a, b] = [c.Doc, c.A, c.B].map(fromWire);
  const [a2, b2] = transform(a, b);
  const got = { A2: a2, B2: b2, AB: compose(a, b2), U: invert(a, doc) };
  for (const [name, op] of Object.entries(got)) {
    if (plain(op) !== plain(fromWire(c[name]))) {
      console.log(`${name} differs: ${JSON.stringify(toWire(op))}\n${line}`);
      process.exit(1);
    }
  }
  if (move(a, c.Pos, c.Own) !== c.Move) {
    console.log(`move differs: ${move(a, c.Pos, c.Own)}\n${line}`);
    process.exit(1);
  }
  n++;
}
console.log(`${n} agree`);
