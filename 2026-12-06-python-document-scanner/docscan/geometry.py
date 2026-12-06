"""Shapes in the edge map: connected components, convex hulls, polygon
simplification (Douglas-Peucker), corner ordering and line fitting.

Points are (x, y) float arrays with shape (N, 2). Image arrays are indexed
[y, x].
"""
from __future__ import annotations

import numpy as np


def label_components(mask: np.ndarray) -> list[np.ndarray]:
    """8-connected components of a boolean mask, each as an (N, 2) int array of (x, y).

    A depth-first flood fill that only visits True pixels. Edge maps are
    sparse (a few percent of pixels), so a Python loop over them is fine.
    """
    h, w = mask.shape
    ys, xs = np.nonzero(mask)
    remaining = set(zip(ys.tolist(), xs.tolist()))
    comps: list[np.ndarray] = []
    neigh = [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)]
    while remaining:
        seed = remaining.pop()
        stack = [seed]
        pts = [seed]
        while stack:
            y, x = stack.pop()
            for dy, dx in neigh:
                p = (y + dy, x + dx)
                if p in remaining:
                    remaining.remove(p)
                    stack.append(p)
                    pts.append(p)
        arr = np.array(pts, dtype=np.int64)[:, ::-1]  # -> (x, y)
        comps.append(arr)
    comps.sort(key=len, reverse=True)
    return comps


def _row_extremes(points: np.ndarray) -> np.ndarray:
    """Only the leftmost and rightmost point of each row can be on the hull."""
    pts = np.asarray(points)
    order = np.lexsort((pts[:, 0], pts[:, 1]))
    p = pts[order]
    y = p[:, 1]
    first = np.r_[True, y[1:] != y[:-1]]
    last = np.r_[y[1:] != y[:-1], True]
    return np.unique(np.vstack([p[first], p[last]]), axis=0)


def convex_hull(points: np.ndarray, prefilter: bool = True) -> np.ndarray:
    """Andrew's monotone chain. Returns hull vertices counter-clockwise in
    standard maths axes (clockwise on screen, where y points down), with no
    repeated first point and no collinear points."""
    pts = np.asarray(points, dtype=np.float64)
    if prefilter and len(pts) > 64:
        pts = _row_extremes(pts).astype(np.float64)
    pts = np.unique(pts, axis=0)  # sorted by x, then y
    if len(pts) < 3:
        return pts

    def cross(o, a, b):
        return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])

    lower: list = []
    for p in pts:
        while len(lower) >= 2 and cross(lower[-2], lower[-1], p) <= 0:
            lower.pop()
        lower.append(tuple(p))
    upper: list = []
    for p in pts[::-1]:
        while len(upper) >= 2 and cross(upper[-2], upper[-1], p) <= 0:
            upper.pop()
        upper.append(tuple(p))
    return np.array(lower[:-1] + upper[:-1], dtype=np.float64)


def polygon_area(poly: np.ndarray) -> float:
    """Shoelace formula, absolute value."""
    x, y = poly[:, 0], poly[:, 1]
    return 0.5 * abs(float(np.dot(x, np.roll(y, -1)) - np.dot(y, np.roll(x, -1))))


def perimeter(poly: np.ndarray) -> float:
    return float(np.linalg.norm(poly - np.roll(poly, -1, axis=0), axis=1).sum())


def _point_line_dist(pts: np.ndarray, a: np.ndarray, b: np.ndarray) -> np.ndarray:
    d = b - a
    n = np.hypot(d[0], d[1])
    if n == 0:
        return np.hypot(pts[:, 0] - a[0], pts[:, 1] - a[1])
    return np.abs(d[0] * (pts[:, 1] - a[1]) - d[1] * (pts[:, 0] - a[0])) / n


def douglas_peucker(chain: np.ndarray, epsilon: float) -> np.ndarray:
    """Simplify an open polyline: keep the endpoints, and recursively keep the
    point farthest from the chord while it is farther than epsilon."""
    if len(chain) < 3:
        return chain
    keep = np.zeros(len(chain), dtype=bool)
    keep[0] = keep[-1] = True
    stack = [(0, len(chain) - 1)]
    while stack:
        i, j = stack.pop()
        if j - i < 2:
            continue
        d = _point_line_dist(chain[i + 1 : j], chain[i], chain[j])
        k = int(np.argmax(d))
        if d[k] > epsilon:
            m = i + 1 + k
            keep[m] = True
            stack += [(i, m), (m, j)]
    return chain[keep]


def approx_closed(poly: np.ndarray, epsilon: float, cleanup: bool = True) -> np.ndarray:
    """Douglas-Peucker on a closed polygon.

    Both split points always survive, so they must be real corners. Splitting
    at vertex 0 (the obvious choice) fails whenever vertex 0 lies in the
    middle of a side: the result keeps a fifth "corner" there. Instead split
    at the two vertices farthest apart, found with two farthest-point passes.
    On a convex quad those are opposite corners. A last pass drops any vertex
    that still sits within epsilon of the line through its neighbours.
    """
    if len(poly) <= 3:
        return poly
    i = int(np.argmax(np.linalg.norm(poly - poly[0], axis=1)))
    j = int(np.argmax(np.linalg.norm(poly - poly[i], axis=1)))
    poly = np.roll(poly, -i, axis=0)
    j = (j - i) % len(poly)
    a = douglas_peucker(poly[: j + 1], epsilon)
    b = douglas_peucker(np.vstack([poly[j:], poly[:1]]), epsilon)
    out = np.vstack([a[:-1], b[:-1]])
    changed = cleanup
    while changed and len(out) > 3:
        changed = False
        for k in range(len(out)):
            prev, nxt = out[k - 1], out[(k + 1) % len(out)]
            if _point_line_dist(out[k : k + 1], prev, nxt)[0] <= epsilon:
                out = np.delete(out, k, axis=0)
                changed = True
                break
    return out


