// Needs Playwright and its Chromium: npm i --no-save playwright && npx playwright install chromium
import test, { before, after, beforeEach, afterEach } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import { createRequire } from 'node:module';
import { readFile } from 'node:fs/promises';

const { chromium } = createRequire(import.meta.url)('playwright');
const TYPES = { html: 'text/html', js: 'text/javascript', css: 'text/css', csv: 'text/csv' };
let server, browser, page, errors, url;

before(async () => {
  server = http.createServer(async (req, res) => {
    const path = new URL(req.url, 'http://x').pathname.replace(/^\/$/, '/index.html');
    try {
      const body = await readFile(new URL(`..${path}`, import.meta.url));
      res.writeHead(200, { 'content-type': TYPES[path.split('.').pop()] }).end(body);
    } catch { res.writeHead(404).end(); }
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  url = `http://127.0.0.1:${server.address().port}/`;
  browser = await chromium.launch();
});
after(async () => { await browser?.close(); server?.close(); });

beforeEach(async () => {
  // A zone far from UTC: any local-time slip moves "Mar 1958" to February.
  page = await browser.newPage({ viewport: { width: 900, height: 800 }, timezoneId: 'America/Los_Angeles' });
  errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  await page.goto(url);
  await page.waitForSelector('.line');
});
afterEach(async () => { await page.close(); assert.deepEqual(errors, []); });

const tip = () => page.locator('.tip');
const rows = () => page.locator('#body tr').count();
const openCsv = (text, name = 'mine.csv') =>
  page.setInputFiles('#file', { name, mimeType: 'text/csv', buffer: Buffer.from(text) });
async function drag(a, b) {
  const box = await page.locator('#chart').boundingBox();
  const y = box.y + 200;
  await page.mouse.move(box.x + a, y);
  await page.mouse.down();
  await page.mouse.move(box.x + (a + b) / 2, y);
  await page.mouse.move(box.x + b, y);
  await page.mouse.up();
}

test('hovering snaps to the nearest row and the dots sit on the values', async () => {
  const box = await page.locator('#chart').boundingBox();
  await page.mouse.move(box.x + 1, box.y + 100);
  assert.match(await tip().innerText(), /Mar 1958\s+315\.7\s+Monthly average\s+314\.44\s+Seasonally adjusted/);
  await page.mouse.move(box.x + box.width - 2, box.y + 100);
  assert.match(await tip().innerText(), /Apr 2020\s+416\.18/);
  const t = await tip().boundingBox();
  assert.ok(t.x + t.width <= box.x + box.width, 'tooltip stays in the chart');
  // The last dot should be where the first path ends.
  const [dot, end] = await page.evaluate(() => {
    const p = document.querySelector('.line'), c = document.querySelector('.dot');
    const e = p.getPointAtLength(p.getTotalLength());
    return [[+c.getAttribute('cx'), +c.getAttribute('cy')], [e.x, e.y]];
  });
  dot.forEach((v, i) => assert.ok(Math.abs(v - end[i]) < 0.1));
  await page.mouse.move(5, 5);
  assert.equal(await tip().isVisible(), false);
});

test('dragging either way zooms, and double-click resets', async () => {
  const all = await rows();
  await drag(300, 500);
  const zoomed = await rows();
  assert.ok(zoomed > 100 && zoomed < 300, String(zoomed));
  assert.equal(await page.locator('#reset').isDisabled(), false);
  await page.locator('#reset').click();
  assert.equal(await rows(), all);
  await drag(500, 300);
  assert.equal(await rows(), zoomed);
  await page.locator('#chart').dblclick({ position: { x: 400, y: 100 } });
  assert.equal(await rows(), all);
  assert.equal(await page.locator('#reset').isDisabled(), true);
});

test('letting go outside the chart still ends the drag', async () => {
  const all = await rows();
  const box = await page.locator('#chart').boundingBox();
  await page.mouse.move(box.x + 600, box.y + 100);
  await page.mouse.down();
  await page.mouse.move(box.x + 700, box.y - 80);
  await page.mouse.move(box.x + 890, box.y - 80);
  await page.mouse.up();
  const zoomed = await rows();
  assert.ok(zoomed < all);
  await page.mouse.move(box.x + 300, box.y + 100);
  assert.equal(await page.locator('.brush').getAttribute('width'), '0');
  assert.equal(await rows(), zoomed);
});

test('a click or a selection holding under two rows changes nothing', async () => {
  const all = await rows();
  await drag(400, 402);
  assert.equal(await rows(), all);
  await openCsv('d,a\n2000,1\n2010,2\n2020,3');
  await drag(100, 200);
  assert.equal(await rows(), 3);
});

test('arrow keys read out values and Escape steps back out', async () => {
  await page.locator('#chart svg').focus();
  await page.keyboard.press('ArrowRight');
  assert.match(await tip().innerText(), /Mar 1958/);
  await page.keyboard.press('ArrowLeft');
  assert.match(await tip().innerText(), /Mar 1958/);
  await page.keyboard.press('End');
  await page.keyboard.press('Shift+ArrowLeft');
  assert.match(await page.locator('[aria-live]').innerText(), /Apr 2019: Monthly average 413/);
  await page.keyboard.press('Escape');
  assert.equal(await tip().isVisible(), false);
  await drag(300, 500);
  await page.mouse.move(5, 5);
  await page.keyboard.press('Escape');
  assert.equal(await rows(), 741);
});

test('opening a file: names are text, missing is not zero, extra columns are counted', async () => {
  await openCsv('d,<img src=x onerror=alert(1)>\n2020,5\n2021,\n2022,7');
  assert.equal(await page.locator('#title').innerText(), 'mine.csv');
  assert.equal(await page.locator('main img').count(), 0);
  await page.locator('#chart svg').focus();
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowRight');
  assert.match(await tip().innerText(), /2021\s+no data\s+<img/);
  assert.equal(await page.locator('.dot').count(), 0);
  await openCsv(`d,${'abcdefghij'.split('').join()}\n2020,1,2,3,4,5,6,7,8,9,10\n2021,1,2,3,4,5,6,7,8,9,10`);
  assert.equal(await page.locator('.line').count(), 8);
  assert.match(await page.locator('#note').innerText(), /2 left out/);
});

test('a bad file is explained and the old chart stays; fixing it works', async () => {
  await openCsv('d,a\n2020,oops');
  await page.waitForFunction(() => document.querySelector('#error').textContent);
  assert.match(await page.locator('#error').innerText(), /mine\.csv: Line 2: "oops"/);
  assert.equal(await rows(), 741);
  await openCsv('d,a\n2020,1\n2021,2');
  await page.waitForFunction(() => document.querySelectorAll('#body tr').length === 2);
  assert.equal(await page.locator('#error').innerText(), '');
  // Left set, choosing the same file again wouldn't count as a change.
  assert.equal(await page.locator('#file').inputValue(), '');
});

// From 60 ms to 300 years, 1.6 times longer each time, so every calendar step comes up.
const windows = Array.from({ length: 57 }, (_, i) => {
  const start = Date.UTC(1903, 10, 28, 21, 58, 57, 300);
  const iso = (t) => new Date(t).toISOString();
  return `d,a\n${iso(start)},1\n${iso(start + Math.round(60 * 1.6 ** i))},2`;
}).filter((_, i) => 60 * 1.6 ** i < 300 * 365 * 864e5);

test('axis labels fit and never overlap, wide or narrow', async () => {
  let n = 0;
  for (const width of [900, 320]) {
    await page.setViewportSize({ width, height: 800 });
    await page.waitForFunction((w) => document.querySelector('#chart svg').viewBox.baseVal.width <= w, width);
    for (const csv of [null, 'd,a\n2020-03-05T06:00,1200000\n2020-03-05T06:30,1200001', 'd,a\n2020-11-20,-0.001\n2020-12-20,0.002', ...windows]) {
      if (csv) {
        const name = `${width}-${n++}.csv`; // the title says when this file has been drawn
        await openCsv(csv, name);
        await page.waitForFunction((t) => document.querySelector('#title').textContent === t, name);
      }
      const boxes = await page.evaluate(() => {
        const svg = document.querySelector('#chart svg').getBoundingClientRect();
        return [...document.querySelectorAll('.tick')].map((t) => {
          const r = t.getBoundingClientRect();
          return [r.left - svg.left, r.top - svg.top, r.right - svg.left, r.bottom - svg.top, svg.width, svg.height, t.textContent];
        });
      });
      assert.ok(boxes.length > 3);
      boxes.forEach((a, i) => {
        assert.ok(a[0] >= 0 && a[1] >= 0 && a[2] <= a[4] && a[3] <= a[5], `${a[6]} is cut off at ${width}`);
        for (const b of boxes.slice(i + 1)) {
          assert.ok(a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] + 3 || b[3] <= a[1] + 3, `${a[6]} hits ${b[6]} at ${width}`);
        }
      });
    }
  }
});

test('a zoomed line is cut off at the edge of the plot', async () => {
  await drag(300, 330);
  const [outside, inside] = await page.evaluate(() => {
    const path = document.querySelector('.line'), box = document.querySelector('#chart svg').getBoundingClientRect();
    const hit = (length) => {
      const p = path.getPointAtLength(length);
      return document.elementsFromPoint(box.left + p.x, box.top + p.y).includes(path);
    };
    return [hit(0.5), hit(path.getTotalLength() / 2)];
  });
  assert.deepEqual([outside, inside], [false, true]);
});

test('smoothing can be turned off', async () => {
  await page.locator('#smooth').uncheck();
  assert.match(await page.locator('.line').first().getAttribute('d'), /^M[^C]+$/);
});
