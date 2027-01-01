"""Works out where each camera pointed and how far it was zoomed in.

All photos are taken from one spot, so a camera is a rotation R and a focal length f:

    point in the photo = f * (x / z, y / z),   (x, y, z) = R @ direction in the world

Points are measured from the photo's centre. x is right, y is down, z is forward.
"""

from dataclasses import dataclass

import numpy as np


@dataclass
class Camera:
    f: float
    R: np.ndarray


@dataclass
class Link:
    """Two photos that overlap: a[k] in photo i shows the same thing as b[k] in photo j."""
    i: int
    j: int
    H: np.ndarray
    a: np.ndarray
    b: np.ndarray


def rotation(vector):
    """Turn around `vector` by its length in radians (Rodrigues' formula)."""
    angle = np.linalg.norm(vector)
    if angle < 1e-12:
        return np.eye(3)
    k = cross(vector / angle)
    return np.eye(3) + np.sin(angle) * k + (1 - np.cos(angle)) * k @ k


def cross(v):
    """Matrix with cross(v) @ w == np.cross(v, w). Works on stacks of vectors."""
    v = np.asarray(v, float)
    out = np.zeros(v.shape[:-1] + (3, 3))
    out[..., 0, 1], out[..., 0, 2], out[..., 1, 2] = -v[..., 2], v[..., 1], -v[..., 0]
    out[..., 1, 0], out[..., 2, 0], out[..., 2, 1] = v[..., 2], -v[..., 1], v[..., 0]
    return out


def nearest_rotation(m):
    u, _, vt = np.linalg.svd(m)
    return u @ np.diag([1, 1, np.linalg.det(u @ vt)]) @ vt


def unzoom(h, f):
    """K^-1 H K: a pure rotation if the cameras only turned and f is right."""
    k = np.array([f, f, 1.0])
    m = h * k[None, :] / k[:, None]
    return m / np.cbrt(np.linalg.det(m))


def guess_focal(links, size):
    """Tries focal lengths and keeps the one that makes the matrices look most like rotations."""
    candidates = size * np.geomspace(0.3, 12, 300)

    def cost(f):
        each = [np.linalg.norm(m.T @ m - np.eye(3)) for m in (unzoom(l.H, f) for l in links)]
        return np.median(each)
    return candidates[np.argmin([cost(f) for f in candidates])]


def groups(count, links):
    """Sets of photos that are connected to each other, the largest first."""
    label = list(range(count))
    for link in links:
        old, new = label[link.j], label[link.i]
        label = [new if x == old else x for x in label]
    found = [[i for i in range(count) if label[i] == x] for x in dict.fromkeys(label)]
    return sorted(found, key=len, reverse=True)


def first_guess(count, links, f):
    """Starts at the best-connected photo and always follows the strongest link to a new one."""
    strength = np.zeros(count)
    for link in links:
        strength[[link.i, link.j]] += len(link.a)
    start = int(strength.argmax())
    cameras = {start: Camera(f, np.eye(3))}
    while len(cameras) < count:
        link = max((l for l in links if (l.i in cameras) != (l.j in cameras)), key=lambda l: len(l.a))
        turn = nearest_rotation(unzoom(link.H, f))
        if link.i in cameras:
            cameras[link.j] = Camera(f, turn @ cameras[link.i].R)
        else:
            cameras[link.i] = Camera(f, turn.T @ cameras[link.j].R)
    return [cameras[i] for i in range(count)]


def predict(to, source, points):
    """Where points of photo `source` should appear in photo `to`, with the derivatives.

    Returns (positions, d/d(to), d/d(source)); each camera has 4 numbers: a small turn (3) and log f.
    """
    d = np.concatenate([points / source.f, np.ones((len(points), 1))], axis=1)
    turn = to.R @ source.R.T
    p = d @ turn.T
    z = np.maximum(p[:, 2], 1e-3)
    flat = p[:, :2] / z[:, None] * to.f
    dflat = np.zeros((len(p), 2, 3))
    dflat[:, 0, 0] = dflat[:, 1, 1] = to.f / z
    dflat[:, :, 2] = -flat / z[:, None]
    d_to = np.concatenate([dflat @ -cross(p), flat[:, :, None]], axis=2)
    zoom = np.concatenate([-d[:, :2], np.zeros((len(d), 1))], axis=1) @ turn.T
    d_source = np.concatenate([dflat @ turn @ cross(d), dflat @ zoom[:, :, None]], axis=2)
    return flat, d_to, d_source


WORST_MISS = 6.0     # pixels at the matching size; a link that is further off is wrong
SUSPECTS = 8
ZOOM_WEIGHT = 10.0   # a zoom 10% away from the others costs as much as a match that is 1 pixel off


