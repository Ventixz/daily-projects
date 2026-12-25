/** First index whose value is >= x, in an ascending array. */
export function bisectLeft(a, x) {
  let lo = 0, hi = a.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (a[mid] < x) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

/** Index of the value nearest x within [from, to); the earlier one on a tie. */
export function nearest(a, x, from = 0, to = a.length) {
  if (from >= to) return -1;
  const i = Math.min(Math.max(bisectLeft(a, x), from), to - 1);
  return i > from && x - a[i - 1] <= a[i] - x ? i - 1 : i;
}
