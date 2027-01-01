"""Finds corners and describes what each one looks like.

Follows "Multi-Image Matching using Multi-Scale Oriented Patches" (Brown, Szeliski, Winder 2005).
"""

from dataclasses import dataclass

import numpy as np

from .image import blur, resize, sample

LEVEL_STEP = 2 ** 0.5   # each level is this much smaller than the one before
LEVELS = 4
PER_LEVEL = (700, 450, 300, 200)
BORDER = 12             # corners closer to the edge than this are dropped
GRID = 8                # the description is GRID x GRID samples ...
SPACING = 5             # ... this many pixels apart


@dataclass
class Features:
    points: np.ndarray        # (n, 2) x and y, in pixels of the image that was given
    descriptors: np.ndarray   # (n, 64) each with mean 0 and length 1


def corner_strength(gray):
    """High where the image changes in every direction, low on plain areas and along straight edges."""
    smooth = blur(gray, 1.0)
    gy, gx = np.gradient(smooth)
    xx, yy, xy = blur(gx * gx, 1.5), blur(gy * gy, 1.5), blur(gx * gy, 1.5)
    return (xx * yy - xy * xy) / (xx + yy + 1e-8)


def find_peaks(strength, threshold=1e-5):
    """Pixels higher than their eight neighbours, moved to the top of the parabola through them."""
    s = strength
    middle = s[1:-1, 1:-1]
    peak = middle > threshold
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            if dy or dx:
                other = s[1 + dy:s.shape[0] - 1 + dy, 1 + dx:s.shape[1] - 1 + dx]
                # ">" on one side and ">=" on the other: of two equal neighbours exactly one counts
                peak &= middle > other if (dy, dx) > (0, 0) else middle >= other
    y, x = np.nonzero(peak)
    y, x = y + 1, x + 1
    inside = (x >= BORDER) & (y >= BORDER) & (x < s.shape[1] - BORDER) & (y < s.shape[0] - BORDER)
    y, x = y[inside], x[inside]

    def top(before, here, after):
        return np.clip(0.5 * (before - after) / (before - 2 * here + after - 1e-12), -0.5, 0.5)

    here = s[y, x]
    px = x + top(s[y, x - 1], here, s[y, x + 1])
    py = y + top(s[y - 1, x], here, s[y + 1, x])
    return np.stack([px, py], axis=1), here


def spread_out(points, strength, count):
    """Picks corners all over the image, not just in its busiest part.

    Each corner gets a radius: the distance to the nearest stronger one. The largest radii win.
    """
    order = np.argsort(-strength, kind="stable")[:4000]
    points = points[order]
    if len(points) <= count:
        return points
    radius = np.full(len(points), np.inf)
    for i in range(1, len(points)):     # sorted, so the stronger ones come first
        radius[i] = np.min(np.sum((points[:i] - points[i]) ** 2, axis=1))
    return points[np.argsort(-radius, kind="stable")[:count]]


def describe(gray, points):
    """64 brightness samples around each corner, on a grid turned to the corner's own direction."""
    soft = blur(gray, 4.5)
    gy, gx = np.gradient(soft)
    dx = sample(gx, points[:, 0], points[:, 1])
    dy = sample(gy, points[:, 0], points[:, 1])
    length = np.hypot(dx, dy) + 1e-12
    cos, sin = (dx / length)[:, None], (dy / length)[:, None]
    offset = (np.arange(GRID) - (GRID - 1) / 2) * SPACING
    v, u = (a.ravel()[None, :] for a in np.meshgrid(offset, offset, indexing="ij"))
    patch = sample(blur(gray, 2.0), points[:, :1] + cos * u - sin * v, points[:, 1:] + sin * u + cos * v)
    patch = patch - patch.mean(axis=1, keepdims=True)
    size = np.linalg.norm(patch, axis=1, keepdims=True)
    return patch / np.maximum(size, 1e-6), size[:, 0] > 0.02


def find_features(gray):
    """Corners at several sizes, so photos taken at somewhat different zoom still match."""
    height, width = gray.shape
    points, descriptors = [np.zeros((0, 2))], [np.zeros((0, GRID * GRID), np.float32)]
    for level in range(LEVELS):
        w, h = round(width / LEVEL_STEP ** level), round(height / LEVEL_STEP ** level)
        if min(w, h) < 4 * BORDER:
            break
        small = resize(gray, w, h) if level else gray
        found = spread_out(*find_peaks(corner_strength(small)), PER_LEVEL[level])
        if not len(found):
            continue
        description, usable = describe(small, found)
        # pixel centres are at whole numbers, so the image starts at -0.5
        points.append(((found + 0.5) * [width / w, height / h] - 0.5)[usable])
        descriptors.append(description[usable])
    return Features(np.concatenate(points), np.concatenate(descriptors))


def match(a, b, ratio=0.8):
    """Pairs (index in a, index in b) that pick each other and have no close second choice."""
    if len(a.points) < 2 or len(b.points) < 2:
        return np.zeros((0, 2), int)
    similarity = a.descriptors @ b.descriptors.T
    rows = np.arange(len(similarity))
    best = similarity.argmax(axis=1)
    second = np.partition(similarity, -2, axis=1)[:, -2]
    # both have length 1, so the squared distance is 2 - 2 * similarity
    distinct = 1 - similarity[rows, best] < ratio ** 2 * (1 - second)
    mutual = similarity.argmax(axis=0)[best] == rows
    keep = distinct & mutual
    return np.stack([rows[keep], best[keep]], axis=1)
