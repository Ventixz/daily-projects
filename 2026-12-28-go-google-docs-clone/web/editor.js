// The editing surface: a contenteditable element that never edits itself.
// Every input is turned into an op, the op changes the document, and the
// changed lines are drawn again. The one exception is an input method (IME),
// which insists on typing into the page; see compositionend.

import { after, chars, isNoop, move } from "./ot.js";
import {
  endOfChange, hasInline, lineAt, replaceRange, setHeading, splitLine, textOf, toLines, toggleInline, typingAttrs,
} from "./lines.js";

const TAGS = { b: "b", i: "i", u: "u" };
const length = (text) => {
  let n = 0;
  for (const _ of text) n++;
  return n;
};

/** Draws one line. All text goes in as text nodes, never as HTML. */
function drawLine(line) {
  const el = document.createElement(line.h ? `h${line.h}` : "p");
  for (const { text, a } of line.runs) {
    let node = document.createTextNode(text);
    for (const key of Object.keys(TAGS)) {
      if (!a[key]) continue;
      const wrap = document.createElement(TAGS[key]);
      wrap.append(node);
      node = wrap;
    }
    el.append(node);
  }
  if (!line.length) el.append(document.createElement("br")); // gives it height
  return el;
}

export function drawInto(el, doc) {
  el.replaceChildren(...toLines(doc).map(drawLine));
}

