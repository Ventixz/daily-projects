"""Agglomerative (bottom-up) hierarchical clustering.

Start with every point in its own cluster and repeatedly merge the closest
pair. "Closest" depends on the linkage, and all four common linkages can be
updated from the old distances alone with the Lance-Williams formula, so the
point coordinates are only needed once, to build the first distance matrix.

The output is a SciPy-style linkage matrix: one row ``[a, b, height, size]``
per merge, where ids below n are original points and id ``n + i`` is the
cluster formed by row i.
"""

from __future__ import annotations

import math

from .linalg import Vector, check_points, pairwise_distances

LINKAGES = ("single", "complete", "average", "ward")


def _lance_williams(method: str, d_ki: float, d_kj: float, d_ij: float, n_i: int, n_j: int, n_k: int) -> float:
    """Distance from cluster k to the merge of clusters i and j."""
    if method == "single":
        return min(d_ki, d_kj)
    if method == "complete":
        return max(d_ki, d_kj)
    if method == "average":
        return (n_i * d_ki + n_j * d_kj) / (n_i + n_j)
    # Ward works on squared distances; the caller stores them squared.
    total = n_i + n_j + n_k
    return ((n_i + n_k) * d_ki + (n_j + n_k) * d_kj - n_k * d_ij) / total


def linkage(points: list[Vector], method: str = "ward") -> list[list[float]]:
    """Build the full merge tree. O(n^3) time, O(n^2) memory: fine for a few thousand points."""
    if method not in LINKAGES:
        raise ValueError(f"method must be one of {LINKAGES}, got {method!r}")
    check_points(points)
    n = len(points)
    base = pairwise_distances(points)
    if method == "ward":
        # Lance-Williams for Ward holds for squared Euclidean distance;
        # heights are reported as sqrt so they match SciPy's convention.
        base = [[x * x for x in row] for row in base]
    # Active clusters by slot index; slot i starts as point i.
    dist = {i: {j: base[i][j] for j in range(n) if j != i} for i in range(n)}
    size = {i: 1 for i in range(n)}
    ident = {i: i for i in range(n)}  # slot -> cluster id used in the output
    rows: list[list[float]] = []
    for step in range(n - 1):
        # Closest active pair; ties go to the lowest (i, j) so results are deterministic.
        best_i = best_j = -1
        best_d = math.inf
        for i in sorted(dist):
            for j, d in dist[i].items():
                if j > i and d < best_d:
                    best_i, best_j, best_d = i, j, d
        i, j = best_i, best_j
        n_i, n_j = size[i], size[j]
        a, b = sorted((ident[i], ident[j]))
        height = math.sqrt(best_d) if method == "ward" else best_d
        rows.append([float(a), float(b), height, float(n_i + n_j)])
        # Merge j into slot i.
        for k in list(dist):
            if k in (i, j):
                continue
            new = _lance_williams(method, dist[k][i], dist[k][j], best_d, n_i, n_j, size[k])
            dist[k][i] = dist[i][k] = new
            del dist[k][j]
        del dist[j]
        del dist[i][j]
        size[i] = n_i + n_j
        del size[j]
        ident[i] = n + step
        del ident[j]
    return rows


def cut_tree(rows: list[list[float]], n: int, k: int) -> list[int]:
    """Labels from stopping after n - k merges, numbered 0..k-1 by first appearance."""
    if not 1 <= k <= n:
        raise ValueError(f"k must be between 1 and {n}, got {k}")
    parent = list(range(2 * n - 1))

    def find(x: int) -> int:
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    for step, (a, b, _h, _s) in enumerate(rows[: n - k]):
        parent[int(a)] = n + step
        parent[int(b)] = n + step
    roots: dict[int, int] = {}
    return [roots.setdefault(find(i), len(roots)) for i in range(n)]


def agglomerative(points: list[Vector], k: int, method: str = "ward") -> list[int]:
    return cut_tree(linkage(points, method), len(points), k)
