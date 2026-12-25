import { createChart, formatValue } from './chart.js';
import { load } from './data.js';
import { dateFormat } from './time.js';

const $ = (id) => document.getElementById(id);
const MAX_SERIES = 8; // the palette has eight colours that stay tellable apart
const MAX_ROWS = 2000;
let data = null;

const chart = createChart($('chart'), {
  onZoom(domain) {
    $('reset').disabled = !domain;
    fillTable(domain);
  },
});

function fillTable(domain) {
  const show = dateFormat(data.times);
  const cell = (tag, text) => Object.assign(document.createElement(tag), { textContent: text });
  const row = (cells) => { const tr = document.createElement('tr'); tr.append(...cells); return tr; };
  const [start, end] = domain ?? [-Infinity, Infinity];
  const visible = data.times.flatMap((t, i) => (t >= start && t <= end ? [i] : []));
  $('head').replaceChildren(row(['Date', ...data.series.map((s) => s.name)].map((t) => cell('th', t))));
  $('body').replaceChildren(...visible.slice(0, MAX_ROWS).map((i) => row([
    cell('th', show(data.times[i])), ...data.series.map((s) => cell('td', formatValue(s.values[i]))),
  ])));
  const cut = visible.length > MAX_ROWS ? `, first ${MAX_ROWS} shown` : '';
  $('count').textContent = `(${visible.length} rows${cut})`;
}

function open(text, title, note) {
  const next = load(text); // throws before anything on the page has changed
  const extra = next.series.length - MAX_SERIES;
  next.series = next.series.slice(0, MAX_SERIES);
  if (next.series.every((s) => s.values.every((v) => v === null))) throw new Error('Every value is missing');
  data = next;
  $('title').textContent = title;
  $('note').textContent = note + (extra > 0 ? ` Showing the first ${MAX_SERIES} columns; ${extra} left out.` : '');
  $('legend').replaceChildren(...data.series.map((s, i) => {
    const item = document.createElement('li');
    const key = document.createElement('span');
    key.className = 'key';
    key.style.background = `var(--series-${i + 1})`;
    item.append(key, s.name);
    return item;
  }));
  $('error').textContent = '';
  chart.setData(data, title);
}

$('reset').addEventListener('click', () => chart.zoom(null));
$('smooth').addEventListener('change', (e) => chart.setCurve(e.target.checked ? 'monotone' : 'straight'));
$('file').addEventListener('change', async (e) => {
  const [file] = e.target.files;
  if (!file) return;
  try {
    open(await file.text(), file.name, 'Read in this page; nothing is uploaded.');
  } catch (err) {
    $('error').textContent = `${file.name}: ${err.message}`;
  }
  e.target.value = ''; // so choosing the same file again, once fixed, still fires
});

try {
  const res = await fetch('data/co2.csv');
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  open(await res.text(), 'Carbon dioxide in the air at Mauna Loa',
    'Parts per million, monthly. The axis starts near the lowest value, not at zero. Data: Scripps CO\u2082 Program, CC BY 4.0.');
} catch (err) {
  $('error').textContent = `Couldn't load the sample data: ${err.message}`;
}