export class Editor {
  constructor(el, session, { onSelection = () => {}, onRefused = () => {}, onComposed = () => {} } = {}) {
    Object.assign(this, { el, session, onSelection, onRefused, onComposed });
    this.sel = { anchor: 0, head: 0 };
    this.pending = null; // formatting chosen for the next typed character
    this.composing = false;
    this.drawn = [];
    this.draw();

    el.addEventListener("beforeinput", (e) => this.#beforeInput(e));
    el.addEventListener("keydown", (e) => this.#keyDown(e));
    el.addEventListener("copy", (e) => this.#copy(e));
    el.addEventListener("cut", (e) => {
      this.#copy(e);
      if (this.editable) this.#replace(...this.range, "");
    });
    // Dragging text around would need the browser's own editing.
    el.addEventListener("dragstart", (e) => e.preventDefault());
    el.addEventListener("drop", (e) => e.preventDefault());
    el.addEventListener("compositionstart", () => {
      this.composing = true;
    });
    el.addEventListener("compositionend", () => this.#composed());
    document.addEventListener("selectionchange", () => {
      if (!this.composing && this.#readSelection()) this.onSelection();
    });
  }

  get editable() { return this.el.isContentEditable; }
  set editable(on) { this.el.contentEditable = on ? "true" : "false"; }

  get range() {
    const { anchor, head } = this.sel;
    return [Math.min(anchor, head), Math.max(anchor, head)];
  }

  // ------------------------------------------------------------- drawing

  /** Brings the page in line with the document, touching only changed lines. */
  draw() {
    const doc = this.session.doc;
    this.lines = toLines(doc);
    const keys = this.lines.map((l) => JSON.stringify([l.h, l.runs]));
    const old = this.drawn;
    let head = 0, tail = 0;
    while (head < keys.length && head < old.length && keys[head] === old[head]) head++;
    while (tail < keys.length - head && tail < old.length - head && keys.at(-1 - tail) === old.at(-1 - tail)) tail++;
    const next = this.el.children[old.length - tail] ?? null;
    for (let n = old.length - tail - head; n > 0; n--) this.el.children[head].remove();
    for (const line of this.lines.slice(head, keys.length - tail)) this.el.insertBefore(drawLine(line), next);
    this.drawn = keys;
  }

  /** Redraws after an op, moving our own selection along. */
  changed(op, local) {
    if (op) {
      if (!local) this.sel = { anchor: move(op, this.sel.anchor, false), head: move(op, this.sel.head, false) };
      this.draw();
      this.#showSelection();
    }
  }

  /** Must run before an outside change: selectionchange events arrive late. */
  sync() {
    this.#readSelection();
  }

  // ----------------------------------------------------------- positions

  // starts says where each child of el begins, in code points.
  #position(node, offset, starts = this.lines.map((l) => l.start)) {
    if (node === this.el) {
      if (offset < starts.length) return starts[offset];
      return starts.at(-1) + length(this.el.lastChild.textContent);
    }
    let line = node;
    while (line && line.parentNode !== this.el) line = line.parentNode;
    if (!line) return null; // outside the editor
    const r = document.createRange();
    r.setStart(line, 0);
    r.setEnd(node, offset);
    return starts[Array.prototype.indexOf.call(this.el.children, line)] + length(r.toString());
  }

  #point(pos) {
    const n = lineAt(this.lines, pos);
    const el = this.el.children[n];
    let left = pos - this.lines[n].start;
    const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) {
      const text = walk.currentNode.data;
      const size = length(text);
      if (left <= size) return [walk.currentNode, chars(text).slice(0, left).join("").length];
      left -= size;
    }
    return [el, 0];
  }

  // Returns whether the selection moved.
  #readSelection() {
    const s = getSelection();
    if (!s.rangeCount) return false;
    const anchor = this.#position(s.anchorNode, s.anchorOffset);
    const head = this.#position(s.focusNode, s.focusOffset);
    if (anchor === null || head === null) return false;
    if (anchor === this.sel.anchor && head === this.sel.head) return false;
    this.sel = { anchor, head };
    this.pending = null;
    return true;
  }

  #showSelection() {
    if (document.activeElement !== this.el) return;
    getSelection().setBaseAndExtent(...this.#point(this.sel.anchor), ...this.#point(this.sel.head));
  }

  /** Rectangles, in page pixels, that a range covers; for drawing carets. */
  rects(from, to) {
    const r = document.createRange();
    r.setStart(...this.#point(from));
    r.setEnd(...this.#point(to));
    // Bold text counts twice, once for the element and once for its text.
    const rects = [...new Map([...r.getClientRects()].map((b) => [`${b.x} ${b.width} ${Math.round(b.y)}`, b])).values()];
    if (rects.length || from !== to) return rects;
    const box = this.el.children[lineAt(this.lines, from)].getBoundingClientRect(); // empty line
    return [new DOMRect(box.x, box.y, 0, box.height)];
  }

  // ------------------------------------------------------------- editing

  #edit(op, caret, kind) {
    if (!this.session.edit(op, kind)) {
      this.onRefused();
      return;
    }
    this.#select(caret);
  }

  #select(anchor, head = anchor) {
    this.sel = { anchor, head };
    this.#showSelection();
    this.onSelection();
  }

  #replace(from, to, text, kind) {
    if (from === to && !text) return;
    const { doc } = this.session;
    const a = this.pending ?? typingAttrs(doc, this.lines, from);
    const op = replaceRange(doc, this.lines, from, to, text, a);
    this.#edit(op, move(op, to, true), kind);
    this.pending = null;
  }

  format(key) {
    if (!this.editable || this.composing) return;
    const [from, to] = this.range;
    const { doc } = this.session;
    if (from === to) {
      const a = { ...(this.pending ?? typingAttrs(doc, this.lines, from)) };
      if (a[key]) delete a[key];
      else a[key] = 1;
      this.pending = a;
      this.onSelection();
    } else {
      const { anchor, head } = this.sel;
      this.session.edit(toggleInline(doc, from, to, key));
      this.#select(anchor, head);
    }
  }

  heading(h) {
    if (!this.editable || this.composing) return;
    const { anchor, head } = this.sel;
    this.session.edit(setHeading(this.session.doc, this.lines, ...this.range, h));
    this.#select(anchor, head);
  }

