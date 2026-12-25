// Turns points into the text of an SVG path's `d` attribute.

const n = (v) => +v.toFixed(3);

function straight(points) {
  return points.slice(1).map(([x, y]) => `L${n(x)},${n(y)}`).join('');
}

/**
 * Smooth, but never above the higher or below the lower of two neighbours
 * (Steffen, 1990). An ordinary spline can overshoot, which draws peaks that
 * aren't in the data.
 */
function monotone(points) {
  const last = points.length - 1;
  if (last < 2) return straight(points);
  const dx = [], slope = [];
  for (let i = 0; i < last; i++) {
    dx[i] = points[i + 1][0] - points[i][0];
    slope[i] = (points[i + 1][1] - points[i][1]) / dx[i];
  }
  const tangent = [];
  for (let i = 1; i < last; i++) {
    const [a, b] = [slope[i - 1], slope[i]];
    const mean = (a * dx[i] + b * dx[i - 1]) / (dx[i - 1] + dx[i]);
    // At a peak or trough the signs differ and the tangent is flat.
    tangent[i] = (Math.sign(a) + Math.sign(b))
      * Math.min(Math.abs(a), Math.abs(b), Math.abs(mean) / 2);
  }
  tangent[0] = (3 * slope[0] - tangent[1]) / 2;
  tangent[last] = (3 * slope[last - 1] - tangent[last - 1]) / 2;

  let d = '';
  for (let i = 0; i < last; i++) {
    const [x0, y0] = points[i], [x1, y1] = points[i + 1], third = dx[i] / 3;
    d += `C${n(x0 + third)},${n(y0 + third * tangent[i])},`
      + `${n(x1 - third)},${n(y1 - third * tangent[i + 1])},${n(x1)},${n(y1)}`;
  }
  return d;
}

const CURVES = { straight, monotone };

/** Points are [x, y] with x ascending, or null where the line should break. */
export function linePath(points, curve = 'monotone') {
  let d = '', run = [];
  for (const p of [...points, null]) {
    if (p) { run.push(p); continue; }
    if (run.length) {
      d += `M${n(run[0][0])},${n(run[0][1])}`;
      // A lone point becomes a zero-length line, which round caps draw as a dot.
      d += run.length === 1 ? 'Z' : CURVES[curve](run);
    }
    run = [];
  }
  return d;
}
