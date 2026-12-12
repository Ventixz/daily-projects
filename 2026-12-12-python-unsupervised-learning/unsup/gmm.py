"""Gaussian mixture model fitted by expectation-maximisation (EM).

k-means gives every point to exactly one round cluster. A mixture of
Gaussians instead says each point was drawn from one of k bell curves, each
with its own mean, full covariance (so clusters can be stretched and tilted)
and mixing weight, and gives every point a *probability* of belonging to each.

EM alternates two steps that each can only raise the likelihood:
  E: with the parameters fixed, compute each point's responsibilities.
  M: with responsibilities fixed, re-estimate weights, means and covariances.
"""

from __future__ import annotations

import math
import random
from dataclasses import dataclass

from .kmeans import kmeans
from .linalg import Matrix, Vector, check_points, cholesky, covariance, forward_solve, logsumexp

LOG_2PI = math.log(2.0 * math.pi)


@dataclass
class GMMResult:
    weights: Vector
    means: list[Vector]
    covariances: list[Matrix]
    labels: list[int]
    responsibilities: list[Vector]
    log_likelihood: float  # total over all points
    n_iter: int
    converged: bool

    def n_parameters(self) -> int:
        k, d = len(self.means), len(self.means[0])
        return (k - 1) + k * d + k * d * (d + 1) // 2

    def bic(self, n: int) -> float:
        """Bayesian information criterion: lower is better. Penalises extra
        parameters, so it can be used to choose k."""
        return -2.0 * self.log_likelihood + self.n_parameters() * math.log(n)


def log_gaussian(x: Vector, mu: Vector, chol: Matrix) -> float:
    """log N(x | mu, L L^T), via the Cholesky factor so no inverse is formed."""
    d = len(x)
    z = forward_solve(chol, [x[j] - mu[j] for j in range(d)])
    log_det = 2.0 * sum(math.log(chol[j][j]) for j in range(d))
    return -0.5 * (d * LOG_2PI + log_det + sum(v * v for v in z))


def _e_step(points, weights, means, chols):
    """Return (responsibilities, total log-likelihood)."""
    log_w = [math.log(w) for w in weights]
    resp, total = [], 0.0
    for x in points:
        logs = [log_w[c] + log_gaussian(x, means[c], chols[c]) for c in range(len(means))]
        norm = logsumexp(logs)
        total += norm
        resp.append([math.exp(v - norm) for v in logs])
    return resp, total


def _m_step(points, resp, reg_covar):
    n, d, k = len(points), len(points[0]), len(resp[0])
    weights, means, covs = [], [], []
    for c in range(k):
        r = [row[c] for row in resp]
        nk = sum(r)
        if nk < 1e-12:
            raise ArithmeticError("a mixture component lost all its points; try another seed or smaller k")
        mu = [sum(ri * p[j] for ri, p in zip(r, points)) / nk for j in range(d)]
        cov = covariance(points, mu, r)
        # A small ridge keeps a component from collapsing onto a single point,
        # where the likelihood would go to infinity.
        for j in range(d):
            cov[j][j] += reg_covar
        weights.append(nk / n)
        means.append(mu)
        covs.append(cov)
    return weights, means, covs


def gmm(
    points: list[Vector],
    k: int,
    *,
    max_iter: int = 200,
    tol: float = 1e-6,
    reg_covar: float = 1e-6,
    seed: int | None = 0,
    n_init: int = 1,
) -> GMMResult:
    """Fit a k-component full-covariance mixture. Starts from a k-means
    clustering (hard responsibilities), which is what scikit-learn does too.
    ``tol`` is on the change in *mean* per-point log-likelihood."""
    check_points(points)
    n = len(points)
    if not 1 <= k <= n:
        raise ValueError(f"k must be between 1 and {n}, got {k}")
    rng = random.Random(seed)
    best = None
    for _ in range(n_init):
        start = kmeans(points, k, n_init=1, seed=rng.randrange(2**31))
        resp = [[1.0 if c == lab else 0.0 for c in range(k)] for lab in start.labels]
        weights, means, covs = _m_step(points, resp, reg_covar)
        prev = -math.inf
        converged = False
        for it in range(1, max_iter + 1):
            chols = [cholesky(c) for c in covs]
            resp, ll = _e_step(points, weights, means, chols)
            if abs(ll / n - prev / n) <= tol:
                converged = True
                break
            prev = ll
            weights, means, covs = _m_step(points, resp, reg_covar)
        labels = [max(range(k), key=row.__getitem__) for row in resp]
        result = GMMResult(weights, means, covs, labels, resp, ll, it, converged)
        if best is None or result.log_likelihood > best.log_likelihood:
            best = result
    return best


def predict_proba(model: GMMResult, points: list[Vector]) -> list[Vector]:
    chols = [cholesky(c) for c in model.covariances]
    resp, _ = _e_step(points, model.weights, model.means, chols)
    return resp
