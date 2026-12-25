// Calendar ticks, all in UTC. Times are plain milliseconds.
import { ticks, tickStep } from './ticks.js';

const SECOND = 1000;
const MINUTE = 60 * SECOND;
const HOUR = 60 * MINUTE;
export const DAY = 24 * HOUR;
const MONTH = 30 * DAY; // only used to compare sizes
const YEAR = 365 * DAY;

// Date.UTC(5, 0) means 1905, so the year is set separately.
const utc = (year, month) => new Date(0).setUTCFullYear(year, month, 1);

// Equal-length units line up with the epoch, a Thursday; weeks start on Sunday.
const fixed = (size, offset = 0) => ({
  size,
  ceil: (t) => Math.ceil((t - offset) / size) * size + offset,
  next: (t) => t + size,
});
const months = (k) => ({
  size: k * MONTH,
  ceil(t) {
    const d = new Date(t);
    const month = Math.floor(d.getUTCMonth() / k) * k;
    const floor = utc(d.getUTCFullYear(), month);
    return floor < t ? utc(d.getUTCFullYear(), month + k) : floor;
  },
  next(t) {
    const d = new Date(t);
    return utc(d.getUTCFullYear(), d.getUTCMonth() + k);
  },
});
const years = (k) => ({
  size: k * YEAR,
  ceil(t) {
    const year = Math.floor(new Date(t).getUTCFullYear() / k) * k;
    const floor = utc(year, 0);
    return floor < t ? utc(year + k, 0) : floor;
  },
  next: (t) => utc(new Date(t).getUTCFullYear() + k, 0),
});

// Clocks and calendars don't count in tens, so the round steps are a list.
const INTERVALS = [
  ...[1, 5, 15, 30].map((k) => fixed(k * SECOND)),
  ...[1, 5, 15, 30].map((k) => fixed(k * MINUTE)),
  ...[1, 3, 6, 12].map((k) => fixed(k * HOUR)),
  fixed(DAY),
  fixed(2 * DAY),
  fixed(7 * DAY, 3 * DAY),
  months(1),
  months(3),
  years(1),
];

function pick(start, stop, count) {
  const target = (stop - start) / count;
  const i = INTERVALS.findIndex((v) => v.size > target);
  if (i === -1) return years(Math.max(1, tickStep(start / YEAR, stop / YEAR, count)));
  if (i === 0) return null; // under a second: ordinary numbers
  const [below, above] = [INTERVALS[i - 1], INTERVALS[i]];
  return target / below.size < above.size / target ? below : above;
}

export function timeTicks(start, stop, count) {
  if (!(count > 0)) return [];
  if (start === stop) return [start];
  const interval = pick(start, stop, count);
  if (!interval) return ticks(start, stop, Math.min(count, stop - start));
  const out = [];
  for (let t = interval.ceil(start); t <= stop; t = interval.next(t)) out.push(t);
  return out;
}

const format = (options) => {
  const f = new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', ...options });
  return (t) => f.format(t);
};
const asYear = (t) => String(new Date(t).getUTCFullYear());
const asMonth = format({ month: 'short' });
const asDay = format({ month: 'short', day: 'numeric' });
const asTime = (t) => new Date(t).toISOString().slice(-13, -8);
const asSecond = (t) => new Date(t).toISOString().slice(-13, -5);
const asMs = (t) => new Date(t).toISOString().slice(-13, -1);

/**
 * Each tick is labelled by the largest unit it starts: 2020, Feb, Mar.
 * The first tick also gets a second line with whatever its own label leaves
 * out, or a zoomed-in axis reading "Feb Mar Apr" would never say which year.
 */
export function timeLabels(times) {
  return times.map((t, i) => {
    let text, context = '';
    const year = asYear(t);
    if (t % SECOND) [text, context] = [asMs(t), `${asDay(t)}, ${year}`];
    else if (t % MINUTE) [text, context] = [asSecond(t), `${asDay(t)}, ${year}`];
    else if (t % DAY) [text, context] = [asTime(t), `${asDay(t)}, ${year}`];
    else if (new Date(t).getUTCDate() !== 1) [text, context] = [asDay(t), year];
    else if (new Date(t).getUTCMonth() !== 0) [text, context] = [asMonth(t), year];
    else text = year;
    return { text, context: i === 0 ? context : '' };
  });
}

/** Full dates for the tooltip and table, no finer than the data needs. */
export function dateFormat(times) {
  if (times.some((t) => t % DAY)) {
    return (t) => `${asDay(t)}, ${asYear(t)}, ${t % MINUTE ? asSecond(t) : asTime(t)} UTC`;
  }
  if (times.some((t) => new Date(t).getUTCDate() !== 1)) return (t) => `${asDay(t)}, ${asYear(t)}`;
  if (times.some((t) => new Date(t).getUTCMonth() !== 0)) return (t) => `${asMonth(t)} ${asYear(t)}`;
  return asYear;
}
