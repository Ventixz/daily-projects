// CSV text -> { times: [ms], series: [{ name, values: [number | null] }] }

/** Rows of fields, with quotes, doubled quotes, and line breaks inside quotes. */
export function parseCsv(text) {
  const rows = [];
  let row = [], field = '', quoted = false, line = 1, rowLine = 1;
  const endRow = () => {
    row.push(field);
    if (row.length > 1 || row[0].trim() !== '') rows.push({ line: rowLine, fields: row });
    row = [];
    field = '';
  };
  text = text.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n');
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === '\n') line++;
    if (quoted) {
      if (c !== '"') field += c;
      else if (text[i + 1] === '"') { field += '"'; i++; }
      else quoted = false;
    } else if (c === '"' && field === '') quoted = true;
    else if (c === ',') { row.push(field); field = ''; }
    else if (c === '\n') { endRow(); rowLine = line; }
    else field += c;
  }
  if (quoted) throw new Error(`Line ${rowLine}: a quote is never closed`);
  if (field !== '' || row.length) endRow();
  return rows;
}

const DATE = /^(\d{4})(?:-(\d\d)(?:-(\d\d)(?:[T ](\d\d):(\d\d)(?::(\d\d)(?:\.(\d{1,3})\d*)?)?Z?)?)?)?$/;

/** ISO dates only, always UTC. NaN for anything else, including 2021-02-30. */
export function parseDate(text) {
  const m = DATE.exec(text.trim());
  if (!m) return NaN;
  const [y, mo = 1, d = 1, h = 0, mi = 0, s = 0] = m.slice(1, 7).map((v) => (v === undefined ? v : +v));
  const date = new Date(0);
  date.setUTCFullYear(y, mo - 1, d);
  date.setUTCHours(h, mi, s, +(m[7] ?? '0').padEnd(3, '0'));
  // Date rolls 30 February over into March; reading it back shows that.
  const same = date.getUTCMonth() === mo - 1 && date.getUTCDate() === d
    && h < 24 && mi < 60 && s < 60;
  return same ? date.getTime() : NaN;
}

const MISSING = new Set(['', 'na', 'n/a', 'nan', 'null', '-']);
const NUMBER = /^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i;

export function load(text) {
  const [header, ...rows] = parseCsv(text);
  if (!header || header.fields.length < 2) {
    throw new Error('Expected a header row with a date column and at least one more column');
  }
  if (!rows.length) throw new Error('There are no rows under the header');
  const names = header.fields.slice(1).map((s, i) => s.trim() || `Column ${i + 2}`);

  const records = rows.map(({ line, fields }) => {
    if (fields.length !== header.fields.length) {
      throw new Error(`Line ${line}: ${fields.length} columns, but the header has ${header.fields.length}`);
    }
    const time = parseDate(fields[0]);
    if (Number.isNaN(time)) throw new Error(`Line ${line}: "${fields[0]}" isn't a date like 2024-03-31`);
    const values = fields.slice(1).map((raw, i) => {
      const s = raw.trim();
      // Number('') is 0, which would draw missing data as a crash to zero.
      if (MISSING.has(s.toLowerCase())) return null;
      const v = NUMBER.test(s) ? Number(s) : NaN;
      // Not quite the largest double, so high - low can't overflow to Infinity.
      if (!(Math.abs(v) < 1e300)) throw new Error(`Line ${line}: "${s}" in ${names[i]} isn't a number that can be drawn`);
      return v;
    });
    return { line, time, values };
  });
  records.sort((a, b) => a.time - b.time);
  for (let i = 1; i < records.length; i++) {
    if (records[i].time === records[i - 1].time) {
      const [a, b] = [records[i - 1].line, records[i].line].sort((p, q) => p - q);
      throw new Error(`Lines ${a} and ${b} have the same date`);
    }
  }
  if (records.every((r) => r.values.every((v) => v === null))) throw new Error('Every value is missing');
  return {
    times: records.map((r) => r.time),
    series: names.map((name, i) => ({ name, values: records.map((r) => r.values[i]) })),
  };
}

/**
 * Indexes where a line must break because rows are absent altogether.
 * "Too far" is 1.5 times the 90th-percentile spacing. The median would be the
 * obvious choice, but weekday-only data would then break at every weekend.
 */
export function findGaps(times) {
  const steps = times.slice(1).map((t, i) => t - times[i]);
  if (steps.length < 3) return new Set();
  const typical = [...steps].sort((a, b) => a - b)[Math.floor((steps.length - 1) * 0.9)];
  return new Set(steps.flatMap((s, i) => (s > 1.5 * typical ? [i + 1] : [])));
}
