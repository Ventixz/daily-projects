// Drives a running Visitera in Chromium: register, click countries, use the
// finder, reload, and check what the database kept. Run with the server up:
//   BASE=http://localhost:3000 node e2e/browser-check.cjs [screenshot.png]
const { chromium } = require('playwright');
const assert = require('assert');

const BASE = process.env.BASE || 'http://localhost:3000';
const shot = process.argv[2];

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  const errors = [];
  page.on('pageerror', e => errors.push(String(e)));
  page.on('console', m => { if (m.type() === 'error') errors.push(m.text()); });

  const email = `e2e-${Date.now()}@example.com`;
  await page.goto(BASE + '/');
  assert.match(page.url(), /\/login$/, 'logged-out visitor goes to /login');
  await page.click('text=Register');
  await page.fill('#email', email);
  await page.fill('#password', 'longenough');
  await page.fill('#confirm', 'longenough');
  await page.click('button[type=submit]');
  await page.waitForSelector('svg.world path.country');

  // The view repaints on the next animation frame, which can come after the
  // PUT's response, so wait for the class instead of reading it once.
  const expectClass = (sel, c) => page.waitForFunction(([sel, c]) =>
    document.querySelector(sel)?.getAttribute('class') === c, [sel, c], { timeout: 5000 });
  const cls = id => page.getAttribute(`svg.world [data-id="${id}"]`, 'class');
  // France's outline includes French Guiana, so the middle of its bounding
  // box is ocean: click the element itself rather than a screen position.
  const clickCountry = id => page.$eval(`svg.world path[data-id="${id}"]`,
    el => el.dispatchEvent(new MouseEvent('click', { bubbles: true })));
  const putDone = () => page.waitForResponse(r => r.url().endsWith('/api/user-countries') && r.request().method() === 'PUT');

  // One real mouse click (Brazil's middle is Brazil): want to visit; two: visited; three: back to not visited.
  let done = putDone();
  await page.click('svg.world path[data-id="BR"]');
  await done;
  await expectClass('svg.world [data-id="BR"]', 'country to-visit');

  done = putDone();
  await clickCountry('FR');
  await done;
  done = putDone();
  await clickCountry('FR');
  await done;
  await expectClass('svg.world [data-id="FR"]', 'country visited');

  // Keyboard: focus a country and press Enter.
  done = putDone();
  await page.focus('svg.world path[data-id="AU"]');
  await page.keyboard.press('Enter');
  await done;
  await expectClass('svg.world [data-id="AU"]', 'country to-visit');

  // Five fast clicks on one country without waiting: requests are queued,
  // so the map and the database must agree at the end (5 clicks from
  // not-visited = to-visit, visited, not-visited, to-visit, visited).
  for (let i = 0; i < 5; i++) await clickCountry('CA');
  await page.waitForFunction(() => document.querySelector('svg.world [data-id="CA"]').getAttribute('class') === 'country visited');
  await page.waitForTimeout(1500);

  // Tiny Andorra through the finder.
  await page.selectOption('#finder', 'AD');
  done = putDone();
  await page.click('.finder button[data-status="visited"]');
  await done;
  await expectClass('svg.world circle[data-id="AD"]', 'country visited');

  const legend = await page.textContent('.legend');
  assert.match(legend, /Visited \(3\)/);
  assert.match(legend, /Want to visit \(2\)/);
  const visitedList = await page.textContent('.list-visited');
  assert.match(visitedList, /Andorra/);
  assert.match(visitedList, /Canada/);
  assert.match(visitedList, /France/);

  // After a reload the server's state is what's drawn.
  await page.reload();
  await page.waitForSelector('svg.world path.country');
  await page.waitForFunction(() => document.querySelector('.count-visited').textContent === 'Visited (3)');
  for (const [id, c] of [['BR', 'country to-visit'], ['FR', 'country visited'], ['CA', 'country visited'], ['AU', 'country to-visit'], ['US', 'country']]) {
    assert.equal(await cls(id), c, id);
  }
  const api = await page.evaluate(async () => (await fetch('/api/user-countries')).text());
  assert.equal(api, '{:visited ["AD" "CA" "FR"], :to-visit ["AU" "BR"]}');

  if (shot) await page.screenshot({ path: shot, fullPage: true });

  // Logging out and going back doesn't show the map.
  await page.click('text=Log out');
  await page.waitForURL(/\/login$/);
  await page.goto(BASE + '/');
  assert.match(page.url(), /\/login$/);

  assert.deepEqual(errors, [], 'no JS errors');
  console.log('browser check passed for', email);
  await browser.close();
})().catch(e => { console.error(e); process.exit(1); });
