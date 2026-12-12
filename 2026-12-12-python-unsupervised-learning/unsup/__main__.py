"""Command-line tour: ``python -m unsup [iris|moons|choose-k]``."""

from __future__ import annotations

import argparse
import sys

from . import adjusted_rand_index, agglomerative, dbscan, fit_pca, gmm, kmeans, silhouette_score
from .data import IRIS_FEATURES, load_iris, make_moons, standardize
from .linalg import pairwise_distances
from .metrics import contingency


def _table(truth, pred) -> str:
    rows, cols, counts = contingency(truth, pred)
    width = max(len(str(r)) for r in rows)
    head = " " * width + "  " + " ".join(f"{('noise' if c == -1 else c):>5}" for c in cols)
    lines = [head] + [f"{r:>{width}}  " + " ".join(f"{x:>5}" for x in row) for r, row in zip(rows, counts)]
    return "\n".join(lines)


def cmd_iris(_args) -> None:
    raw, species = load_iris()
    x = standardize(raw)
    dists = pairwise_distances(x)
    print("Iris: 150 flowers, 4 features, standardized. Species are used only for scoring.\n")

    pca = fit_pca(raw)
    print("PCA on the raw measurements")
    for i, (comp, ratio) in enumerate(zip(pca.components, pca.explained_variance_ratio), 1):
        weights = ", ".join(f"{w:+.2f}" for w in comp)
        print(f"  PC{i}: {ratio:6.1%} of variance   [{weights}]")
    print(f"  features: {', '.join(IRIS_FEATURES)}\n")

    runs = [
        ("k-means (k=3)", kmeans(x, 3).labels),
        ("ward linkage (k=3)", agglomerative(x, 3, "ward")),
        ("average linkage (k=3)", agglomerative(x, 3, "average")),
        ("single linkage (k=3)", agglomerative(x, 3, "single")),
        ("gaussian mixture (k=3)", gmm(x, 3, n_init=5).labels),
        ("dbscan (eps=0.8, min=5)", dbscan(x, 0.8, 5)[0]),
    ]
    print(f"{'method':<26} {'ARI vs species':>15} {'silhouette':>11}")
    for name, labels in runs:
        sil = silhouette_score(x, labels, dists) if 2 <= len(set(labels)) < len(x) else float("nan")
        print(f"{name:<26} {adjusted_rand_index(species, labels):>15.3f} {sil:>11.3f}")
    print("\nGaussian mixture clusters vs species:")
    print(_table(species, runs[4][1]))


def cmd_moons(_args) -> None:
    x, truth = make_moons(150, 0.06, seed=1)
    print("Two interleaved half moons (300 points). Which methods follow the shape?\n")
    runs = [
        ("k-means (k=2)", kmeans(x, 2).labels),
        ("ward linkage (k=2)", agglomerative(x, 2, "ward")),
        ("single linkage (k=2)", agglomerative(x, 2, "single")),
        ("gaussian mixture (k=2)", gmm(x, 2).labels),
        ("dbscan (eps=0.2, min=5)", dbscan(x, 0.2, 5)[0]),
    ]
    print(f"{'method':<26} {'ARI vs moons':>13}")
    for name, labels in runs:
        print(f"{name:<26} {adjusted_rand_index(truth, labels):>13.3f}")


def cmd_choose_k(_args) -> None:
    raw, _ = load_iris()
    x = standardize(raw)
    dists = pairwise_distances(x)
    print("Choosing k on iris without looking at the species\n")
    print(f"{'k':>2} {'k-means inertia':>16} {'silhouette':>11} {'GMM BIC':>10}")
    for k in range(2, 8):
        km = kmeans(x, k)
        mix = gmm(x, k, n_init=3)
        print(f"{k:>2} {km.inertia:>16.1f} {silhouette_score(x, km.labels, dists):>11.3f} {mix.bic(len(x)):>10.1f}")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="python -m unsup", description=__doc__)
    sub = parser.add_subparsers(dest="cmd", required=True)
    sub.add_parser("iris", help="cluster the iris flowers six ways and score them").set_defaults(fn=cmd_iris)
    sub.add_parser("moons", help="show which methods handle non-convex clusters").set_defaults(fn=cmd_moons)
    sub.add_parser("choose-k", help="elbow, silhouette and BIC for k = 2..7").set_defaults(fn=cmd_choose_k)
    args = parser.parse_args(argv)
    args.fn(args)
    return 0


if __name__ == "__main__":
    sys.exit(main())
