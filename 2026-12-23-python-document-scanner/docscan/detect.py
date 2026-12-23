"""Find the sheet of paper: edges -> connected outlines -> hull -> 4 corners."""

import numpy as np

from . import geometry as geo
from . import image as im

MIN_AREA = 0.08        # of the photo
MIN_COHERENCE = 0.8    # how squarely gradients cross each side (random ones: 0.64)
MIN_SUPPORT = 0.75     # part of the outline that has a real edge under it
# (low, high) Sobel thresholds. 75/200 are the tutorial's. No single pair suits every
# photo: a busy desk joins its clutter to the page below, a pale desk needs less.
THRESHOLDS = [(300, 600), (150, 350), (75, 200), (40, 100), (20, 50)]


def edge_support(quad, near_edge):
    """Fraction of points along the *worst* side that lie on an edge."""
    h, w = near_edge.shape
    worst = 1.0
    for a, b in zip(quad, np.roll(quad, -1, axis=0)):
        n = max(2, int(np.linalg.norm(b - a)))
        p = np.rint(a + (b - a) * np.linspace(0, 1, n)[:, None]).astype(int)
        inside = (p[:, 0] >= 0) & (p[:, 0] < w) & (p[:, 1] >= 0) & (p[:, 1] < h)
        hits = near_edge[p[inside, 1], p[inside, 0]].sum()
        worst = min(worst, hits / n)
    return worst


def coherence(quad, gx, gy):
    """How well gradients line up with the normal of the worst side, 0..1.

    In noise or dense clutter every line has edges under it, but they point anywhere.
    """
    worst = 1.0
    for a, b in zip(quad, np.roll(quad, -1, axis=0)):
        d = (b - a) / np.linalg.norm(b - a)
        p = a + (b - a) * np.linspace(0.05, 0.95, 100)[:, None]
        x, y = im.bilinear(gx, p[:, 0], p[:, 1]), im.bilinear(gy, p[:, 0], p[:, 1])
        across = np.abs(y * d[0] - x * d[1]).sum()
        worst = min(worst, across / max(np.hypot(x, y).sum(), 1e-9))
    return worst


def point_sets(labels, n):
    """The (x, y) pixels of each label 1..n."""
    ys, xs = np.nonzero(labels)
    ids = labels[ys, xs]
    order = np.argsort(ids, kind="stable")
    return np.split(np.column_stack([xs, ys])[order],
                    np.searchsorted(ids[order], np.arange(2, n + 1)))


def candidates(edges):
    """Quads outlined by connected edges, or enclosed by them, with their area."""
    h, w = edges.shape
    # Dilating bridges the 1-2 pixel gaps Canny leaves at corners.
    thick = im.dilate(edges)
    labels, n = im.label_components(thick)
    outlines = point_sets(np.where(edges, labels, 0), n)  # measured on the thin edges
    # Clutter touching the page from outside spoils its outline but not its inside.
    insides = point_sets(*im.label_components(~thick))
    for p in outlines + insides:
        if len(p) < 4 or np.prod(np.ptp(p, axis=0)) < MIN_AREA * h * w:
            continue
        # Points come row by row, and only a row's two ends can be on the hull.
        new_row = np.diff(p[:, 1]) > 0
        hull = geo.convex_hull(p[np.append(True, new_row) | np.append(new_row, True)])
        if len(hull) < 4:
            continue
        quad = geo.hull_to_quad(hull)
        if not geo.is_convex_quad(quad) or geo.side_lengths(quad).min() < 0.05 * min(h, w):
            continue
        area = abs(geo.polygon_area(quad))
        if area >= MIN_AREA * h * w:
            yield area, quad


def refine(quad, gray, reach=4.0):
    """Replace each side by a line fitted to the edge itself, then intersect the lines.

    A corner found from pixels is off by a pixel or more, and a real one is often
    rounded or creased. A side has hundreds of samples, so its line is far more exact.
    """
    lines = []
    steps = np.arange(-reach - 1, reach + 1.01, 0.5)
    for a, b in zip(quad, np.roll(quad, -1, axis=0)):
        d = b - a
        length = np.linalg.norm(d)
        d = d / length
        normal = np.array([-d[1], d[0]])
        base = a + np.linspace(0.08, 0.92, max(8, int(length / 2)))[:, None] * (b - a)
        pos = base[:, None] + steps[None, :, None] * normal
        profile = im.bilinear(gray, pos[..., 0], pos[..., 1])
        slope = np.abs(profile[:, 2:] - profile[:, :-2])
        k = np.clip(np.argmax(slope, axis=1), 1, slope.shape[1] - 2)
        rows = np.arange(len(k))
        l, c, r = slope[rows, k - 1], slope[rows, k], slope[rows, k + 1]
        curve = l - 2 * c + r
        safe = np.where(curve < -1e-6, curve, -1)
        shift = np.where(curve < -1e-6, np.clip(0.5 * (l - r) / safe, -0.5, 0.5), 0)
        t = steps[k + 1] + 0.5 * shift
        p = base + t[:, None] * normal

        good = c > 0.25 * np.median(c)
        for _ in range(4):
            if good.sum() < 6:
                return quad
            centre = p[good].mean(axis=0)
            direction = np.linalg.svd(p[good] - centre, full_matrices=False)[2][0]
            dist = np.abs(geo._cross(direction, p - centre))
            good = dist <= max(0.3, 2.5 * np.median(dist[good]))
        lines.append((centre, direction))

    corners = []
    for (p1, d1), (p2, d2) in zip([lines[-1]] + lines[:-1], lines):
        det = geo._cross(d1, d2)
        if abs(det) < 0.05:
            return quad
        corners.append(p1 + d1 * geo._cross(p2 - p1, d2) / det)
    corners = np.array(corners)
    # A rounded corner may move a fair way. More than this means a line went astray.
    limit = max(6.0, 0.03 * geo.side_lengths(quad).max())
    if np.linalg.norm(corners - quad, axis=1).max() > limit or not geo.is_convex_quad(corners):
        return quad
    return corners


def find_document(gray):
    """Ordered corners of the largest well-supported quad in a ~500 px image, or None."""
    blurred = im.gaussian_blur(gray, 1.1)  # what cv2 uses for a 5x5 kernel
    gx, gy = im.sobel(blurred)
    thin = im.non_max_suppression(gx, gy)
    found = []
    for low, high in THRESHOLDS:
        edges = im.hysteresis(thin, low, high)
        near = im.dilate(edges, 2)
        found += [(area, q) for area, q in candidates(edges)
                  if edge_support(q, near) >= MIN_SUPPORT
                  and coherence(q, gx, gy) >= MIN_COHERENCE]
    if not found:
        return None
    # The largest, over all thresholds: a box printed on the page is a good quad too.
    quad = max(found, key=lambda c: c[0])[1]
    return geo.order_corners(refine(quad, blurred))
