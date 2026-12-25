// Round-number ticks: steps of 1, 2 or 5 times a power of ten.

// Geometric midpoints between 1, 2, 5 and 10, so each step size is used for
// the range of raw steps it is closest to as a ratio.
const TO_10 = Math.sqrt(50);
const TO_5 = Math.sqrt(10);
const TO_2 = Math.sqrt(2);

// Returns [first, last, inc]: ticks are i * inc for i in first..last.
// For steps below 1, inc is negative and means "divide by -inc". 3 / 10 is the
// double nearest 0.3; 3 * 0.1 is 0.30000000000000004.
function spec(start, stop, count) {
  const raw = (stop - start) / Math.max(0, count);
  const power = Math.floor(Math.log10(raw));
  const error = raw / 10 ** power;
  const factor = error >= TO_10 ? 10 : error >= TO_5 ? 5 : error >= TO_2 ? 2 : 1;
  let first, last, inc;
  if (power < 0) {
    inc = 10 ** -power / factor;
    first = Math.round(start * inc);
    last = Math.round(stop * inc);
    if (first / inc < start) first++;
    if (last / inc > stop) last--;
    inc = -inc;
  } else {
    inc = 10 ** power * factor;
    first = Math.round(start / inc);
    last = Math.round(stop / inc);
    if (first * inc < start) first++;
    if (last * inc > stop) last--;
  }
  // Asking for one tick can land between two round numbers and find none.
  if (last < first && count >= 0.5 && count < 2) return spec(start, stop, count * 2);
  return [first, last, inc];
}

/** Round values inside [start, stop], roughly `count` of them. Needs start <= stop. */
export function ticks(start, stop, count) {
  if (!(count > 0)) return [];
  if (start === stop) return [start];
  const [first, last, inc] = spec(start, stop, count);
  // Counted from 0, since past 2^53 `i++` leaves i unchanged and never ends.
  return Array.from({ length: Math.max(0, last - first + 1) }, (_, k) => {
    const i = first + k;
    return (inc < 0 ? i / -inc : i * inc) + 0; // -0 + 0 is 0
  });
}

/** The distance between those ticks. */
export function tickStep(start, stop, count) {
  const inc = spec(start, stop, count)[2];
  return inc < 0 ? 1 / -inc : inc;
}

/** Widen [start, stop] outwards to round numbers. */
export function nice(domain, count = 10) {
  let [start, stop] = domain, previous;
  if (start === stop) return domain;
  // Widening can make a bigger step the right one, so repeat until it settles.
  for (let i = 0; i < 10; i++) {
    const inc = spec(start, stop, count)[2];
    if (inc === previous) return [start, stop];
    if (inc > 0) {
      start = Math.floor(start / inc) * inc;
      stop = Math.ceil(stop / inc) * inc;
    } else {
      start = Math.floor(start * -inc) / -inc;
      stop = Math.ceil(stop * -inc) / -inc;
    }
    previous = inc;
  }
  // With a count near 1, a range across zero grows every time and never settles.
  return domain;
}

/** Formats every tick with the decimals the step needs: 1.0, 1.5, 2.0. */
export function tickFormat(start, stop, count) {
  const step = start === stop ? 1 : tickStep(start, stop, count);
  const decimals = Math.min(20, Math.max(0, -Math.floor(Math.log10(step) + 1e-9)));
  const f = new Intl.NumberFormat('en-US', {
    minimumFractionDigits: decimals, maximumFractionDigits: decimals,
  });
  return (v) => f.format(v === 0 ? 0 : v).replace('-', '\u2212'); // no "-0"
}
