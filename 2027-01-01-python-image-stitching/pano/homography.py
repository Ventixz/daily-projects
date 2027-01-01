"""The 3x3 matrix that carries one photo's points onto another's, found among many wrong matches."""

import numpy as np


def apply(h, points):
    """Carries points across. Points that land behind the camera become infinitely far away."""
    p = points @ h[..., :, :2].swapaxes(-1, -2) + h[..., None, :, 2]
    w = p[..., 2:]
    return np.where(w > 1e-9, p[..., :2] / np.where(w > 1e-9, w, 1), np.inf)


def fit(a, b):
    """Least-squares matrix for four or more pairs."""
    def normalise(p):
        centre = p.mean(axis=0)
        scale = np.sqrt(2) / (np.linalg.norm(p - centre, axis=1).mean() + 1e-12)
        return np.array([[scale, 0, -scale * centre[0]], [0, scale, -scale * centre[1]], [0, 0, 1]])

    ta, tb = normalise(a), normalise(b)
    x, y = apply(ta, a).T
    u, v = apply(tb, b).T
    o, z = np.ones_like(x), np.zeros_like(x)
    rows = np.concatenate([np.stack([x, y, o, z, z, z, -u * x, -u * y, -u], axis=1),
                           np.stack([z, z, z, x, y, o, -v * x, -v * y, -v], axis=1)])
    h = np.linalg.inv(tb) @ np.linalg.svd(rows)[2][-1].reshape(3, 3) @ ta
    return orient(h, a)


def orient(h, points):
    """h and -h are the same mapping. Picks the sign that puts the points in front of the camera."""
    w = points @ h[2, :2] + h[2, 2]
    return h if np.median(w) > 0 else -h


def fit_fours(a, b):
    """One matrix for each group of four pairs. a and b are (groups, 4, 2)."""
    x, y, u, v = a[..., 0], a[..., 1], b[..., 0], b[..., 1]
    o, z = np.ones_like(x), np.zeros_like(x)
    rows = np.concatenate([np.stack([x, y, o, z, z, z, -u * x, -u * y], axis=-1),
                           np.stack([z, z, z, x, y, o, -v * x, -v * y], axis=-1)], axis=1)
    values = np.linalg.solve(rows, np.concatenate([u, v], axis=1)[..., None])[..., 0]
    return np.concatenate([values, np.ones((len(a), 1))], axis=1).reshape(-1, 3, 3)


def _areas(p):
    """Signed areas of the four triangles in each group of four points."""
    def area(i, j, k):
        d, e = p[:, j] - p[:, i], p[:, k] - p[:, i]
        return d[:, 0] * e[:, 1] - d[:, 1] * e[:, 0]
    return np.stack([area(0, 1, 2), area(0, 1, 3), area(0, 2, 3), area(1, 2, 3)], axis=1)


def plausible_fours(a, b, smallest):
    """Groups worth trying: no three points in a line, and the same way round in both photos.

    A camera can't see a scene mirrored, so a triangle that flips over contains a wrong match.
    """
    ta, tb = _areas(a), _areas(b)
    return (np.abs(ta) > smallest).all(axis=1) & (np.abs(tb) > smallest).all(axis=1) & (ta * tb > 0).all(axis=1)


def errors(h, a, b):
    """Distance in pixels, measured in both photos; the larger one counts."""
    back = np.linalg.inv(h)
    with np.errstate(invalid="ignore"):
        return np.maximum(np.linalg.norm(apply(h, a) - b, axis=-1), np.linalg.norm(apply(back, b) - a, axis=-1))


def ransac(a, b, tolerance=3.0, tries=4000, batch=250, seed=0):
    """Returns (matrix, which pairs agree with it), or (None, nobody)."""
    nobody = np.zeros(len(a), bool)
    if len(a) < 4:
        return None, nobody
    rng = np.random.default_rng(seed)
    best, best_count, done = None, 3, 0
    while done < tries:
        done += batch
        picks = rng.random((batch, len(a))).argpartition(3, axis=1)[:, :4]
        picks = picks[plausible_fours(a[picks], b[picks], smallest=50.0)]
        if len(picks):
            candidates = fit_fours(a[picks], b[picks])
            counts = (np.linalg.norm(apply(candidates, a) - b, axis=-1) < tolerance).sum(axis=1)
            if counts.max() > best_count:
                best_count = counts.max()
                best = candidates[counts.argmax()]
        # stop once it is 99.99% sure that some group had four right pairs
        chance = (best_count / len(a)) ** 4
        if best is not None and (chance >= 1 or done * -np.log1p(-chance) > 9.2):
            break
    if best is None:
        return None, nobody
    inliers = np.linalg.norm(apply(best, a) - b, axis=-1) < tolerance
    for _ in range(5):
        h = fit(a[inliers], b[inliers])
        again = errors(h, a, b) < tolerance
        if again.sum() < 4:
            return None, nobody
        if (again == inliers).all():
            break
        inliers = again
    return h / np.cbrt(np.linalg.det(h)), inliers


def believable(h, a, b, inliers, size_a, size_b):
    """Is this a real overlap, or a few matches that agree by luck?

    Brown and Lowe's test: right pairs must outnumber 8 + 0.3 x the matches inside the supposed overlap.
    """
    if h is None:
        return False
    def inside(p, size):
        return (np.abs(p) <= np.array(size) / 2).all(axis=1)
    overlap = inside(apply(h, a), size_b) & inside(apply(np.linalg.inv(h), b), size_a)
    return bool(inliers.sum() > 8 + 0.3 * (overlap | inliers).sum())
