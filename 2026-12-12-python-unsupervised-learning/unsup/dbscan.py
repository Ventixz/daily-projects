"""DBSCAN: density-based clustering that finds the number of clusters itself.

A *core* point has at least ``min_samples`` points (itself included) within
``eps``. Clusters are the connected groups of core points plus any non-core
points within reach of one (*border* points). Everything else is noise,
labelled -1.
"""

from __future__ import annotations

from collections import deque

from .linalg import Vector, check_points, sq_dist

NOISE = -1


def region_query(points: list[Vector], i: int, eps2: float) -> list[int]:
    p = points[i]
    return [j for j, q in enumerate(points) if sq_dist(p, q) <= eps2]


def dbscan(points: list[Vector], eps: float, min_samples: int = 5) -> tuple[list[int], list[bool]]:
    """Return ``(labels, is_core)``. Clusters are numbered in order of discovery."""
    check_points(points)
    if eps <= 0:
        raise ValueError("eps must be positive")
    if min_samples < 1:
        raise ValueError("min_samples must be at least 1")
    n = len(points)
    eps2 = eps * eps
    neighbours = [region_query(points, i, eps2) for i in range(n)]
    is_core = [len(nb) >= min_samples for nb in neighbours]
    labels = [NOISE] * n
    cluster = 0
    for start in range(n):
        if labels[start] != NOISE or not is_core[start]:
            continue
        # Breadth-first flood fill outwards from this core point. Only core
        # points spread the cluster; border points join it but stop there.
        labels[start] = cluster
        queue = deque([start])
        while queue:
            i = queue.popleft()
            for j in neighbours[i]:
                if labels[j] == NOISE:
                    labels[j] = cluster
                    if is_core[j]:
                        queue.append(j)
        cluster += 1
    return labels, is_core
