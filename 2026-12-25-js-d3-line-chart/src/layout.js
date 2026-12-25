// Everything about the picture that can be worked out without a browser.
import { nice, ticks, tickFormat } from './ticks.js';
import { timeTicks, timeLabels } from './time.js';
import { linear } from './scale.js';
import { linePath } from './line.js';
import { bisectLeft } from './search.js';
import { findGaps } from './data.js';

export const MARGIN = { top: 12, right: 20, bottom: 40 };

// Slightly wide for 12px text, so estimates err towards more space.
const textWidth = (text) => text.length * 7;

// Labels are centred on their tick, but pushed back in at the chart's edges.
function placeTicks(x, start, end, count, width) {
  for (; ; count--) {
    const values = timeTicks(start, end, count);
    const out = timeLabels(values).map((label, i) => {
      const at = x(values[i]);
      const inside = (text) => Math.max(textWidth(text) / 2, Math.min(width - textWidth(text) / 2, at));
      return { ...label, value: values[i], x: at, textX: inside(label.text), contextX: inside(label.context) };
    });
    // The count is only a hint: calendar steps can come out twice as dense.
    const fits = out.every((t, i) => !i
      || t.textX - out[i - 1].textX >= (textWidth(t.text) + textWidth(out[i - 1].text)) / 2 + 4);
    if (fits || count <= 1) return out;
  }
}

/** `domain` is the visible [start, end] in ms; the whole data set if left out. */
export function layout({ times, series }, { width, height, domain, curve = 'monotone' }) {
  const [start, end] = domain ?? [times[0], times.at(-1)];
  // Rows inside the window, then one more each side so lines run off the edge.
  const from = bisectLeft(times, start);
  let to = bisectLeft(times, end);
  if (times[to] === end) to++;
  const drawFrom = Math.max(0, from - 1), drawTo = Math.min(times.length, to + 1);

  // A loop, since Math.min(...values) overflows the stack on long series.
  let low = Infinity, high = -Infinity;
  for (const s of series) {
    for (let i = drawFrom; i < drawTo; i++) {
      const v = s.values[i];
      if (v === null) continue;
      if (v < low) low = v;
      if (v > high) high = v;
    }
  }
  if (low > high) [low, high] = [0, 1]; // nothing but missing values in view
  if (low === high) {
    const pad = Math.abs(low) * 0.05 || 1;
    [low, high] = [low - pad, high + pad];
  }

  const bottom = Math.max(MARGIN.top + 1, height - MARGIN.bottom);
  const yCount = Math.max(2, Math.round((bottom - MARGIN.top) / 55));
  const yDomain = nice([low, high], yCount);
  const format = tickFormat(...yDomain, yCount);
  const y = linear(yDomain, [bottom, MARGIN.top]);
  const yTicks = ticks(...yDomain, yCount).map((value) => ({ value, y: y(value), text: format(value) }));

  // The left margin has to fit the longest label, so y comes before x.
  const left = Math.max(...yTicks.map((t) => textWidth(t.text))) + 16;
  const right = Math.max(left + 1, width - MARGIN.right);
  const x = linear([start, end], [left, right]);
  const xTicks = placeTicks(x, start, end, Math.max(2, Math.floor((right - left) / 90)), width);

  const gaps = findGaps(times);
  const paths = series.map((s) => {
    const points = [];
    for (let i = drawFrom; i < drawTo; i++) {
      if (gaps.has(i)) points.push(null);
      points.push(s.values[i] === null ? null : [x(times[i]), y(s.values[i])]);
    }
    return linePath(points, curve);
  });
  return { x, y, xTicks, yTicks, paths, from, to, left, right, bottom, top: MARGIN.top, domain: [start, end] };
}
