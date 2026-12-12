"""Datasets: Fisher's iris (bundled) and seeded synthetic shapes."""

from __future__ import annotations

import csv
import math
import random
from pathlib import Path

from .linalg import Vector

IRIS_FEATURES = ["sepal length (cm)", "sepal width (cm)", "petal length (cm)", "petal width (cm)"]


def load_iris() -> tuple[list[Vector], list[str]]:
    """150 flowers, 4 measurements each, 3 species of 50. The labels are only
    used to *score* clusterings; no algorithm here ever sees them."""
    path = Path(__file__).with_name("data") / "iris.csv"
    with path.open(newline="") as f:
        reader = csv.reader(f)
        header = next(reader)
        names = header[2:]
        points, labels = [], []
        for row in reader:
            points.append([float(x) for x in row[:4]])
            labels.append(names[int(row[4])])
    return points, labels


def standardize(points: list[Vector]) -> list[Vector]:
    """Rescale every feature to mean 0 and standard deviation 1, so no feature
    dominates distances just because of its units."""
    n, d = len(points), len(points[0])
    means = [sum(p[j] for p in points) / n for j in range(d)]
    sds = [math.sqrt(sum((p[j] - means[j]) ** 2 for p in points) / n) for j in range(d)]
    return [[(p[j] - means[j]) / (sds[j] or 1.0) for j in range(d)] for p in points]


def make_blobs(centers: list[Vector], n_per: int, spread: float, seed: int = 0) -> tuple[list[Vector], list[int]]:
    rng = random.Random(seed)
    points, labels = [], []
    for c, center in enumerate(centers):
        for _ in range(n_per):
            points.append([x + rng.gauss(0.0, spread) for x in center])
            labels.append(c)
    return points, labels


def make_moons(n_per: int, noise: float, seed: int = 0) -> tuple[list[Vector], list[int]]:
    """Two interleaved half circles: a shape k-means cannot split correctly
    because neither moon is round, but DBSCAN and single linkage can."""
    rng = random.Random(seed)
    points, labels = [], []
    for i in range(n_per):
        t = math.pi * i / (n_per - 1)
        points.append([math.cos(t) + rng.gauss(0, noise), math.sin(t) + rng.gauss(0, noise)])
        labels.append(0)
    for i in range(n_per):
        t = math.pi * i / (n_per - 1)
        points.append([1.0 - math.cos(t) + rng.gauss(0, noise), 0.5 - math.sin(t) + rng.gauss(0, noise)])
        labels.append(1)
    return points, labels
