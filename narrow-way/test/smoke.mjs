// Browser smoke test with no backend: full run, reload resume, no sideways scroll.
// Usage: node test/smoke.mjs [outDir]   (serves the repo root on a free port)
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { extname, join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { chromium } = require("playwright");
const NW = require("../core.js");
const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const out = process.argv[2];

const types = { ".html": "text/html", ".js": "text/javascript" };
const server = createServer(async (req, res) => {
  const path = req.url === "/" ? "/index.html" : req.url.split("?")[0];
  try {
    let body = await readFile(join(root, path));
    if (path === "/index.html") body = `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover"></head><body>${body}</body></html>`;
    res.writeHead(200, { "content-type": types[extname(path)] || "text/plain" }); res.end(body);
  } catch { res.writeHead(404); res.end(); }
}).listen(0);
const url = `http://localhost:${server.address().port}/`;

const fail = (m) => { console.error("FAIL:", m); process.exitCode = 1; };
const browser = await chromium.launch();
const errors = [];
try {
  for (const vp of [{ width: 390, height: 844 }, { width: 1280, height: 800 }]) {
    const ctx = await browser.newContext({ viewport: vp, deviceScaleFactor: 1 });
    const page = await ctx.newPage();
    page.on("pageerror", (e) => errors.push(`${vp.width}: ${e.message}`));
    page.on("console", (m) => m.type() === "error" && !/fonts\.g/.test(m.text()) && errors.push(`${vp.width}: ${m.text()}`));
    await page.goto(url);
    await page.waitForSelector("#go");
    if (out) await page.screenshot({ path: `${out}/intro-${vp.width}.png` });
    await page.click("#go");

    const prompts = NW.daily(NW.dayKey());
    for (let k = 0; k < prompts.length; k++) {
      await page.waitForSelector("#ans");
      if (k === 0) {
        await page.fill("#ans", "zzzz not an answer");
        await page.press("#ans", "Enter");
        const msg = await page.textContent("#msg");
        if (!/Not on the path/.test(msg)) fail(`invalid answer message was "${msg}"`);
        if (out) await page.screenshot({ path: `${out}/invalid-${vp.width}.png` });
      }
      const p = prompts[k];
      const pick = p.names[k % 2 ? p.names.length - 1 : 0]; // alternate common and rare
      await page.fill("#ans", pick);
      await page.press("#ans", "Enter");
      await page.waitForSelector("#next");
      const h2 = await page.textContent("#view h2");
      if (h2.trim() !== pick) fail(`prompt ${k}: revealed "${h2}" for "${pick}"`);
      if (out && k === 1) { await page.waitForTimeout(1300); await page.screenshot({ path: `${out}/reveal-${vp.width}.png` }); }
      await page.click("#next");
    }
    await page.waitForSelector("#copy");
    await page.waitForTimeout(1300);
    const metres = await page.textContent("#alt");
    const recap = await page.$$eval(".recap li", (els) => els.length);
    if (recap !== 7) fail(`recap rows ${recap}`);
    if (out) await page.screenshot({ path: `${out}/done-${vp.width}.png`, fullPage: true });
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
    if (overflow > 0) fail(`${vp.width}px: horizontal overflow ${overflow}px`);

    await page.reload();
    await page.waitForSelector("#copy");
    const again = await page.textContent("#alt");
    if (again !== metres) fail(`reload showed ${again} m, expected ${metres} m`);
    console.log(`${vp.width}px ok: ${metres} m, resumed at end state`);
    await ctx.close();
  }
  if (errors.length) fail(errors.join("\n"));
} finally {
  await browser.close();
  server.close();
}
