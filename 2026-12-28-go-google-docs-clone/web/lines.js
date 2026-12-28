// Questions about a document, and edits made from "replace this range" and the
// like. Positions count code points. No DOM.

import { after, build, chars, del, make, retain, sameAttrs } from "./ot.js";

/** Splits a document into lines: {start, length, h, runs: [{text, a}]}. */
export function toLines(doc) {
  const lines = [];
  let line = { start: 0, length: 0, h: 0, runs: [] };
  for (const { i, a = {} } of doc) {
    for (let from = 0; from < i.length;) {
      let to = i.indexOf("\n", from);
      if (to < 0) to = i.length;
      if (to > from) {
        line.runs.push({ text: i.slice(from, to).join(""), a });
        line.length += to - from;
      }
      if (to < i.length) {
        line.h = a.h ?? 0;
        lines.push(line);
        line = { start: line.start + line.length + 1, length: 0, h: 0, runs: [] };
        to++;
      }
      from = to;
    }
  }
  return lines;
}

/** Index of the line that position pos is on. */
export function lineAt(lines, pos) {
  let lo = 0, hi = lines.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (lines[mid].start <= pos) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

/** The characters from..to as [char, attrs] pairs. */
export function slice(doc, from, to) {
  const out = [];
  let at = 0;
  for (const { i, a = {} } of doc) {
    for (let k = Math.max(from - at, 0); k < i.length && at + k < to; k++) out.push([i[k], a]);
    at += i.length;
    if (at >= to) break;
  }
  return out;
}
export const textOf = (doc, from, to) => slice(doc, from, to).map(([c]) => c).join("");

const inline = ({ b, i, u } = {}) => ({ ...(b && { b }), ...(i && { i }), ...(u && { u }) });

/** The formatting typed text gets at pos: that of the character before it. */
export function typingAttrs(doc, lines, pos) {
  const line = lines[lineAt(lines, pos)];
  const at = pos > line.start ? pos - 1 : pos;
  const [[char, a]] = slice(doc, at, at + 1);
  return char === "\n" ? {} : inline(a);
}

/** Replaces from..to with text. */
export function replaceRange(doc, lines, from, to, text, a = {}) {
  const total = after(doc);
  const first = lines[lineAt(lines, from)], last = lines[lineAt(lines, to)];
  const parts = [retain(from)];
  for (const piece of text.replace(/\r\n?/g, "\n").replace(/[\0-\x08\x0b-\x1f]/g, "").split(/(\n)/)) {
    if (piece) parts.push({ i: chars(piece), a: piece === "\n" ? { h: first.h } : inline(a) });
  }
  parts.push(del(to - from));
  const end = last.start + last.length; // the '\n' that ends up closing the line
  // Joining two lines keeps the first one's style, unless nothing is left of it.
  const h = from > first.start && first.h !== last.h ? { h: first.h || -1 } : {};
  parts.push(retain(end - to), retain(1, h), retain(total - end - 1));
  return build(parts);
}

/** Enter. After a heading comes ordinary text. */
export function splitLine(doc, lines, from, to) {
  const first = lines[lineAt(lines, from)], last = lines[lineAt(lines, to)];
  const end = last.start + last.length;
  const plain = first.h && to === end && from > first.start;
  return make(
    retain(from), { i: ["\n"], a: { h: from > first.start ? first.h : 0 } }, del(to - from), retain(end - to),
    retain(1, plain ? (last.h ? { h: -1 } : {}) : from > first.start && first.h !== last.h ? { h: first.h || -1 } : {}),
    retain(after(doc) - end - 1),
  );
}

/** Turns bold, italic or underline on for a range, or off if all of it has it. */
export function toggleInline(doc, from, to, key) {
  const on = hasInline(doc, from, to, key);
  return make(retain(from), retain(to - from, { [key]: on ? -1 : 1 }), retain(after(doc) - to));
}
export function hasInline(doc, from, to, key) {
  const text = slice(doc, from, to).filter(([c]) => c !== "\n");
  return text.length > 0 && text.every(([, a]) => a[key]);
}

export function setHeading(doc, lines, from, to, h) {
  const parts = [];
  let at = 0;
  for (let n = lineAt(lines, from); n <= lineAt(lines, to); n++) {
    const end = lines[n].start + lines[n].length;
    parts.push(retain(end - at), retain(1, lines[n].h === h ? {} : { h: h || -1 }));
    at = end + 1;
  }
  parts.push(retain(after(doc) - at));
  return build(parts);
}

/** An edit that turns doc into target, leaving alone what they share at both ends. */
export function difference(doc, target) {
  const a = slice(doc, 0, after(doc)), b = slice(target, 0, after(target));
  const same = (x, y) => x[0] === y[0] && sameAttrs(x[1], y[1]);
  // The last newline can't be replaced, only restyled.
  const was = a.pop()[1].h ?? 0, is = b.pop()[1].h ?? 0;
  let head = 0, tail = 0;
  while (head < a.length && head < b.length && same(a[head], b[head])) head++;
  while (tail < a.length - head && tail < b.length - head && same(a.at(-1 - tail), b.at(-1 - tail))) tail++;
  return build([
    retain(head),
    ...b.slice(head, b.length - tail).map(([c, attrs]) => ({ i: [c], a: attrs })),
    del(a.length - tail - head),
    retain(tail),
    retain(1, was === is ? {} : { h: is || -1 }),
  ]);
}

/** Where a caret belongs after an undo: at the end of the last change. */
export function endOfChange(op) {
  let at = 0, end = 0;
  for (const c of op) {
    if (c.i) end = at += c.i.length;
    else if (c.d) end = at;
    else {
      at += c.r;
      if (c.a) end = at;
    }
  }
  return end;
}
