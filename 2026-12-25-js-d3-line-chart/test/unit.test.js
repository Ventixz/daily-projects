import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { nice, ticks, tickFormat } from '../src/ticks.js';
import { linear } from '../src/scale.js';
import { bisectLeft, nearest } from '../src/search.js';
import { linePath } from '../src/line.js';
import { timeLabels, timeTicks, dateFormat } from '../src/time.js';
import { findGaps, load, parseCsv, parseDate } from '../src/data.js';
import { layout } from '../src/layout.js';

const D = (s) => Date.parse(s);
const DAY = 864e5;

test('ticks are exact decimals, not accumulated sums', () => {
  assert.deepEqual(ticks(0, 0.6, 6), [0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6]);
  assert.deepEqual(ticks(5, 5, 4), [5]);
  assert.deepEqual(ticks(0, 1, 0), []);
});

test('a range too narrow for its size ends instead of looping forever', () => {
  assert.ok(ticks(1e17, 1e17 + 32, 5).length < 50);
  assert.ok(ticks(1e9, 1e9 + 1e-6, 10).length < 50);
});

test('nice leaves a range alone when it would grow without end', () => {
  assert.deepEqual(nice([-3, 1], 1), [-3, 1]);
  assert.deepEqual(nice([0.13, 9.7], 5), [0, 10]);
});

test('tick labels share the decimals their step needs', () => {
  const f = tickFormat(0, 2, 4);
  assert.deepEqual([0, 0.5, 1].map(f), ['0.0', '0.5', '1.0']);
  assert.equal(tickFormat(0, 5000, 5)(4000), '4,000');
  assert.equal(tickFormat(-1, 1, 4)(-0.5), '\u22120.5');
  assert.equal(tickFormat(-1, 1, 2)(-0), '0');
});

test('a scale hits both ends exactly, inverts, and survives an empty domain', () => {
  const s = linear([0.1, 0.7], [347.3, 12.1]);
  assert.equal(s(0.1), 347.3);
  assert.equal(s(0.7), 12.1);
  assert.ok(Math.abs(s.invert(s(0.33)) - 0.33) < 1e-12);
  assert.equal(linear([5, 5], [0, 100])(5), 50);
});

test('search agrees with looking at every element', () => {
  const a = [1, 4, 4, 9, 15];
  for (let x = -1; x < 18; x += 0.25) {
    const first = a.findIndex((v) => v >= x);
    assert.equal(bisectLeft(a, x), first === -1 ? a.length : first);
    const best = Math.min(...a.map((v) => Math.abs(v - x)));
    assert.equal(Math.abs(a[nearest(a, x)] - x), best);
  }
  assert.equal(nearest(a, 100, 1, 3), 2);
  assert.equal(nearest(a, -100, 1, 3), 1);
  assert.equal(nearest([0, 10], 5), 0);
  assert.equal(nearest(a, 4, 2, 2), -1);
});

test('lines break at nulls, and a lone point still leaves a mark', () => {
  assert.equal(linePath([[0, 0], [1, 1], null, [3, 3], null, null, [5, 5], [6, 6]], 'straight'),
    'M0,0L1,1M3,3ZM5,5L6,6');
  assert.equal(linePath([]), '');
  assert.equal(linePath([null]), '');
});

test('the monotone curve never overshoots its neighbours', () => {
  let seed = 7;
  const random = () => (seed = (seed * 48271) % 2147483647) / 2147483647;
  for (let run = 0; run < 300; run++) {
    let x = 0;
    const pts = Array.from({ length: 12 }, () => [x += 1 + random() * 50, Math.round(random() * 6) * 50]);
    const nums = linePath(pts).split('C').slice(1).map((c) => c.split(',').map(Number));
    nums.forEach(([, c1, , c2, , y1], i) => {
      const y0 = pts[i][1];
      for (let t = 0; t <= 1; t += 0.05) {
        const u = 1 - t;
        const y = u ** 3 * y0 + 3 * u * u * t * c1 + 3 * u * t * t * c2 + t ** 3 * y1;
        assert.ok(y >= Math.min(y0, y1) - 0.01 && y <= Math.max(y0, y1) + 0.01);
      }
    });
  }
});

test('time labels name the largest unit that starts there, and the first gives context', () => {
  const label = (...t) => timeLabels(t.map(D)).map((l) => [l.text, l.context]);
  assert.deepEqual(label('2019-12-01', '2020-01-01', '2020-02-01'), [['Dec', '2019'], ['2020', ''], ['Feb', '']]);
  assert.deepEqual(label('2020-01-01', '2020-01-08'), [['2020', ''], ['Jan 8', '']]);
  assert.deepEqual(label('2020-03-05T06:00Z'), [['06:00', 'Mar 5, 2020']]);
  assert.deepEqual(label('2020-03-05T06:00:30Z'), [['06:00:30', 'Mar 5, 2020']]);
});

test('years below 100 are not moved to the 1900s', () => {
  const out = timeTicks(D('0010-01-01'), D('0060-01-01'), 5);
  assert.deepEqual(out.map((t) => new Date(t).getUTCFullYear()), [10, 20, 30, 40, 50, 60]);
});

test('dates are shown no finer than the data', () => {
  assert.equal(dateFormat([D('2020-01-01'), D('2021-01-01')])(D('2021-01-01')), '2021');
  assert.equal(dateFormat([D('2020-01-01'), D('2020-02-01')])(D('2020-02-01')), 'Feb 2020');
  assert.equal(dateFormat([D('2020-01-02')])(D('2020-01-02')), 'Jan 2, 2020');
  assert.equal(dateFormat([D('2020-01-02T03:04Z')])(D('2020-01-02T03:04Z')), 'Jan 2, 2020, 03:04 UTC');
});

