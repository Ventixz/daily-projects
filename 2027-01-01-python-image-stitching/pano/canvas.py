"""Flattens the sphere of directions around the camera into a picture."""

from dataclasses import dataclass

import numpy as np

STEEPEST = np.tan(np.radians(70))   # flat and cylinder pictures grow without limit beyond this
TURN = 2 * np.pi


def to_flat(d, kind):
    """Directions -> (u, v) on the picture, in units of one focal length."""
    x, y, z = np.moveaxis(d, -1, 0)
    with np.errstate(divide="ignore", invalid="ignore"):
        if kind == "flat":
            return np.where(z > 0, x / z, np.sign(x) * np.inf), np.where(z > 0, y / z, np.sign(y) * np.inf)
        level = np.hypot(x, z)
        return np.arctan2(x, z), (y / level if kind == "cylinder" else np.arctan2(y, level))


def to_directions(u, v, kind):
    """The way back: (u, v) -> directions."""
    if kind == "flat":
        return np.stack([u, v, np.ones_like(u)], axis=-1)
    if kind == "cylinder":
        return np.stack([np.sin(u), v, np.cos(u)], axis=-1)
    return np.stack([np.sin(u) * np.cos(v), np.sin(v), np.cos(u) * np.cos(v)], axis=-1)


def outline(camera, size, kind, count=65):
    """(u from, u to, v from, v to) of one photo. u may go past half a turn."""
    w, h = size
    x, y = np.meshgrid(np.linspace(-w / 2, w / 2, count), np.linspace(-h / 2, h / 2, count))
    d = np.stack([x.ravel() / camera.f, y.ravel() / camera.f, np.ones(x.size)], axis=1) @ camera.R
    u, v = to_flat(d, kind)
    limit = np.pi / 2 if kind == "sphere" else STEEPEST
    v0, v1 = max(v.min(), -limit), min(v.max(), limit)
    if kind == "flat":
        return max(u.min(), -limit), min(u.max(), limit), v0, v1
    for pole in (-1, 1):        # a photo that shows the point straight up or down touches every column
        p = camera.R[:, 1] * pole
        if p[2] > 0 and abs(p[0] / p[2] * camera.f) <= w / 2 and abs(p[1] / p[2] * camera.f) <= h / 2:
            return -np.pi, np.pi, *((-limit, v1) if pole < 0 else (v0, limit))
    u = np.sort(u)
    gaps = np.diff(np.r_[u, u[0] + TURN])
    k = int(gaps.argmax())      # the photo is everything except the widest gap
    u0 = u[(k + 1) % len(u)]
    return u0, u0 + TURN - gaps[k], v0, v1


@dataclass
class Canvas:
    kind: str
    scale: float     # pixels per focal length
    u0: float
    v0: float
    width: int
    height: int
    closed: bool     # a full circle: the last column touches the first

    def directions(self, columns, rows):
        u = self.u0 + (np.asarray(columns) + 0.5) / self.scale
        v = self.v0 + (np.asarray(rows) + 0.5) / self.scale
        return to_directions(*np.meshgrid(u, v), self.kind)

    def window(self, camera, size):
        """(first column, end column, first row, end row) of one photo."""
        u0, u1, v0, v1 = outline(camera, size, self.kind)
        if self.kind != "flat":
            shift = np.floor((u0 - self.u0) / TURN + 1e-9) * TURN
            u0, u1 = u0 - shift, u1 - shift
        first, end = np.floor((u0 - self.u0) * self.scale), np.ceil((u1 - self.u0) * self.scale)
        top, bottom = np.floor((v0 - self.v0) * self.scale), np.ceil((v1 - self.v0) * self.scale)
        return int(first), int(end), max(int(top), 0), min(int(bottom), self.height)


def widest_gap(spans):
    """Spans of angles around a circle -> (where the covered part starts, how wide it is)."""
    spans = sorted((a % TURN, a % TURN + (b - a)) for a, b in spans)
    reach = max(b for _, b in spans) - TURN     # a span that passes zero covers the beginning too
    best, start = 0.0, None
    for a, b in spans:
        if a - reach > best:
            best, start = a - reach, a
        reach = max(reach, b)
    return (None, TURN) if start is None else (start, TURN - best)


def spread(cameras, sizes):
    """Width and height of the whole view in radians."""
    spans = [outline(c, s, "sphere") for c, s in zip(cameras, sizes)]
    return widest_gap([s[:2] for s in spans])[1], max(s[3] for s in spans) - min(s[2] for s in spans)


def choose_kind(cameras, sizes):
    """Flat keeps straight lines straight but stretches the sides, so it is for narrow views only."""
    wide, high = spread(cameras, sizes)
    level = max(abs(np.arcsin(np.clip(c.R[2, 1], -1, 1))) for c in cameras)
    return "flat" if max(wide, high) < np.radians(85) and level < np.radians(40) else "sphere"


def make_canvas(cameras, sizes, kind, scale, step=1):
    """The smallest picture that holds all photos. A closed circle gets a width that `step` divides."""
    spans = [outline(c, s, kind) for c, s in zip(cameras, sizes)]
    v0, v1 = min(s[2] for s in spans), max(s[3] for s in spans)
    closed = False
    if kind == "flat":
        u0, wide = min(s[0] for s in spans), max(s[1] for s in spans) - min(s[0] for s in spans)
    else:
        u0, wide = widest_gap([s[:2] for s in spans])
        closed = u0 is None
        u0 = -np.pi if closed else (u0 + np.pi) % TURN - np.pi
    width = int(np.ceil(wide * scale - 1e-6))
    if closed:
        width = max(round(TURN * scale / step), 1) * step
        scale = width / TURN
    return Canvas(kind, scale, u0, v0, width, max(int(np.ceil((v1 - v0) * scale - 1e-6)), 1), closed)


def look_up(camera, size, directions):
    """Where each direction lands in a photo, from its centre. Returns (x, y, is it inside)."""
    p = directions @ camera.R.T
    z = np.maximum(p[..., 2], 1e-4)
    x, y = p[..., 0] / z * camera.f, p[..., 1] / z * camera.f
    inside = (p[..., 2] > 1e-4) & (np.abs(x) <= (size[0] - 1) / 2) & (np.abs(y) <= (size[1] - 1) / 2)
    return x, y, inside
