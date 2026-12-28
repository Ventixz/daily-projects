// The real client code against the real server, over a network that loses
// requests, loses answers and cuts streams, with the server killed on the way.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after as cleanup, test } from "node:test";
import { fromWire } from "../web/ot.js";
import { Connection } from "../web/connection.js";
import { Session } from "../web/session.js";
import { key, random, randomEdit } from "./helpers.mjs";

const data = mkdtempSync(join(tmpdir(), "docs-"));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let server, url = "", port = 0;

async function boot() {
  server = spawn(new URL("../bin/docs", import.meta.url).pathname, ["-addr", `localhost:${port}`, "-data", data]);
  url = await new Promise((resolve, reject) => {
    server.stdout.once("data", (b) => resolve(String(b).trim()));
    server.once("exit", (code) => reject(new Error(`server exited with ${code}`)));
  });
  port = new URL(url).port;
}
const kill = () => new Promise((resolve) => {
  server.once("exit", resolve);
  server.kill("SIGKILL");
});
const open = [];
cleanup(async () => {
  for (const c of open) c.close(); // or a failed test would never finish
  await kill();
  rmSync(data, { recursive: true });
});

test("nothing is lost or doubled on a bad network", { timeout: 60_000 }, async () => {
  await boot();
  const { id } = await (await fetch(`${url}/api/docs`, { method: "POST" })).json();
  const base = `${url}/api/docs/${id}`;
  const r = random(7);
  let bad = true, answers = 0, lostAnswers = 0;
  const flaky = async (to, options) => {
    if (bad && r.chance(0.1)) throw new TypeError("request lost");
    const res = await fetch(to, options);
    if (bad && to.endsWith("/ops") && ++answers % 4 === 0) {
      lostAnswers++;
      throw new TypeError("answer lost");
    }
    return res;
  };
  const tabs = [];
  for (let n = 0; n < 4; n++) {
    const session = new Session(await (await fetch(base)).json(), { send: () => connection.push() });
    const connection = new Connection({
      base, session, fetch: flaky,
      receive: (m) => session.receive(m),
      fatal: (why) => assert.fail(why),
    });
    connection.listen();
    open.push(connection);
    tabs.push({ session, connection });
  }
  let edits = 0, marks = 0;
  for (let i = 0; i < 400 || lostAnswers < 5; i++) {
    const { session, connection } = r.pick(tabs);
    if (r.chance(0.1)) session.undo();
    else {
      session.edit(randomEdit(r, session.doc));
      edits++;
    }
    if (r.chance(0.03)) connection.abort.abort(); // stream cut
    if (i === 200) {
      await kill();
      await sleep(300);
      await boot();
    }
    if (r.chance(0.5)) await sleep(4);
  }
  // Undo and deletion hide doubled inserts, so count some that nobody touches.
  bad = false;
  for (const { session } of tabs) {
    session.edit([{ i: ["§"] }, { r: session.doc.reduce((n, c) => n + c.i.length, 0) }]);
    marks++;
  }
  let truth;
  for (;;) {
    truth = await (await fetch(base)).json();
    if (tabs.every(({ session: s }) => s.saved && s.rev === truth.rev)) break;
    await sleep(50);
  }
  for (const { session } of tabs) assert.equal(key(session.doc), key(fromWire(truth.content)));
  assert.equal(key(fromWire(truth.content)).split("§").length - 1, marks);
  assert.ok(edits > 300);
});

test("a client that asks for an impossible revision is told to stop", { timeout: 10_000 }, async () => {
  const { id } = await (await fetch(`${url}/api/docs`, { method: "POST" })).json();
  const session = new Session({ rev: 5, content: [{ i: "\n" }] });
  const why = await new Promise((fatal) => {
    new Connection({ base: `${url}/api/docs/${id}`, session, receive() {}, fatal }).listen();
  });
  assert.equal(why, "no such revision");
});
