"""Convex hull and minimum-area enclosing rectangle, from scratch.

This is what ``cv2.minAreaRect`` does inside the tutorial.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

import numpy as np


def _cross(o, a, b) -> float:
    return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])


def convex_hull(points: np.ndarray) -> np.ndarray:
    """Andrew's monotone chain. Returns hull vertices in order, without repeats.

    Collinear points on an edge are dropped (``<= 0`` below), so the result is
    the minimal vertex set. Fewer than 3 distinct points come back unchanged.
    """
    pts = np.unique(np.asarray(points, dtype=np.float64), axis=0)  # sorted by x, then y
    if len(pts) < 3:
        return pts
    p = [tuple(row) for row in pts]

    lower: list[tuple[float, float]] = []
    for q in p:
        while len(lower) >= 2 and _cross(lower[-2], lower[-1], q) <= 0:
            lower.pop()
        lower.append(q)
    upper: list[tuple[float, float]] = []
    for q in reversed(p):
        while len(upper) >= 2 and _cross(upper[-2], upper[-1], q) <= 0:
            upper.pop()
        upper.append(q)
    hull = lower[:-1] + upper[:-1]
    return np.array(hull, dtype=np.float64)


@dataclass(frozen=True)
class Rect:
    """A rotated rectangle.

    ``angle`` is the direction of the ``width`` side, in degrees, measured
    counter-clockwise from the +x axis *as seen on screen* (image y points down,
    so this flips the sign of the raw atan2). It is normalised to (-45, 45], so
    ``width`` is whichever side lies closer to horizontal. That is not always
    the longer side.
    """

    center: tuple[float, float]
    width: float
    height: float
    angle: float

    @property
    def area(self) -> float:
        return self.width * self.height

    def corners(self) -> np.ndarray:
        """The 4 corners in image coordinates (x right, y down)."""
        a = math.radians(self.angle)
        u = np.array([math.cos(a), -math.sin(a)])    # along width, on screen
        v = np.array([math.sin(a), math.cos(a)])     # along height
        c = np.array(self.center)
        hw, hh = self.width / 2, self.height / 2
        return np.array([c - hw * u - hh * v, c + hw * u - hh * v,
                         c + hw * u + hh * v, c - hw * u + hh * v])


def _normalise(angle: float, w: float, h: float) -> tuple[float, float, float]:
    """Fold an edge direction into (-45, 45], swapping sides as it turns 90°."""
    angle = math.fmod(angle, 180.0)
    if angle <= -90:
        angle += 180
    elif angle > 90:
        angle -= 180
    # angle now in (-90, 90]; a rectangle is unchanged by a 90° turn if w, h swap
    if angle > 45:
        angle -= 90
        w, h = h, w
    elif angle <= -45:
        angle += 90
        w, h = h, w
    return angle, w, h


def min_area_rect(points: np.ndarray) -> Rect:
    """The smallest-area rectangle (any orientation) that contains ``points``.

    It relies on Freeman & Shapira's (1975) theorem: some side of the optimal
    rectangle is collinear with an edge of the convex hull. So we try each hull
    edge as a side, project every hull vertex onto that edge's direction and
    its normal, and keep the smallest box. That is O(h²) work for h hull
    vertices, vectorised with numpy. Rotating calipers reach O(h), but h is a
    few hundred here and this version is easier to check.
    """
    hull = convex_hull(points)
    if len(hull) == 0:
        raise ValueError("no points")
    if len(hull) == 1:
        x, y = hull[0]
        return Rect((x, y), 0.0, 0.0, 0.0)
    if len(hull) == 2:
        (x0, y0), (x1, y1) = hull
        ang = math.degrees(math.atan2(-(y1 - y0), x1 - x0))
        ang, w, h = _normalise(ang, math.hypot(x1 - x0, y1 - y0), 0.0)
        return Rect(((x0 + x1) / 2, (y0 + y1) / 2), w, h, ang)

    edges = np.roll(hull, -1, axis=0) - hull
    lengths = np.hypot(edges[:, 0], edges[:, 1])
    keep = lengths > 0
    u = edges[keep] / lengths[keep, None]          # (E, 2) unit edge directions
    n = np.column_stack([-u[:, 1], u[:, 0]])       # (E, 2) unit normals
    pu = hull @ u.T                                # (H, E) projections
    pn = hull @ n.T
    umin, umax = pu.min(axis=0), pu.max(axis=0)
    nmin, nmax = pn.min(axis=0), pn.max(axis=0)
    areas = (umax - umin) * (nmax - nmin)
    i = int(areas.argmin())

    cu, cn = (umin[i] + umax[i]) / 2, (nmin[i] + nmax[i]) / 2
    center = cu * u[i] + cn * n[i]
    w, h = umax[i] - umin[i], nmax[i] - nmin[i]
    # Image y points down, so negate dy to get the on-screen (CCW-positive) angle.
    ang = math.degrees(math.atan2(-u[i, 1], u[i, 0]))
    ang, w, h = _normalise(ang, w, h)
    return Rect((float(center[0]), float(center[1])), float(w), float(h), ang)