def approx_quad(hull: np.ndarray, fracs=(0.01, 0.02, 0.03, 0.05, 0.08, 0.12)) -> np.ndarray | None:
    """Try growing tolerances (as a fraction of the perimeter) until the hull
    simplifies to exactly four corners. 0.02 is the tutorial's choice."""
    peri = perimeter(hull)
    for f in fracs:
        q = approx_closed(hull, f * peri)
        if len(q) == 4:
            return q
        if len(q) < 4:
            return None
    return None


def order_corners(pts: np.ndarray) -> np.ndarray:
    """Order four points as top-left, top-right, bottom-right, bottom-left.

    Sorts by angle around the centroid, then starts at the point with the
    smallest x+y. The tutorial picks each corner on its own (min x+y, min
    y-x, max x+y, max y-x), and that can pick one point twice. A strongly
    foreshortened page such as (0,0) (200,10) (120,60) (80,60) gives the
    top-right corner as both "top-right" and "bottom-right".
    """
    pts = np.asarray(pts, dtype=np.float64)
    c = pts.mean(axis=0)
    ang = np.arctan2(pts[:, 1] - c[1], pts[:, 0] - c[0])  # clockwise on screen
    p = pts[np.argsort(ang)]
    start = int(np.argmin(p[:, 0] + p[:, 1]))
    return np.roll(p, -start, axis=0)


def is_convex(quad: np.ndarray) -> bool:
    signs = []
    for i in range(len(quad)):
        o, a, b = quad[i], quad[(i + 1) % len(quad)], quad[(i + 2) % len(quad)]
        signs.append((a[0] - o[0]) * (b[1] - a[1]) - (a[1] - o[1]) * (b[0] - a[0]))
    signs = np.array(signs)
    return bool(np.all(signs > 0) or np.all(signs < 0))


def fit_line(pts: np.ndarray) -> tuple[np.ndarray, float]:
    """Total least squares line through points: returns (unit normal n, c) with n.p = c.

    The normal is the direction of least spread, i.e. the last right singular
    vector of the centred points. Unlike y = mx + b this handles vertical lines.
    """
    c = pts.mean(axis=0)
    _, _, vt = np.linalg.svd(pts - c, full_matrices=False)
    n = vt[-1]
    return n, float(n @ c)


def intersect(l1: tuple[np.ndarray, float], l2: tuple[np.ndarray, float]) -> np.ndarray | None:
    a = np.vstack([l1[0], l2[0]])
    if abs(np.linalg.det(a)) < 1e-9:
        return None
    return np.linalg.solve(a, np.array([l1[1], l2[1]]))


def refine_quad(quad: np.ndarray, edge_pts: np.ndarray, band: float = 3.0, trim: float = 0.15) -> np.ndarray:
    """Sharpen corners by fitting a line to the edge pixels along each side.

    Blurring rounds a page's corners, so the hull vertex sits slightly inside
    the real corner. Fit each side to the pixels within `band` px of it,
    ignoring the `trim` fraction at each end (that's where the rounding is),
    then intersect neighbouring lines. If a side has too few pixels, or a
    corner moves too far, keep the original quad.
    """
    pts = edge_pts.astype(np.float64)
    lines = []
    for i in range(4):
        a, b = quad[i], quad[(i + 1) % 4]
        d = b - a
        length = np.hypot(*d)
        if length < 10:
            return quad
        t = ((pts - a) @ d) / (length * length)
        dist = _point_line_dist(pts, a, b)
        sel = pts[(dist <= band) & (t >= trim) & (t <= 1 - trim)]
        if len(sel) < 8:
            return quad
        lines.append(fit_line(sel))
    out = []
    for i in range(4):
        p = intersect(lines[i - 1], lines[i])  # side i-1 ends at corner i
        if p is None:
            return quad
        out.append(p)
    out = np.array(out)
    if np.max(np.linalg.norm(out - quad, axis=1)) > 4 * band:
        return quad
    return out


def refine_quad_iter(quad: np.ndarray, edge_pts: np.ndarray, bands=(8.0, 4.0, 2.0)) -> np.ndarray:
    """Refine repeatedly, narrowing the band each pass.

    If a Douglas-Peucker corner is badly off, a narrow band around the wrong
    side catches only a sliver of the real edge and the fitted line tilts.
    A wide first pass captures the whole side, and the later narrow passes
    drop stray pixels once the side is in the right place.
    """
    for b in bands:
        quad = refine_quad(quad, edge_pts, band=b)
    return quad