test('CSV quoting, BOM, CRLF and blank lines', () => {
  const rows = parseCsv('\uFEFFa,"b, ""c"""\r\n\r\n"x\r\ny",2\r\n3,');
  assert.deepEqual(rows.map((r) => r.fields), [['a', 'b, "c"'], ['x\ny', '2'], ['3', '']]);
  assert.deepEqual(rows.map((r) => r.line), [1, 3, 5]);
  assert.throws(() => parseCsv('a,b\n1,"2'), /Line 2: a quote/);
});

test('dates are ISO, UTC and real', () => {
  assert.equal(parseDate('2021'), D('2021-01-01'));
  assert.equal(parseDate('2021-03'), D('2021-03-01'));
  assert.equal(parseDate(' 2024-02-29 '), D('2024-02-29'));
  assert.equal(parseDate('2021-03-04 05:06'), D('2021-03-04T05:06Z'));
  assert.equal(parseDate('2021-03-04T05:06:07.5Z'), D('2021-03-04T05:06:07.500Z'));
  for (const bad of ['', '2021-02-30', '2021-13-01', '2021-00-01', '2021-01-01T24:00', '03/04/2021', '2021-1-1', '2021-03-04T05:06+02:00']) {
    assert.ok(Number.isNaN(parseDate(bad)), bad);
  }
});

test('missing values stay missing and rows are put in order', () => {
  const d = load('date,a\n2021-01-03,3\n2021-01-01,\n2021-01-02,NA\n2021-01-04,0');
  assert.deepEqual(d.series, [{ name: 'a', values: [null, null, 3, 0] }]);
});

test('bad files say which line is wrong', () => {
  const cases = [
    ['', /header/], ['date\n2021', /header/], ['date,a\n', /no rows/],
    ['date,a\n2021,1,2', /Line 2: 3 columns/], ['date,a\n2021,1\nsoon,2', /Line 3: "soon"/],
    ['date,a\n2021,1x', /Line 2: "1x" in a/], ['date,a\n2021,0x10', /isn't a number/],
    ['date,a\n2021,1e999', /isn't a number/],
    ['date,a\n2021,1\n2020,1\n2021-01-01,2', /Lines 2 and 4/], ['date,a\n2021,', /Every value/],
  ];
  for (const [text, error] of cases) assert.throws(() => load(text), error);
});

test('absent months are gaps; weekends in weekday data are not', () => {
  const months = [1, 2, 3, 4, 5, 7, 8, 9].map((m) => Date.UTC(1958, m - 1));
  assert.deepEqual([...findGaps(months)], [5]);
  const weekdays = Array.from({ length: 60 }, (_, i) => D('2024-01-01') + i * DAY)
    .filter((t) => new Date(t).getUTCDay() % 6);
  assert.equal(findGaps(weekdays).size, 0);
  assert.equal(findGaps([0, 1, 100]).size, 0);
});

const co2 = load(readFileSync(new URL('../data/co2.csv', import.meta.url), 'utf8'));
const size = { width: 800, height: 400 };

test('the sample data draws one piece per unbroken stretch', () => {
  assert.equal(co2.times.length, 741);
  // Count the holes by month number, without findGaps.
  const month = co2.times.map((t) => new Date(t).getUTCFullYear() * 12 + new Date(t).getUTCMonth());
  const holes = month.filter((m, i) => i && m - month[i - 1] > 1).length;
  assert.ok(holes > 0);
  for (const d of layout(co2, size).paths) assert.equal(d.match(/M/g).length, holes + 1);
});

test('zooming refits y to what is in view and draws one point past each edge', () => {
  const domain = [D('2000-01-15'), D('2001-01-15')];
  const l = layout(co2, { ...size, domain });
  assert.equal(l.to - l.from, 12);
  assert.equal(co2.times[l.from], D('2000-02-01'));
  assert.equal(l.paths[0].match(/C/g).length, 13);
  assert.ok(l.yTicks[0].value > 360 && l.yTicks.at(-1).value < 380);
  // An edge exactly on a row includes that row.
  const exact = layout(co2, { ...size, domain: [D('2000-02-01'), D('2001-01-01')] });
  assert.equal(exact.to - exact.from, 12);
});

test('everything drawn is inside the plot, at any size', () => {
  for (const width of [1, 200, 320, 960, 2400]) {
    for (const height of [1, 120, 400]) {
      const l = layout(co2, { width, height });
      assert.ok(l.paths.every((d) => !/NaN|Infinity/.test(d)));
      assert.ok(l.xTicks.every((t) => t.x >= l.left && t.x <= l.right));
      assert.ok(l.yTicks.every((t) => t.y >= l.top - 1e-9 && t.y <= l.bottom + 1e-9));
    }
  }
});

test('flat, single-row and all-missing windows still draw', () => {
  for (const csv of ['d,a\n2020,5\n2021,5', 'd,a\n2020,0', 'd,a\n2020,-3', 'd,a,b\n2020,1,\n2021,2,']) {
    const l = layout(load(csv), size);
    assert.ok(l.yTicks.length >= 2);
    assert.ok(l.xTicks.length >= 1);
    assert.ok(!/NaN|Infinity/.test(l.paths.join()));
  }
  const l = layout(load('d,a\n2020,1\n2021,\n2022,\n2023,\n2024,\n2025,2'), { ...size, domain: [D('2021-06-01'), D('2023-06-01')] });
  assert.deepEqual(l.paths, ['']);
});

test('a long series does not overflow the stack', () => {
  const times = Array.from({ length: 300000 }, (_, i) => i * DAY / 24);
  const l = layout({ times, series: [{ name: 'a', values: times.map((t) => Math.sin(t)) }] }, size);
  assert.equal(l.to, 300000);
});
