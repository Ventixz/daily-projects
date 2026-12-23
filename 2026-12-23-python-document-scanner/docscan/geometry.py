"""Points, polygons and homographies. Points are (x, y); pixel centres are integers."""

import numpy as np


def _cross(a, b):
    return a[..., 0] * b[..., 1] - a[..., 1] * b[..., 0]


def polygon_area(p):
    return 0.5 * float(np.sum(_cross(p, np.roll(p, -1, axis=0))))


def convex_hull(points):
    """Andrew's monotone chain, without collinear points."""
    pts = np.unique(np.asarray(points, float), axis=0)  # sorted by x, then y
    if len(pts) < 3:
        return pts

    def half(seq):
        out = []
        for p in seq:
            while len(out) >= 2 and (
                (out[-1][0] - out[-2][0]) * (p[1] - out[-2][1])
                - (out[-1][1] - out[-2][1]) * (p[0] - out[-2][0])
            ) <= 0:
                out.pop()
            out.append(p)
        return out[:-1]

    pts = pts.tolist()
    return np.array(half(pts) + half(pts[::-1]))


def hull_to_quad(hull):
    """Drop hull sides until 4 are left, always the one whose loss adds the least area.

    Dropping a side means extending its two neighbours until they meet. So the pixel
    staircase goes first, then a dog-eared corner, which gets its missing tip back.
    """
    pts = [tuple(p) for p in hull]
    while len(pts) > 4:
        best = None
        n = len(pts)
        for i in range(n):
            (ax, ay), (bx, by), (cx, cy), (dx, dy) = (pts[(i + k) % n] for k in (-1, 0, 1, 2))
            ux, uy, vx, vy = bx - ax, by - ay, cx - dx, cy - dy
            det = ux * vy - uy * vx
            if det >= -1e-9:  # parallel, or they meet on the far side
                continue
            t = ((cx - bx) * vy - (cy - by) * vx) / det
            x, y = bx + t * ux, by + t * uy
            added = abs((cx - bx) * (y - by) - (cy - by) * (x - bx)) / 2
            if best is None or added < best[0]:
                best = added, i, (x, y)
        if best is None:
            break
        _, i, corner = best
        pts[i] = corner
        del pts[(i + 1) % n]
    return np.array(pts)


def order_corners(pts):
    """Top-left, top-right, bottom-right, bottom-left."""
    pts = np.asarray(pts, float)
    c = pts - pts.mean(axis=0)
    # y points down, so increasing angle is clockwise on screen.
    pts = pts[np.argsort(np.arctan2(c[:, 1], c[:, 0]))]
    return np.roll(pts, -int(np.argmin(pts.sum(axis=1))), axis=0)


def is_convex_quad(q, min_sine=0.05):
    """Convex with no near-straight corner (which would make the homography useless)."""
    q = np.asarray(q, float)
    if q.shape != (4, 2) or not np.isfinite(q).all():
        return False
    e = np.roll(q, -1, axis=0) - q
    length = np.linalg.norm(e, axis=1)
    if length.min() < 1e-6:
        return False
    e /= length[:, None]
    turn = _cross(e, np.roll(e, -1, axis=0))
    # A bow-tie turns both ways, so requiring one sign rejects it as well.
    return bool((turn > min_sine).all() or (turn < -min_sine).all())


def homography(src, dst):
    """The 3x3 matrix taking 4 src points to 4 dst points."""
    src, dst = np.asarray(src, float), np.asarray(dst, float)

    def normaliser(p):
        c = p.mean(axis=0)
        s = 1 / max(np.abs(p - c).max(), 1e-12)
        return np.array([[s, 0, -s * c[0]], [0, s, -s * c[1]], [0, 0, 1]])

    # Without this the 8x8 system mixes entries of size 1 and size 10^7.
    ts, td = normaliser(src), normaliser(dst)
    s, d = apply_homography(ts, src), apply_homography(td, dst)
    rows, rhs = [], []
    for (x, y), (u, v) in zip(s, d):
        rows += [[x, y, 1, 0, 0, 0, -u * x, -u * y], [0, 0, 0, x, y, 1, -v * x, -v * y]]
        rhs += [u, v]
    h = np.append(np.linalg.solve(np.array(rows), np.array(rhs)), 1).reshape(3, 3)
    h = np.linalg.inv(td) @ h @ ts
    return h / h[2, 2]


def apply_homography(h, pts):
    p = np.asarray(pts, float) @ h[:, :2].T + h[:, 2]
    return p[..., :2] / p[..., 2:]


def side_lengths(q):
    """(top, right, bottom, left)"""
    return np.linalg.norm(np.roll(q, -1, axis=0) - q, axis=1)


def true_aspect(quad, image_size):
    """Width / height of the real sheet, or None when the photo can't tell.

    The columns h1, h2 of the unit-square homography are K r1 * width and K r2 * height
    for a camera K = diag(f, f, 1) with its axis through the image centre. r1 and r2 are
    perpendicular unit vectors: perpendicular gives f, equal length gives the ratio.
    """
    w, h = image_size
    size = max(w, h)
    q = (np.asarray(quad, float) - [(w - 1) / 2, (h - 1) / 2]) / size
    m = homography([[0, 0], [1, 0], [1, 1], [0, 1]], q)
    h1, h2 = m[:, 0], m[:, 1]
    # h[2] is how fast that side's direction recedes. If either pair of sides looks
    # parallel in the photo, f cancels out of the equation and only noise is left.
    if min(abs(h1[2]), abs(h2[2])) < 0.03:
        return None
    f2 = -(h1[0] * h2[0] + h1[1] * h2[1]) / (h1[2] * h2[2])
    # Real lenses: from a very wide 0.4x to a 5x telephoto, in units of the long side.
    if not 0.4 ** 2 < f2 < 5 ** 2:
        return None

    def norm(v):
        return np.sqrt((v[0] ** 2 + v[1] ** 2) / f2 + v[2] ** 2)

    return float(norm(h1) / norm(h2))
