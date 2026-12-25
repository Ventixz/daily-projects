/**
 * A straight-line map from data values to pixels, with its inverse.
 * SVG's y grows downwards, so a y scale simply has a backwards range.
 */
export function linear([d0, d1], [r0, r1]) {
  const span = d1 - d0;
  // One data value has no span to divide by: put it in the middle.
  const scale = (v) => {
    const t = span ? (v - d0) / span : 0.5;
    return r0 * (1 - t) + r1 * t; // exact at both ends, unlike r0 + t * (r1 - r0)
  };
  scale.invert = (p) => {
    const t = r1 - r0 ? (p - r0) / (r1 - r0) : 0.5;
    return d0 * (1 - t) + d1 * t;
  };
  return scale;
}
