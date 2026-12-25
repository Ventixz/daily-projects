// The browser half: draws a layout as SVG and handles pointer and keyboard.
import { layout } from './layout.js';
import { dateFormat } from './time.js';
import { bisectLeft, nearest } from './search.js';

const SVG = 'http://www.w3.org/2000/svg';
let nextId = 0;

// Names come from a user's file, so text always goes in as text, never as HTML.
function svg(tag, attrs = {}, text) {
  const el = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
  if (text !== undefined) el.textContent = text;
  return el;
}
function html(tag, className, text) {
  const el = document.createElement(tag);
  if (className) el.className = className;
  if (text !== undefined) el.textContent = text;
  return el;
}

const number = new Intl.NumberFormat('en-US', { maximumSignificantDigits: 8 });
export const formatValue = (v) => (v === null ? 'no data' : number.format(v));

export function createChart(container, { onZoom = () => {} } = {}) {
  const root = svg('svg', { tabindex: 0, role: 'group' });
  const tip = html('div', 'tip');
  const live = html('div', 'visually-hidden');
  live.setAttribute('aria-live', 'polite');
  tip.hidden = true;
  container.replaceChildren(root, tip, live);
  const clipId = `plot-${nextId++}`;

  let data = null, view = null, domain = null, curve = 'monotone';
  let active = -1, drag = null, showDate = String;
  let hover, brush;

  function draw() {
    if (!data) return;
    const width = container.clientWidth, height = container.clientHeight;
    view = layout(data, { width, height, domain, curve });
    const { left, right, top, bottom } = view;
    root.setAttribute('viewBox', `0 0 ${width} ${height}`);

    const clip = svg('clipPath', { id: clipId });
    // A little taller than the plot, or a line along its edge loses half its width.
    clip.append(svg('rect', { x: left, y: top - 3, width: right - left, height: bottom - top + 6 }));
    const axes = svg('g', { 'aria-hidden': true });
    for (const t of view.yTicks) {
      axes.append(
        svg('line', { class: 'grid', x1: left, x2: right, y1: t.y, y2: t.y }),
        svg('text', { class: 'tick', x: left - 8, y: t.y, dy: '0.32em', 'text-anchor': 'end' }, t.text),
      );
    }
    axes.append(svg('line', { class: 'axis', x1: left, x2: right, y1: bottom, y2: bottom }));
    for (const t of view.xTicks) {
      axes.append(
        svg('line', { class: 'axis', x1: t.x, x2: t.x, y1: bottom, y2: bottom + 5 }),
        svg('text', { class: 'tick', x: t.textX, y: bottom + 18, 'text-anchor': 'middle' }, t.text),
      );
      if (t.context) {
        axes.append(svg('text', { class: 'tick', x: t.contextX, y: bottom + 33, 'text-anchor': 'middle' }, t.context));
      }
    }
    const lines = svg('g', { 'clip-path': `url(#${clipId})` });
    view.paths.forEach((d, i) => {
      lines.append(svg('path', { class: 'line', d, style: `stroke: var(--series-${i + 1})` }));
    });
    brush = svg('rect', { class: 'brush', y: top, height: bottom - top, width: 0 });
    hover = svg('g', { 'aria-hidden': true });
    root.replaceChildren(clip, axes, lines, brush, hover);
    if (active >= view.from && active < view.to) show(active);
    else hide();
  }

  function hide() {
    active = -1;
    tip.hidden = true;
    hover?.replaceChildren();
  }

  function show(i, announce = false) {
    active = i;
    const x = view.x(data.times[i]);
    hover.replaceChildren(svg('line', { class: 'crosshair', x1: x, x2: x, y1: view.top, y2: view.bottom }));
    tip.replaceChildren(html('div', 'tip-date', showDate(data.times[i])));
    data.series.forEach((s, k) => {
      const v = s.values[i];
      if (v !== null) {
        hover.append(svg('circle', { class: 'dot', cx: x, cy: view.y(v), r: 4.5, style: `fill: var(--series-${k + 1})` }));
      }
      const row = html('div', 'tip-row');
      const key = html('span', 'key');
      key.style.background = `var(--series-${k + 1})`;
      row.append(key, html('strong', '', formatValue(v)), html('span', 'tip-name', s.name));
      tip.append(row);
    });
    tip.hidden = false;
    // Flip to the other side of the crosshair when it would leave the chart.
    const flipped = x + 12 + tip.offsetWidth > container.clientWidth;
    const px = flipped ? Math.max(0, x - 12 - tip.offsetWidth) : x + 12;
    tip.style.transform = `translate(${px}px, ${view.top}px)`;
    if (announce) {
      live.textContent = `${showDate(data.times[i])}: ${data.series.map((s) => `${s.name} ${formatValue(s.values[i])}`).join(', ')}`;
    }
  }

  const pointerX = (e) => {
    const x = e.clientX - root.getBoundingClientRect().left;
    return Math.min(Math.max(x, view.left), view.right);
  };

  root.addEventListener('pointerdown', (e) => {
    // A finger dragging reads values; only a mouse or pen selects a range.
    if (!view || e.button !== 0 || e.pointerType === 'touch') return;
    drag = pointerX(e);
    // Without capture, letting go outside the chart leaves the drag stuck on.
    root.setPointerCapture(e.pointerId);
  });
  root.addEventListener('pointermove', (e) => {
    if (!view) return;
    const x = pointerX(e);
    if (drag !== null) {
      brush.setAttribute('x', Math.min(drag, x));
      brush.setAttribute('width', Math.abs(x - drag));
    }
    const i = nearest(data.times, view.x.invert(x), view.from, view.to);
    if (i >= 0) show(i);
  });
  root.addEventListener('pointerup', (e) => {
    if (drag === null) return;
    const [a, b] = [drag, pointerX(e)].sort((p, q) => p - q);
    drag = null;
    brush.setAttribute('width', 0);
    if (b - a >= 5) zoom([view.x.invert(a), view.x.invert(b)]); // else it was a click
  });
  root.addEventListener('pointercancel', () => { drag = null; brush?.setAttribute('width', 0); });
  root.addEventListener('pointerleave', () => { if (drag === null) hide(); });
  root.addEventListener('dblclick', () => zoom(null));
  root.addEventListener('blur', hide);
  root.addEventListener('keydown', (e) => {
    if (!view || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'Escape') {
      if (active >= 0) hide();
      else zoom(null);
      return;
    }
    const { from, to } = view;
    if (from >= to) return;
    const step = e.shiftKey ? 12 : 1;
    const target = {
      ArrowLeft: active < 0 ? to - 1 : active - step,
      ArrowRight: active < 0 ? from : active + step,
      Home: from,
      End: to - 1,
    }[e.key];
    if (target === undefined) return;
    e.preventDefault();
    show(Math.min(Math.max(target, from), to - 1), true);
  });

  /** Zooms to [start, end] in ms, or back out for null. False if too narrow. */
  function zoom(next) {
    if (!data) return false;
    if (next) {
      const [first, last] = [data.times[0], data.times.at(-1)];
      next = [Math.max(first, next[0]), Math.min(last, next[1])];
      const inside = bisectLeft(data.times, next[1] + 1) - bisectLeft(data.times, next[0]);
      if (inside < 2) return false;
      if (next[0] === first && next[1] === last) next = null;
    }
    domain = next;
    draw();
    onZoom(domain);
    return true;
  }

  new ResizeObserver(draw).observe(container);
  return {
    zoom,
    setData(next, label) {
      data = next;
      domain = null;
      active = -1;
      drag = null;
      showDate = dateFormat(data.times);
      root.setAttribute('aria-label', `${label}. Line chart. Arrow keys read out values; the same numbers are in the table below.`);
      draw();
      onZoom(null);
    },
    setCurve(next) { curve = next; draw(); },
  };
}
