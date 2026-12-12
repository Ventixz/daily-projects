"""k-means clustering: Lloyd's algorithm with k-means++ seeding and restarts."""

from __future__ import annotations

import random
from dataclasses import dataclass

from .linalg import Vector, check_points, mean, sq_dist


@dataclass
class KMeansResult:
    labels: list[int]
    centers: list[Vector]
    inertia: float  # sum of squared distances from each point to its center
    n_iter: int


def kmeans_plus_plus(points: list[Vector], k: int, rng: random.Random) -> list[Vector]:
    """Pick k starting centers, each new one drawn with probability proportional
    to its squared distance from the nearest center chosen so far (Arthur &
    Vassilvitskii, 2007). Spread-out seeds make bad local minima much rarer."""
    centers = [list(rng.choice(points))]
    nearest = [sq_dist(p, centers[0]) for p in points]
    while len(centers) < k:
        total = sum(nearest)
        if total == 0.0:
            # Fewer distinct points than k: every point already sits on a center.
            raise ValueError(f"cannot pick {k} distinct centers from this data")
        target = rng.random() * total
        acc = 0.0
        choice = len(points) - 1
        for i, w in enumerate(nearest):
            acc += w
            if acc > target:
                choice = i
                break
        # A point already on a center has weight 0 and can never be chosen.
        while nearest[choice] == 0.0:
            choice -= 1
        c = list(points[choice])
        centers.append(c)
        nearest = [min(n, sq_dist(p, c)) for n, p in zip(nearest, points)]
    return centers


def _assign(points: list[Vector], centers: list[Vector]) -> tuple[list[int], list[float]]:
    labels, dists = [], []
    for p in points:
        best, best_d = 0, sq_dist(p, centers[0])
        for j in range(1, len(centers)):
            d = sq_dist(p, centers[j])
            if d < best_d:
                best, best_d = j, d
        labels.append(best)
        dists.append(best_d)
    return labels, dists


def _lloyd(points: list[Vector], centers: list[Vector], max_iter: int, tol: float) -> KMeansResult:
    k = len(centers)
    labels, dists = _assign(points, centers)
    for it in range(1, max_iter + 1):
        new_centers = []
        for j in range(k):
            members = [p for p, lab in zip(points, labels) if lab == j]
            if members:
                new_centers.append(mean(members))
            else:
                # Empty cluster: move it onto the point that is currently worst
                # served, and take that point away from its old cluster.
                far = max(range(len(points)), key=lambda i: dists[i])
                new_centers.append(list(points[far]))
                dists[far] = 0.0
        shift = sum(sq_dist(a, b) for a, b in zip(centers, new_centers))
        centers = new_centers
        labels, dists = _assign(points, centers)
        if shift <= tol:
            break
    return KMeansResult(labels, centers, sum(dists), it)


def kmeans(
    points: list[Vector],
    k: int,
    *,
    n_init: int = 10,
    max_iter: int = 300,
    tol: float = 1e-10,
    seed: int | None = 0,
    init: list[Vector] | None = None,
) -> KMeansResult:
    """Cluster ``points`` into ``k`` groups, keeping the best of ``n_init`` runs.

    Lloyd's algorithm only ever lowers the inertia, so it always stops, but
    only at a *local* minimum; restarting from different seeds and keeping the
    lowest inertia is the cheap fix. Pass ``init`` to use fixed starting
    centers (one run, no restarts).
    """
    d = check_points(points)
    if not 1 <= k <= len(points):
        raise ValueError(f"k must be between 1 and {len(points)}, got {k}")
    if init is not None:
        if len(init) != k or any(len(c) != d for c in init):
            raise ValueError("init must be k centers with the data's dimension")
        return _lloyd(points, [list(c) for c in init], max_iter, tol)
    if n_init < 1:
        raise ValueError("n_init must be at least 1")
    rng = random.Random(seed)
    best = None
    for _ in range(n_init):
        result = _lloyd(points, kmeans_plus_plus(points, k, rng), max_iter, tol)
        if best is None or result.inertia < best.inertia:
            best = result
    return best
