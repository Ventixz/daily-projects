"""Scoring a clustering, with and without the true labels."""

from __future__ import annotations

from collections import Counter

from .linalg import Vector, Matrix, pairwise_distances


def _comb2(x: int) -> int:
    return x * (x - 1) // 2


def adjusted_rand_index(truth: list, pred: list) -> float:
    """Agreement between two labelings, counting pairs of points that are put
    together or apart in both. Corrected for chance: 1.0 is identical (up to
    renaming the clusters), about 0.0 is no better than random."""
    if len(truth) != len(pred):
        raise ValueError("labelings differ in length")
    n = len(truth)
    pairs = Counter(zip(truth, pred))
    sum_cells = sum(_comb2(c) for c in pairs.values())
    sum_rows = sum(_comb2(c) for c in Counter(truth).values())
    sum_cols = sum(_comb2(c) for c in Counter(pred).values())
    total = _comb2(n)
    if total == 0:
        return 1.0
    expected = sum_rows * sum_cols / total
    best = (sum_rows + sum_cols) / 2
    if best == expected:
        # Both labelings are all-one-cluster or all-singletons: nothing to correct for.
        return 1.0
    return (sum_cells - expected) / (best - expected)


def silhouette_samples(points: list[Vector], labels: list[int], distances: Matrix | None = None) -> list[float]:
    """For each point: (b - a) / max(a, b), where a is its mean distance to
    the rest of its own cluster and b the mean distance to the nearest other
    cluster. Near 1 is well placed; negative means it sits closer to another
    cluster. Noise (label -1) is treated as a cluster like any other here; drop
    it first if that is not wanted."""
    clusters = sorted(set(labels))
    if not 2 <= len(clusters) <= len(points) - 1:
        raise ValueError("silhouette needs between 2 and n-1 clusters")
    if distances is None:
        distances = pairwise_distances(points)
    size = Counter(labels)
    out = []
    for i, li in enumerate(labels):
        if size[li] == 1:
            out.append(0.0)  # convention: a singleton's silhouette is 0
            continue
        sums = dict.fromkeys(clusters, 0.0)
        for j, lj in enumerate(labels):
            if j != i:
                sums[lj] += distances[i][j]
        a = sums[li] / (size[li] - 1)
        b = min(sums[c] / size[c] for c in clusters if c != li)
        out.append((b - a) / max(a, b) if max(a, b) > 0 else 0.0)
    return out


def silhouette_score(points: list[Vector], labels: list[int], distances: Matrix | None = None) -> float:
    s = silhouette_samples(points, labels, distances)
    return sum(s) / len(s)


def contingency(truth: list, pred: list) -> tuple[list, list, list[list[int]]]:
    """Cross-tabulate two labelings: rows are true classes, columns predicted clusters."""
    rows, cols = sorted(set(truth), key=str), sorted(set(pred))
    counts = Counter(zip(truth, pred))
    return rows, cols, [[counts[(r, c)] for c in cols] for r in rows]
