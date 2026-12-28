// The page itself, in Chromium. Needs Playwright; skipped without it.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";

let chromium;
try {
  ({ chromium } = createRequire(import.meta.url)("playwright"));
} catch { /* not installed */ }
const skip = !chromium && "Playwright is not installed";
const data = mkdtempSync(join(tmpdir(), "docs-"));
let server, url, browser;
const errors = [];

async function boot(port) {
  server = spawn(new URL("../bin/docs", import.meta.url).pathname, ["-addr", `localhost:${port}`, "-data", data]);
  url = await new Promise((r) => server.stdout.once("data", (b) => r(String(b).trim())));
}
const stop = () => new Promise((r) => {
  server.once("exit", r);
  server.kill("SIGKILL");
});
before(async () => {
  if (skip) return;
  await boot(0);
  browser = await chromium.launch();
});
after(async () => {
  await browser?.close();
  server?.kill();
  rmSync(data, { recursive: true });
});

/** A separate browser profile, like a second person. */
async function person(name, path) {
  const context = await browser.newContext();
  await context.addInitScript((n) => localStorage.setItem("name", n), name);
  const page = await context.newPage();
  page.setDefaultTimeout(5000);
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => {
    if (m.type() === "error" && !/Failed to load resource|ERR_/.test(m.text())) errors.push(m.text());
  });
  if (path) await page.goto(url + path);
  else {
    await page.goto(url);
    await page.click("#new");
  }
  await page.locator("#status", { hasText: /Saved|View only/ }).waitFor();
  return page;
}
const html = (page) => page.locator("#page").innerHTML();
const saved = (page) => page.locator("#status", { hasText: /^Saved$/ }).waitFor();
async function shows(page, want) {
  try {
    await page.waitForFunction((w) => document.getElementById("page").innerHTML === w, want, { timeout: 4000 });
  } catch {
    assert.equal(await html(page), want);
  }
}
const K = (page, ...keys) => keys.reduce((p, k) => p.then(() => page.keyboard.press(k)), Promise.resolve());

test("typing, formatting and keys", { skip }, async () => {
  const p = await person("Ann");
  await p.keyboard.type("Plan");
  await K(p, "Control+Alt+1", "Enter");
  await p.keyboard.type("buy ");
  await K(p, "Control+b");
  await p.keyboard.type("milk");
  await K(p, "Control+b");
  await p.keyboard.type(" 👍🏽 now");
  const full = "<h1>Plan</h1><p>buy <b>milk</b> 👍🏽 now</p>";
  await shows(p, full);
  await saved(p);
  await p.reload();
  await shows(p, full);

  await K(p, "Control+End", "Control+Backspace", "Backspace");
  await shows(p, "<h1>Plan</h1><p>buy <b>milk</b> 👍🏽</p>");
  await K(p, "Backspace"); // two code points, one key
  await shows(p, "<h1>Plan</h1><p>buy <b>milk</b> </p>");
  await K(p, "Control+z", "Control+z", "Control+z");
  await shows(p, full);
  await K(p, "Control+y", "Control+Shift+z");
  assert.notEqual(await html(p), full);
  await K(p, "Control+z", "Control+z");
  await shows(p, full);

  await K(p, "Control+Home", "ArrowDown", "Home", "Backspace"); // joins the lines
  await shows(p, "<h1>Planbuy <b>milk</b> 👍🏽 now</h1>");
  await K(p, "Control+a", "Delete");
  await shows(p, "<h1><br></h1>");
  await K(p, "Backspace", "Control+Alt+0");
  await p.keyboard.type("ok");
  await shows(p, "<p>ok</p>");
});

test("clipboard, and text that looks like HTML", { skip }, async () => {
  const p = await person("Ann");
  await p.keyboard.type("<img src=x onerror=alert(1)>");
  await K(p, "Enter");
  await p.keyboard.type("b");
  await K(p, "Control+a", "Control+x");
  await shows(p, "<p><br></p>");
  await K(p, "Control+v", "Control+v");
  const line = "&lt;img src=x onerror=alert(1)&gt;";
  await shows(p, `<p>${line}</p><p>b${line}</p><p>b</p>`);
  assert.equal(await p.locator("#page img").count(), 0);
});

test("two people at once", { skip }, async () => {
  const a = await person("Ann");
  await a.keyboard.type("one three");
  await saved(a);
  const b = await person("Bob", new URL(a.url()).pathname);
  await K(b, "Control+Home");
  await K(a, "Control+End");
  // Bob appears, with his name at the start of the line.
  await a.locator(".caret span", { hasText: "Bob" }).waitFor();
  const [caret, page] = [await a.locator(".caret").boundingBox(), await a.locator("#page p").boundingBox()];
  assert.ok(Math.abs(caret.x - page.x) < 3, `${caret.x} ${page.x}`);

  await Promise.all([a.keyboard.type(" four five", { delay: 7 }), b.keyboard.type("zero ", { delay: 11 })]);
  await shows(a, "<p>zero one three four five</p>");
  await shows(b, "<p>zero one three four five</p>");
  await a.keyboard.type("!"); // Ann's caret stayed where it was in the text
  await K(b, "Control+z");
  await shows(a, "<p>one three four five!</p>");
  await shows(b, "<p>one three four five!</p>");

  await b.close();
  await a.locator(".caret").waitFor({ state: "detached" });
});

