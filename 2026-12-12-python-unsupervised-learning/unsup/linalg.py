"""Small dense linear algebra on lists of floats.

Everything here works on plain Python lists: a vector is ``list[float]`` and a
matrix is ``list[list[float]]`` (row-major). Nothing is clever, but every
routine the clustering code needs is in one place and easy to read.
"""

from __future__ import annotations

import math

Vector = list[float]
Matrix = list[list[float]]


def sq_dist(a: Vector, b: Vector) -> float:
    """Squared Euclidean distance. Cheaper than ``dist`` and enough for argmin."""
    return sum((x - y) * (x - y) for x, y in zip(a, b))


def dist(a: Vector, b: Vector) -> float:
    return math.sqrt(sq_dist(a, b))


def mean(points: list[Vector]) -> Vector:
    n = len(points)
    if n == 0:
        raise ValueError("mean of no points")
    d = len(points[0])
    return [sum(p[j] for p in points) / n for j in range(d)]


def check_points(points: list[Vector]) -> int:
    """Validate a dataset and return its dimension."""
    if not points:
        raise ValueError("need at least one point")
    d = len(points[0])
    if d == 0:
        raise ValueError("points must have at least one feature")
    for i, p in enumerate(points):
        if len(p) != d:
            raise ValueError(f"point {i} has {len(p)} features, expected {d}")
        for x in p:
            if not math.isfinite(x):
                raise ValueError(f"point {i} has a non-finite value {x!r}")
    return d


def pairwise_distances(points: list[Vector]) -> Matrix:
    n = len(points)
    out = [[0.0] * n for _ in range(n)]
    for i in range(n):
        for j in range(i + 1, n):
            out[i][j] = out[j][i] = dist(points[i], points[j])
    return out


def covariance(points: list[Vector], center: Vector | None = None, weights: Vector | None = None) -> Matrix:
    """(Weighted) covariance with the maximum-likelihood normalisation (divide by sum of weights).

    The mixture model needs exactly this estimator, so it is the one used here;
    ``pca`` rescales by n/(n-1) itself.
    """
    d = len(points[0])
    if weights is None:
        weights = [1.0] * len(points)
    total = sum(weights)
    if center is None:
        center = [sum(w * p[j] for w, p in zip(weights, points)) / total for j in range(d)]
    cov = [[0.0] * d for _ in range(d)]
    for w, p in zip(weights, points):
        if w == 0.0:
            continue
        diff = [p[j] - center[j] for j in range(d)]
        for a in range(d):
            wa = w * diff[a]
            row = cov[a]
            for b in range(a, d):
                row[b] += wa * diff[b]
    for a in range(d):
        for b in range(a, d):
            cov[a][b] /= total
            cov[b][a] = cov[a][b]
    return cov


def cholesky(m: Matrix) -> Matrix:
    """Lower-triangular L with L @ L.T == m. Raises ValueError if m is not positive definite."""
    n = len(m)
    low = [[0.0] * n for _ in range(n)]
    for i in range(n):
        for j in range(i + 1):
            s = m[i][j] - sum(low[i][k] * low[j][k] for k in range(j))
            if i == j:
                if s <= 0.0:
                    raise ValueError("matrix is not positive definite")
                low[i][i] = math.sqrt(s)
            else:
                low[i][j] = s / low[j][j]
    return low


def forward_solve(low: Matrix, b: Vector) -> Vector:
    """Solve L y = b for lower-triangular L."""
    n = len(low)
    y = [0.0] * n
    for i in range(n):
        y[i] = (b[i] - sum(low[i][k] * y[k] for k in range(i))) / low[i][i]
    return y


def jacobi_eigh(m: Matrix, tol: float = 1e-12, max_sweeps: int = 100) -> tuple[Vector, Matrix]:
    """Eigen-decomposition of a symmetric matrix by cyclic Jacobi rotations.

    Returns ``(values, vectors)`` sorted by descending eigenvalue; ``vectors[k]``
    is the unit eigenvector for ``values[k]``. Jacobi is slow (O(d^3) per sweep)
    but simple and very accurate, which is the right trade for d of a few dozen.
    """
    n = len(m)
    for i in range(n):
        for j in range(n):
            if abs(m[i][j] - m[j][i]) > 1e-9 * (1.0 + abs(m[i][j])):
                raise ValueError("matrix is not symmetric")
    a = [row[:] for row in m]
    v = [[1.0 if i == j else 0.0 for j in range(n)] for i in range(n)]
    scale = math.sqrt(sum(a[i][j] ** 2 for i in range(n) for j in range(n))) or 1.0
    for _ in range(max_sweeps):
        off = math.sqrt(sum(a[i][j] ** 2 for i in range(n) for j in range(n) if i != j))
        if off <= tol * scale:
            break
        for p in range(n - 1):
            for q in range(p + 1, n):
                apq = a[p][q]
                if apq == 0.0:
                    continue
                # Choose the rotation angle that zeroes a[p][q]; the small-root
                # formula for t avoids cancellation (Numerical Recipes 11.1).
                theta = (a[q][q] - a[p][p]) / (2.0 * apq)
                t = math.copysign(1.0, theta) / (abs(theta) + math.sqrt(theta * theta + 1.0))
                c = 1.0 / math.sqrt(t * t + 1.0)
                s = t * c
                for k in range(n):
                    akp, akq = a[k][p], a[k][q]
                    a[k][p] = c * akp - s * akq
                    a[k][q] = s * akp + c * akq
                for k in range(n):
                    apk, aqk = a[p][k], a[q][k]
                    a[p][k] = c * apk - s * aqk
                    a[q][k] = s * apk + c * aqk
                for k in range(n):
                    vkp, vkq = v[k][p], v[k][q]
                    v[k][p] = c * vkp - s * vkq
                    v[k][q] = s * vkp + c * vkq
    else:
        raise ArithmeticError("Jacobi eigen-decomposition did not converge")
    order = sorted(range(n), key=lambda k: -a[k][k])
    values = [a[k][k] for k in order]
    vectors = [[v[i][k] for i in range(n)] for k in order]
    return values, vectors


def logsumexp(xs: Vector) -> float:
    """log(sum(exp(x))) without overflow or underflow."""
    top = max(xs)
    if top == -math.inf:
        return -math.inf
    return top + math.log(sum(math.exp(x - top) for x in xs))
