"""Compare against scikit-learn and SciPy, when they are installed.

The project itself uses only the standard library; these checks are the
answer key. Run them with ``make crosscheck`` (which sets up a throwaway
virtualenv) or any Python that has scikit-learn and SciPy.
"""

import unittest

from unsup import adjusted_rand_index, dbscan, fit_pca, gmm, kmeans, linkage, silhouette_score
from unsup.data import load_iris, make_moons, standardize
from unsup.gmm import _m_step
from unsup.hierarchical import cut_tree

try:
    import numpy as np
    from scipy.cluster import hierarchy
    from sklearn import cluster, decomposition, metrics, mixture

    HAVE_SKLEARN = True
except ImportError:  # pragma: no cover
    HAVE_SKLEARN = False


@unittest.skipUnless(HAVE_SKLEARN, "scikit-learn / SciPy not installed")
class AgainstSklearn(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        raw, cls.species = load_iris()
        cls.raw = raw
        cls.x = standardize(raw)
        cls.X = np.array(cls.x)

    def test_linkage_matches_scipy(self):
        # Iris has exact duplicate rows, so ties make merge *order* ambiguous;
        # heights and the flat clusters at every k must still agree.
        for method in ("single", "complete", "average", "ward"):
            ours = linkage(self.x, method)
            theirs = hierarchy.linkage(self.X, method)
            np.testing.assert_allclose(sorted(r[2] for r in ours), sorted(theirs[:, 2]), atol=1e-9, err_msg=method)
            for k in (2, 3, 4, 6, 10):
                a = cut_tree(ours, len(self.x), k)
                b = hierarchy.fcluster(theirs, k, criterion="maxclust")
                self.assertEqual(adjusted_rand_index(list(b), a), 1.0, f"{method} k={k}")

    def test_kmeans_matches_from_same_start(self):
        for k in (2, 3, 5):
            init = [self.x[i] for i in range(0, 150, 150 // k)][:k]
            ours = kmeans(self.x, k, init=init)
            theirs = cluster.KMeans(k, init=np.array(init), n_init=1, algorithm="lloyd", tol=0).fit(self.X)
            self.assertEqual(adjusted_rand_index(list(theirs.labels_), ours.labels), 1.0)
            self.assertAlmostEqual(ours.inertia, theirs.inertia_, places=6)

    def test_kmeans_plus_plus_finds_as_good_a_minimum(self):
        for k in (3, 4, 6):
            ours = kmeans(self.x, k, n_init=10).inertia
            theirs = cluster.KMeans(k, n_init=10, random_state=0).fit(self.X).inertia_
            self.assertLessEqual(ours, theirs * 1.01, k)

    def test_dbscan_matches(self):
        for eps, ms in ((0.5, 5), (0.8, 5), (0.6, 3)):
            ours, core = dbscan(self.x, eps, ms)
            theirs = cluster.DBSCAN(eps=eps, min_samples=ms).fit(self.X)
            self.assertEqual(ours, list(theirs.labels_), (eps, ms))
            self.assertEqual([i for i, c in enumerate(core) if c], list(theirs.core_sample_indices_))
        m, _ = make_moons(150, 0.06, seed=1)
        self.assertEqual(dbscan(m, 0.2, 5)[0], list(cluster.DBSCAN(eps=0.2, min_samples=5).fit(np.array(m)).labels_))

    def test_gmm_matches_from_same_start(self):
        # Rebuild the exact starting point gmm(seed=0) uses: its first
        # k-means run, turned into hard responsibilities, then one M-step.
        start = kmeans(self.x, 3, n_init=1, seed=random_seed_used(0))
        resp = [[1.0 if c == lab else 0.0 for c in range(3)] for lab in start.labels]
        w, mu, cov = _m_step(self.x, resp, 1e-6)
        theirs = mixture.GaussianMixture(
            3,
            weights_init=w,
            means_init=mu,
            precisions_init=np.linalg.inv(np.array(cov)),
            tol=1e-10,
            max_iter=1000,
            reg_covar=1e-6,
        ).fit(self.X)
        ours = gmm(self.x, 3, tol=1e-10, max_iter=1000, seed=0)
        np.testing.assert_allclose(sorted(ours.weights), sorted(theirs.weights_), atol=1e-5)
        np.testing.assert_allclose(
            sorted(map(tuple, ours.means)), sorted(map(tuple, theirs.means_)), atol=1e-4
        )
        self.assertAlmostEqual(ours.log_likelihood / 150, theirs.score(self.X), places=6)
        self.assertAlmostEqual(ours.bic(150), theirs.bic(self.X), places=3)

    def test_pca_matches(self):
        ours = fit_pca(self.raw)
        theirs = decomposition.PCA().fit(np.array(self.raw))
        np.testing.assert_allclose(ours.explained_variance, theirs.explained_variance_, rtol=1e-10)
        np.testing.assert_allclose(ours.explained_variance_ratio, theirs.explained_variance_ratio_, rtol=1e-10)
        for a, b in zip(ours.components, theirs.components_):
            # Same direction up to sign.
            self.assertAlmostEqual(abs(float(np.dot(a, b))), 1.0, places=10)

    def test_metrics_match(self):
        labels = kmeans(self.x, 3).labels
        self.assertAlmostEqual(silhouette_score(self.x, labels), metrics.silhouette_score(self.X, labels), places=12)
        self.assertAlmostEqual(
            adjusted_rand_index(self.species, labels), metrics.adjusted_rand_score(self.species, labels), places=12
        )
        db, _ = dbscan(self.x, 0.5, 5)
        self.assertAlmostEqual(silhouette_score(self.x, db), metrics.silhouette_score(self.X, db), places=12)


def random_seed_used(seed):
    """The seed ``gmm`` hands to k-means on its first restart."""
    import random

    return random.Random(seed).randrange(2**31)


if __name__ == "__main__":
    unittest.main()
