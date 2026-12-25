// D3 is only used here, as the answer key.
import test from 'node:test';
import assert from 'node:assert/strict';
import * as d3 from 'd3';
import { nice, ticks, tickStep } from '../src/ticks.js';
import { timeTicks } from '../src/time.js';
import { linear } from '../src/scale.js';
import { linePath } from '../src/line.js';

// Seeded, so a failure can be repeated.
let seed = 20261225;
const random = () => (seed = (seed * 48271) % 2147483647) / 2147483647;
const between = (a, b) => a + random() * (b - a);

test('ticks, tickStep and nice: 50,000 random ranges', () => {
  for (let i = 0; i < 50000; i++) {
    const start = between(-1, 1) * 10 ** between(-6, 9);
    const stop = start + 10 ** between(-6, 9);
    const count = 1 + Math.floor(random() * 20);
    const at = `${start} ${stop} ${count}`;
    assert.deepEqual(ticks(start, stop, count), d3.ticks(start, stop, count), at);
    assert.equal(tickStep(start, stop, count), d3.tickStep(start, stop, count), at);
    assert.deepEqual(nice([start, stop], count), d3.scaleLinear([start, stop], [0, 1]).nice(count).domain(), at);
  }
});

test('time ticks: 20,000 random windows, from milliseconds to millennia', () => {
  for (let i = 0; i < 20000; i++) {
    const start = Math.floor(between(Date.UTC(1000, 0), Date.UTC(2500, 0)));
    const stop = start + Math.ceil(10 ** between(0.5, 13.5));
    const count = 2 + Math.floor(random() * 12);
    assert.deepEqual(timeTicks(start, stop, count), d3.utcTicks(new Date(start), new Date(stop), count).map(Number),
      `${start} ${stop} ${count}`);
  }
});

test('linear scale: 20,000 random values', () => {
  for (let i = 0; i < 20000; i++) {
    const domain = [between(-1e3, 1e3), between(-1e3, 1e3)], range = [between(0, 900), between(0, 900)];
    const v = between(-2e3, 2e3);
    const [mine, theirs] = [linear(domain, range), d3.scaleLinear(domain, range)];
    const close = (a, b) => assert.ok(Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(b)), `${a} ${b}`);
    close(mine(v), theirs(v));
    close(mine.invert(v), theirs.invert(v));
  }
});

test('line paths with gaps, both curves: 5,000 random lines', () => {
  for (let i = 0; i < 5000; i++) {
    let x = 0;
    const pts = Array.from({ length: Math.floor(random() * 15) }, () => {
      x += between(0.5, 40);
      // Few distinct heights, so flat runs come up often.
      return random() < 0.2 ? null : [x, Math.floor(random() * 8) * 40];
    });
    for (const [name, curve] of [['straight', d3.curveLinear], ['monotone', d3.curveMonotoneX]]) {
      const theirs = d3.line().defined(Boolean).curve(curve).digits(null)(pts) ?? '';
      const mine = linePath(pts, name);
      assert.equal(mine.replace(/[^A-Z]/g, ''), theirs.replace(/[^A-Z]/g, ''));
      const numbers = (d) => (d.match(/-?[\d.]+(e-?\d+)?/g) ?? []).map(Number);
      const [a, b] = [numbers(mine), numbers(theirs)];
      assert.equal(a.length, b.length);
      a.forEach((v, k) => assert.ok(Math.abs(v - b[k]) < 0.00051, `${mine}\n${theirs}`));
    }
  }
});
