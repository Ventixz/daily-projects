// Needs Playwright and its Chromium: npm i --no-save playwright && npx playwright install chromium
import test, { before, after, beforeEach, afterEach } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import { startServer, type Running } from '../src/server/server.ts';

const { chromium } = createRequire(import.meta.url)('playwright');
let browser: any, server: Running, dir: string, contexts: any[], errors: string[];
const url = () => `http://127.0.0.1:${server.port}/`;

before(async () => { browser = await chromium.launch(); });
after(() => browser?.close());
beforeEach(async () => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'vote-'));
  server = await startServer({ dataDir: dir });
  contexts = []; errors = [];
});
afterEach(async () => {
  for (const c of contexts) await c.close();
  await server.close();
  fs.rmSync(dir, { recursive: true });
  assert.deepEqual(errors, []);
});

/** A separate person: own storage, own window. */
async function person(hash = '', options = {}) {
  const context = await browser.newContext({ viewport: { width: 390, height: 700 }, ...options });
  contexts.push(context);
  const page = await context.newPage();
  page.setDefaultTimeout(5000);
  page.on('pageerror', (e: Error) => errors.push(e.message));
  page.on('console', (m: any) => { if (m.type() === 'error' && !/WebSocket|ERR_/.test(m.text())) errors.push(m.text()); });
  await page.goto(url() + hash);
  return page;
}
const host = (options = {}) => person(`#host=${server.hostKey}`, { viewport: { width: 900, height: 760 }, ...options });
const begin = async (page: any, ...movies: string[]) => {
  await page.getByLabel('Movies, one per line').fill(movies.join('\n'));
  await page.getByRole('button', { name: 'Start voting' }).click();
  await page.getByText('0 votes in.').waitFor();
};
const movie = (page: any, name: string) => page.getByRole('button', { name });
const chosen = (page: any, name: string) => page.getByRole('button', { name, pressed: true }).waitFor();

test('a tournament from start to winner', async () => {
  const [screen, ann, bo] = [await host(), await person(), await person()];
  assert.equal(screen.url(), url()); // the key has left the address bar
  await ann.getByText('Waiting for the host').waitFor();
  await begin(screen, 'Alien', 'Heat', 'Ran');
  await movie(ann, 'Alien').click();
  await movie(bo, 'Heat').click();
  await screen.getByRole('button', { name: 'End as a tie' }).waitFor();
  await movie(bo, 'Alien').click();
  await screen.getByRole('button', { name: 'End match' }).click();
  await bo.getByText('This is the final.').waitFor();
  assert.equal(await bo.getByRole('button', { pressed: true }).count(), 0);
  await movie(bo, 'Ran').click();
  await screen.getByText('1 vote in.').waitFor();
  await screen.getByRole('button', { name: 'End match' }).click();
  for (const page of [screen, ann, bo]) await page.getByRole('heading', { name: 'Ran' }).waitFor();
  assert.deepEqual(await screen.getByRole('listitem').allInnerTexts(), ['Ran 1 vs Alien 0', 'Alien 2 vs Heat 0']);
});

test('the keyboard alone is enough to vote', async () => {
  const [screen, ann] = [await host(), await person()];
  await begin(screen, 'Alien', 'Heat');
  await movie(ann, 'Heat').waitFor();
  await ann.keyboard.press('Tab'); await ann.keyboard.press('Tab'); await ann.keyboard.press('Space');
  await chosen(ann, 'Heat');
  await screen.getByText('1 vote in.').waitFor();
});

test('reloading keeps the vote and the host role', async () => {
  const [screen, ann] = [await host(), await person()];
  await begin(screen, 'Alien', 'Heat');
  await movie(ann, 'Heat').click();
  await screen.getByText('1 vote in.').waitFor();
  await ann.reload();
  await chosen(ann, 'Heat');
  await screen.reload();
  await screen.getByText('1 vote in.').waitFor();
});

test('pasting the host link into an open voter tab turns it into the host screen', async () => {
  const page = await person();
  await page.getByText('Waiting for the host').waitFor();
  await page.goto(`${url()}#host=${server.hostKey}`);
  await page.getByLabel('Movies, one per line').waitFor();
  assert.equal(page.url(), url());
});

test('a vote made while the server is down arrives after it returns', async () => {
  const [screen, ann] = [await host(), await person()];
  await begin(screen, 'Alien', 'Heat');
  await movie(ann, 'Alien').click();
  await screen.getByText('1 vote in.').waitFor();
  const { port } = server;
  await server.close();
  await ann.getByText('Connection lost').waitFor();
  assert.ok(await screen.getByRole('button', { name: 'End match' }).isDisabled());
  await movie(ann, 'Heat').click();
  await ann.getByText('will be sent when you’re back online').waitFor();
  server = await startServer({ dataDir: dir, port });
  await ann.getByText('You can change yours').waitFor({ timeout: 10_000 });
  await chosen(ann, 'Heat');
  assert.deepEqual([...server.state().votes.values()], [1]);
});

test('a refused list stays in the form, and an accepted one closes it', async () => {
  const screen = await host();
  await begin(screen, 'Alien', 'Heat');
  await screen.getByRole('button', { name: 'New tournament' }).click();
  const box = screen.getByLabel('Movies, one per line');
  await box.fill('Ran\nran');
  await screen.getByRole('button', { name: 'Start voting' }).click();
  await screen.getByRole('alert').getByText('on the list twice').waitFor();
  assert.equal(await box.inputValue(), 'Ran\nran');
  await box.fill('Ran\nBrazil');
  await screen.getByRole('button', { name: 'Start voting' }).click();
  await box.waitFor({ state: 'detached' });
  await screen.getByText('Brazil').waitFor();
  assert.equal(await screen.getByRole('alert').innerText(), '');
});

test('titles are shown as text, and long ones fit a phone', async () => {
  const [screen, ann] = [await host(), await person('', { viewport: { width: 320, height: 600 } })];
  await begin(screen, '<img src=x onerror=alert(1)>', 'W'.repeat(80));
  await movie(ann, '<img src=x').waitFor();
  assert.ok(await ann.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  if (process.env.SHOTS) await ann.screenshot({ path: path.join(process.env.SHOTS, 'long.png') });
});

test('screenshots', { skip: !process.env.SHOTS }, async () => {
  const shots = process.env.SHOTS!;
  const screen = await host({ deviceScaleFactor: 2 });
  await begin(screen, 'Alien', 'Heat', 'Spirited Away', 'Ran', 'Brazil');
  const crowd = await Promise.all([1, 2, 3, 4, 5].map((i) => person('', { deviceScaleFactor: 2, colorScheme: i === 1 ? 'dark' : 'light' })));
  for (const [i, p] of crowd.entries()) await movie(p, i < 3 ? 'Alien' : 'Heat').click();
  await screen.getByText('5 votes in.').waitFor();
  await screen.getByRole('button', { name: 'End match' }).click();
  for (const [i, p] of crowd.entries()) await movie(p, i < 4 ? 'Spirited Away' : 'Ran').click();
  await screen.getByText('5 votes in.').waitFor();
  await crowd[0].getByText('You can change yours').waitFor();
  await screen.screenshot({ path: path.join(shots, 'host.png') });
  await crowd[0].screenshot({ path: path.join(shots, 'voter-dark.png') });
  await crowd[1].screenshot({ path: path.join(shots, 'voter-light.png') });
});