test("writing on while the server is down", { skip }, async () => {
  const a = await person("Ann");
  await a.keyboard.type("base ");
  await saved(a);
  const b = await person("Bob", new URL(a.url()).pathname);
  await stop();
  await a.locator("#status", { hasText: "Offline" }).waitFor();
  await a.keyboard.type("Ann");
  await K(b, "Control+Home");
  await b.keyboard.type("Bob ");
  await a.locator("#status", { hasText: "your changes are waiting" }).waitFor();
  await shows(a, "<p>base Ann</p>");
  await shows(b, "<p>Bob base </p>");
  await boot(new URL(url).port);
  await shows(a, "<p>Bob base Ann</p>");
  await shows(b, "<p>Bob base Ann</p>");
  await saved(a);
  await saved(b);

  // The restarted server knows nobody's caret until it's told again.
  await stop();
  await a.locator("#status", { hasText: "Offline" }).waitFor();
  await a.locator(".caret").waitFor({ state: "detached" });
  await boot(new URL(url).port);
  await a.locator(".caret").waitFor();
  await b.locator(".caret").waitFor();
});

test("a caret is only shared once the text around it has been", { skip }, async () => {
  const a = await person("Ann");
  const carets = [];
  a.on("request", (r) => r.url().endsWith("/caret") && carets.push(r.postDataJSON()));
  let release;
  const held = new Promise((r) => { release = r; });
  await a.route("**/ops", (route) => held.then(() => route.continue()));
  await a.keyboard.type("abc");
  await a.waitForTimeout(200);
  assert.deepEqual(carets.filter((c) => c.head > 0), []);
  release();
  await saved(a);
  for (let i = 0; i < 40 && carets.at(-1)?.head !== 3; i++) await a.waitForTimeout(50);
  assert.equal(carets.at(-1).head, 3);
});

test("an input method, with an edit arriving in the middle of a word", { skip }, async () => {
  const a = await person("Ann");
  await a.keyboard.type("x");
  await K(a, "Enter");
  await saved(a);
  const b = await person("Bob", new URL(a.url()).pathname);
  const ime = await a.context().newCDPSession(a);
  await ime.send("Input.imeSetComposition", { text: "に", selectionStart: 1, selectionEnd: 1 });
  await K(b, "Control+Home");
  await b.keyboard.type("Bob");
  await saved(b);
  await ime.send("Input.imeSetComposition", { text: "にほん", selectionStart: 3, selectionEnd: 3 });
  await shows(a, "<p>x</p><p>にほん</p>"); // held back until the word is done
  await ime.send("Input.insertText", { text: "日本" });
  await shows(a, "<p>Bobx</p><p>日本</p>");
  await a.keyboard.type("!");
  await shows(b, "<p>Bobx</p><p>日本!</p>");
});

test("view links", { skip }, async () => {
  const a = await person("Ann");
  await a.keyboard.type("hello");
  await a.click("#share");
  const link = await a.locator("#view-link").inputValue();
  await K(a, "Escape");
  const v = await person("Val", new URL(link).pathname);
  await shows(v, "<p>hello</p>");
  await v.locator("#page").click();
  await v.keyboard.type("nope");
  assert.equal(await v.locator("#tools").isVisible(), false);
  await a.locator("#page").click();
  await K(a, "Control+End");
  await a.keyboard.type(" there");
  await shows(v, "<p>hello there</p>");
});

test("history", { skip }, async () => {
  const p = await person("Ann");
  await p.keyboard.type("first");
  await saved(p);
  const rev = await p.evaluate(async () => (await (await fetch(`/api${location.pathname.replace("/d/", "/docs/")}`)).json()).rev);
  await K(p, "Control+a", "Control+i");
  await p.keyboard.type("second");
  await saved(p);
  await p.click("#history");
  await p.locator("#rev").fill(String(rev));
  await p.locator("#old p", { hasText: "first" }).waitFor();
  await p.click("#restore");
  await shows(p, "<p>first</p>");
  await p.click("#undo");
  await shows(p, "<p><i>second</i></p>");
  await p.waitForFunction(() => document.title.startsWith("second"));
  await p.goto(url);
  assert.match(await p.locator("#list li").innerText(), /second/);
});

test("no errors in any page", { skip }, () => assert.deepEqual(errors, []));
