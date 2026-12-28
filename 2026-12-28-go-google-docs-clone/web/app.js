// The document page: joins session, connection and editor, and runs the toolbar.

import { Connection } from "./connection.js";
import { Editor, drawInto } from "./editor.js";
import { difference, textOf } from "./lines.js";
import { after, fromWire } from "./ot.js";
import { remember } from "./recent.js";
import { Session } from "./session.js";

const $ = (id) => document.getElementById(id);
const id = location.pathname.split("/").at(-1);
const base = `/api/docs/${encodeURIComponent(id)}`;

const notice = (text) => {
  $("notice").textContent = text;
  $("notice").hidden = !text;
};

const res = await fetch(base).catch(() => null);
if (!res?.ok) {
  $("status").textContent = "";
  notice(res?.status === 404 ? "There is no document at this address." : "The document couldn't be loaded. Try reloading the page.");
} else start(await res.json());

function start({ rev, content, canEdit, viewId, maxLen }) {
  let online = false, dead = false;
  const held = []; // messages that arrived while an input method was busy

  const session = new Session({ rev, content, maxLen }, {
    send: () => connection.push(),
    changed: (op, local) => {
      if (!op && local) return;
      editor.changed(op, local);
      refresh();
    },
  });
  const editor = new Editor($("page"), session, {
    onSelection: () => {
      showToolbar();
      shareCaret();
    },
    onRefused: () => notice(`A document can have at most ${maxLen.toLocaleString()} characters.`),
    onComposed: () => held.splice(0).forEach(receive),
  });
  const connection = new Connection({
    base, session, receive,
    status: (on) => {
      online = on;
      if (!on) {
        session.carets.clear(); // the server sends them again on reconnecting,
        shareCaret.last = null; // and has forgotten ours
      }
      refresh();
      shareCaret();
    },
    fatal: (text) => {
      dead = true;
      editor.editable = false;
      notice(`Editing has stopped: ${text} Copy anything you need from here, then reload the page.`);
      refresh();
    },
  });

  function receive(msg) {
    if (editor.composing) return void held.push(msg);
    editor.sync();
    session.receive(msg);
  }

  // Positions only mean something to others once our edits have reached them.
  function shareCaret() {
    if (!canEdit || !online || !session.saved || document.activeElement !== $("page")) return;
    const name = $("name").value.trim() || "Someone";
    const caret = { rev: session.rev, ...editor.sel, name };
    const key = JSON.stringify([caret.anchor, caret.head, name]);
    if (key === shareCaret.last) return;
    shareCaret.last = key;
    connection.sendCaret(caret);
  }

  // ------------------------------------------------------------- display

  let waiting = false;
  function refresh() {
    if (waiting) return;
    waiting = true;
    requestAnimationFrame(() => {
      waiting = false;
      showStatus();
      showToolbar();
      showPeople();
      const text = textOf(session.doc, 0, after(session.doc));
      const title = text.split("\n").find((l) => l.trim())?.trim().slice(0, 80) ?? "Untitled";
      document.title = `${title} – Docs`;
      remember(id, title, canEdit);
      const words = text.match(/[\p{L}\p{N}]+(['’-][\p{L}\p{N}]+)*/gu)?.length ?? 0;
      $("words").textContent = `${words.toLocaleString()} ${words === 1 ? "word" : "words"}`;
      if (session.saved) shareCaret();
    });
  }

  function showStatus() {
    $("status").textContent = dead ? "Stopped"
      : !online ? (session.saved ? "Offline" : "Offline – your changes are waiting in this tab")
        : !canEdit ? "View only"
          : session.saved ? "Saved" : "Saving…";
  }

  function showToolbar() {
    const s = editor.state();
    for (const key of ["b", "i", "u"]) $(key).setAttribute("aria-pressed", s[key]);
    $("style").value = s.h;
    $("undo").disabled = !session.undos.length;
    $("redo").disabled = !session.redos.length;
  }

  const hue = (client) => parseInt(client.slice(0, 6), 16) % 360;

  function showPeople() {
    const origin = $("carets").getBoundingClientRect();
    const marks = [], chips = [];
    for (const [client, c] of session.carets) {
      const make = (cls, rect) => {
        const el = document.createElement("div");
        el.className = cls;
        el.style.setProperty("--hue", hue(client));
        if (rect) {
          Object.assign(el.style, {
            left: `${rect.x - origin.x}px`, top: `${rect.y - origin.y}px`, height: `${rect.height}px`,
          });
        }
        return el;
      };
      const chip = make("chip");
      chip.textContent = c.name;
      chips.push(chip);
      if (editor.composing) continue; // positions don't match the page just now
      for (const rect of editor.rects(Math.min(c.anchor, c.head), Math.max(c.anchor, c.head))) {
        if (c.anchor === c.head) break;
        const el = make("selected", rect);
        el.style.width = `${rect.width}px`;
        marks.push(el);
      }
      const [at] = editor.rects(c.head, c.head);
      const caret = make("caret", at);
      const flag = document.createElement("span");
      flag.textContent = c.name;
      caret.append(flag);
      marks.push(caret);
    }
    $("carets").replaceChildren(...marks);
    $("people").replaceChildren(...chips);
  }
  addEventListener("resize", refresh);

  // ------------------------------------------------------------- toolbar

  // Keeps the text selected while a button is being clicked.
  $("tools").addEventListener("mousedown", (e) => {
    if (e.target.closest("button")) e.preventDefault();
  });
  for (const key of ["b", "i", "u"]) $(key).onclick = () => editor.format(key);
  $("undo").onclick = () => editor.undo();
  $("redo").onclick = () => editor.redo();
  $("style").onchange = (e) => {
    editor.heading(+e.target.value);
    $("page").focus();
  };
  $("name").value = localStorage.getItem("name") ?? "";
  $("name").onchange = () => {
    localStorage.setItem("name", $("name").value.trim());
    shareCaret.last = null;
  };
  $("page").addEventListener("focus", () => setTimeout(shareCaret));

  // --------------------------------------------------------------- share

  $("share").onclick = () => {
    $("edit-link").value = `${location.origin}/d/${id}`;
    $("view-link").value = `${location.origin}/d/${viewId}`;
    $("share-box").showModal();
  };
  for (const which of ["edit", "view"]) {
    $(`copy-${which}`).onclick = async (e) => {
      const input = $(`${which}-link`);
      input.select();
      try {
        await navigator.clipboard.writeText(input.value);
        e.target.textContent = "Copied";
      } catch {
        e.target.textContent = "Press Ctrl+C"; // the link is selected
      }
      setTimeout(() => (e.target.textContent = "Copy"), 2000);
    };
  }

  // ------------------------------------------------------------- history

  let old = null, wanted = null;
  async function showRevision() {
    const n = (wanted = +$("rev").value);
    const r = await fetch(`${base}/at/${n}`).catch(() => null);
    if (n !== wanted) return; // the slider has moved on
    old = r?.ok ? await r.json() : null;
    if (n !== wanted) return;
    $("restore").disabled = !old;
    $("when").textContent = !old ? "Couldn't load this version."
      : old.rev === 0 ? "Empty document"
        : `Change ${old.rev} of ${$("rev").max} – ${new Date(old.time).toLocaleString()}`;
    if (old) drawInto($("old"), fromWire(old.content));
  }
  $("history").onclick = () => {
    $("rev").max = $("rev").value = session.rev;
    $("history-box").showModal();
    showRevision();
  };
  $("rev").oninput = showRevision;
  $("restore").onclick = () => {
    $("history-box").close();
    if (old && !dead) session.edit(difference(session.doc, fromWire(old.content)));
  };

  // ---------------------------------------------------------------- begin

  addEventListener("beforeunload", (e) => {
    if (!session.saved) e.preventDefault();
  });
  editor.editable = canEdit;
  document.body.classList.add(canEdit ? "can-edit" : "view-only");
  connection.listen();
  refresh();
  if (canEdit) $("page").focus();
}
