"""Principal component analysis: the orthogonal directions of greatest variance."""

from __future__ import annotations

from dataclasses import dataclass

from .linalg import Matrix, Vector, check_points, covariance, jacobi_eigh, mean


@dataclass
class PCA:
    mean: Vector
    components: Matrix  # rows are unit vectors, highest variance first
    explained_variance: Vector  # sample variance (n - 1) along each component
    explained_variance_ratio: Vector

    def transform(self, points: list[Vector]) -> list[Vector]:
        return [
            [sum((p[j] - self.mean[j]) * comp[j] for j in range(len(p))) for comp in self.components]
            for p in points
        ]

    def inverse_transform(self, scores: list[Vector]) -> list[Vector]:
        d = len(self.mean)
        return [
            [self.mean[j] + sum(s[c] * self.components[c][j] for c in range(len(s))) for j in range(d)]
            for s in scores
        ]


def fit_pca(points: list[Vector], n_components: int | None = None) -> PCA:
    d = check_points(points)
    n = len(points)
    if n < 2:
        raise ValueError("PCA needs at least two points")
    if n_components is None:
        n_components = d
    if not 1 <= n_components <= d:
        raise ValueError(f"n_components must be between 1 and {d}")
    center = mean(points)
    cov = covariance(points, center)
    scale = n / (n - 1)
    values, vectors = jacobi_eigh([[x * scale for x in row] for row in cov])
    values = [max(v, 0.0) for v in values]  # round-off can make zeros slightly negative
    total = sum(values) or 1.0
    # Eigenvectors are only defined up to sign. Fix it so the entry with the
    # largest magnitude is positive, which makes the output reproducible.
    fixed = []
    for vec in vectors[:n_components]:
        big = max(range(d), key=lambda j: abs(vec[j]))
        fixed.append([-x for x in vec] if vec[big] < 0 else vec)
    return PCA(center, fixed, values[:n_components], [v / total for v in values[:n_components]])