def _equations(cameras, links, huber):
    n = 4 * len(cameras)
    jtj, jtr, cost = np.zeros((n, n)), np.zeros(n), 0.0
    for link in links:
        for to, source, seen, points in ((link.i, link.j, link.a, link.b), (link.j, link.i, link.b, link.a)):
            flat, d_to, d_source = predict(cameras[to], cameras[source], points)
            miss = flat - seen
            size = np.linalg.norm(miss, axis=1)
            # far-off matches pull with constant force, not ever harder
            weight = np.where(size <= huber, 1, huber / np.maximum(size, 1e-12))
            cost += np.where(size <= huber, size ** 2, 2 * huber * size - huber ** 2).sum()
            j = np.concatenate([d_to, d_source], axis=2).reshape(-1, 8)
            jw = j * np.repeat(weight, 2)[:, None]
            at = np.r_[4 * to:4 * to + 4, 4 * source:4 * source + 4]
            jtj[np.ix_(at, at)] += jw.T @ j
            jtr[at] += jw.T @ miss.ravel()
    zoom = np.log([c.f for c in cameras])
    away = zoom - zoom.mean()
    at = np.arange(3, n, 4)
    jtj[np.ix_(at, at)] += ZOOM_WEIGHT ** 2 * (np.eye(len(at)) - 1 / len(at))
    jtr[at] += ZOOM_WEIGHT ** 2 * away
    return jtj, jtr, cost + ZOOM_WEIGHT ** 2 * (away ** 2).sum()


def adjust(cameras, links, huber=2.0, steps=100):
    """Bundle adjustment: moves all cameras together until the matches fit best (Levenberg-Marquardt)."""
    damping = 1e-3
    jtj, jtr, cost = _equations(cameras, links, huber)
    for _ in range(steps):
        # turning all cameras together changes nothing, so jtj alone can't be solved; the damping fixes that
        step = -np.linalg.solve(jtj + damping * np.diag(np.diag(jtj) + 1e-6), jtr).reshape(-1, 4)
        step[:, 3] = np.clip(step[:, 3], -0.5, 0.5)
        moved = [Camera(c.f * np.exp(s[3]), nearest_rotation(rotation(s[:3]) @ c.R)) for c, s in zip(cameras, step)]
        new = _equations(moved, links, huber)
        if new[2] < cost:
            finished = cost - new[2] < 1e-7 * cost
            cameras, (jtj, jtr, cost) = moved, new
            damping = max(damping / 10, 1e-9)
            if finished:
                break
        else:
            damping *= 10
            if damping > 1e8:
                break
    return cameras


def solve(count, links, size):
    """Cameras for one connected group of photos. `size` is the length of a photo's longer side.

    Returns (cameras, links that were used). Two photos that only look alike (repeated windows, the same
    kind of rock) can pass every test for a pair, but such a link contradicts the others.
    """
    def attempt(chosen):
        cameras = adjust(first_guess(count, chosen, guess_focal(chosen, size)), chosen)
        return cameras, [np.median(misses(cameras, [l])) for l in chosen]

    cameras, off = attempt(links)
    while max(off) > WORST_MISS:
        # the false link pulls right ones off too, so leave out each suspect in turn and see what helps most
        suspects = [k for k in np.argsort(off)[::-1][:SUSPECTS] if off[k] > WORST_MISS]
        without = [[l for l in links if l is not links[k]] for k in suspects]
        options = [(rest, *attempt(rest)) for rest in without if len(groups(count, rest)) == 1]
        if not options:     # every bad link is the only connection to some photo
            break
        links, cameras, off = min(options, key=lambda option: sum(option[2]))
    return cameras, links


def misses(cameras, links):
    """Distance in pixels between each match and where the cameras say it should be."""
    return np.concatenate([np.linalg.norm(predict(cameras[l.i], cameras[l.j], l.b)[0] - l.a, axis=1) for l in links])


def straighten(cameras):
    """Turns the whole world so that the horizon is level and the photos are centred.

    People tilt a camera up or down but seldom sideways, so every camera's "right" lies in the
    horizontal plane. The direction that is square to all of them is down.
    """
    right = np.array([c.R[0] for c in cameras])
    down = np.array([c.R[1] for c in cameras])
    values, vectors = np.linalg.eigh(right.T @ right)
    if values[1] > 1e-3 * len(cameras):
        y = vectors[:, 0]
    else:   # all facing the same way, for example one photo above the other
        across = vectors[:, 2]
        y = down.sum(axis=0)
        y = y - across * (y @ across)
    y = y / np.linalg.norm(y)
    if y @ down.sum(axis=0) < 0:
        y = -y
    z = np.sum([c.R[2] for c in cameras], axis=0)
    z = z - y * (z @ y)
    if np.linalg.norm(z) < 1e-6:     # a full circle, or looking straight up: there is no middle
        z = np.cross(right[0], y)
    z = z / np.linalg.norm(z)
    world = np.stack([np.cross(y, z), y, z])
    return [Camera(c.f, c.R @ world.T) for c in cameras]