  undo() { this.#travel("undo"); }
  redo() { this.#travel("redo"); }
  #travel(which) {
    if (!this.editable || this.composing) return;
    const op = this.session[which]();
    if (op) this.#select(Math.min(endOfChange(op), after(this.session.doc) - 1));
  }

  /** What the toolbar should show for the current selection. */
  state() {
    const [from, to] = this.range;
    const { doc } = this.session;
    const a = this.pending ?? (from === to ? typingAttrs(doc, this.lines, from) : null);
    const has = (key) => (a ? !!a[key] : hasInline(doc, from, to, key));
    return { b: has("b"), i: has("i"), u: has("u"), h: this.lines[lineAt(this.lines, from)].h };
  }

  #beforeInput(e) {
    if (this.composing || e.inputType === "insertCompositionText") return;
    e.preventDefault();
    this.#readSelection();
    // The browser works out what a key would affect: a whole emoji, the word
    // before the caret, the rest of the line.
    let [from, to] = this.range;
    const [target] = e.getTargetRanges();
    if (target) {
      const a = this.#position(target.startContainer, target.startOffset);
      const b = this.#position(target.endContainer, target.endOffset);
      if (a !== null && b !== null) [from, to] = [Math.min(a, b), Math.max(a, b)];
    }
    const text = e.data ?? e.dataTransfer?.getData("text/plain") ?? "";
    switch (e.inputType) {
      case "insertText":
        return this.#replace(from, to, text, from === to ? "type" : null);
      case "insertReplacementText":
      case "insertFromPaste":
      case "insertFromYank":
        return this.#replace(from, to, text);
      case "insertParagraph":
      case "insertLineBreak": {
        const op = splitLine(this.session.doc, this.lines, from, to);
        return this.#edit(op, from + 1);
      }
    }
    if (e.inputType.startsWith("delete")) this.#replace(from, to, "", e.inputType);
  }

  #keyDown(e) {
    if (!(e.ctrlKey || e.metaKey) || e.getModifierState("AltGraph")) return;
    const key = e.key.toLowerCase();
    let run;
    if (e.altKey) {
      const digit = /^Digit([0-3])$/.exec(e.code);
      if (digit) run = () => this.heading(+digit[1]);
    } else if (key in TAGS && !e.shiftKey) run = () => this.format(key);
    else if (key === "z") run = () => (e.shiftKey ? this.redo() : this.undo());
    else if (key === "y") run = () => this.redo();
    if (!run) return;
    e.preventDefault();
    this.#readSelection();
    run();
  }

  #copy(e) {
    e.preventDefault();
    this.#readSelection();
    e.clipboardData.setData("text/plain", textOf(this.session.doc, ...this.range));
  }

  // The input method has changed the page behind our back. Compare the page
  // with the document (which nobody else has touched: app.js holds messages
  // back meanwhile), turn the difference into an op, and draw it afresh.
  #composed() {
    const { doc } = this.session;
    const texts = Array.from(this.el.childNodes, (n) => chars(n.textContent.replace(/\n/g, "")));
    const starts = [];
    let at = 0;
    for (const t of texts) {
      starts.push(at);
      at += t.length + 1;
    }
    const s = getSelection();
    const caret = s.rangeCount ? this.#position(s.focusNode, s.focusOffset, starts) : null;
    const now = texts.flatMap((t) => [...t, "\n"]);
    const was = doc.flatMap((c) => c.i);
    let head = 0, tail = 1; // the last newline stays
    while (head < was.length - 1 && head < now.length - 1 && was[head] === now[head]) head++;
    while (tail < was.length - head && tail < now.length - head && was.at(-1 - tail) === now.at(-1 - tail)) tail++;
    const a = this.pending ?? typingAttrs(doc, this.lines, head);
    const op = replaceRange(doc, this.lines, head, was.length - tail, now.slice(head, now.length - tail).join(""), a);
    this.composing = false;
    this.pending = null;
    this.drawn = [];
    this.el.replaceChildren();
    if (isNoop(op) || !this.session.edit(op)) this.draw();
    this.#select(Math.min(caret ?? 0, after(this.session.doc) - 1));
    this.onComposed();
  }
}
