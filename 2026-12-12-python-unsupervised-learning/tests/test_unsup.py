import itertools
import math
import random
import unittest

from unsup import adjusted_rand_index, agglomerative, dbscan, fit_pca, gmm, kmeans, linkage, predict_proba
from unsup.data import load_iris, make_blobs, make_moons, standardize
from unsup.dbscan import NOISE
from unsup.hierarchical import cut_tree
from unsup.kmeans import kmeans_plus_plus
from unsup.linalg import cholesky, covariance, jacobi_eigh, logsumexp, sq_dist
from unsup.metrics import contingency, silhouette_samples, silhouette_score

BLOB_CENTERS = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]]


def blobs(seed=0):
    return make_blobs(BLOB_CENTERS, 40, 0.8, seed=seed)


class LinalgTests(unittest.TestCase):
    def test_jacobi_reconstructs_matrix(self):
        rng = random.Random(3)
        a = [[rng.uniform(-1, 1) for _ in range(5)] for _ in range(5)]
        m = [[sum(a[i][k] * a[j][k] for k in range(5)) for j in range(5)] for i in range(5)]
        values, vectors = jacobi_eigh(m)
        self.assertEqual(values, sorted(values, reverse=True))
        for i, j in itertools.product(range(5), repeat=2):
            rebuilt = sum(values[k] * vectors[k][i] * vectors[k][j] for k in range(5))
            self.assertAlmostEqual(rebuilt, m[i][j], places=10)
            dot = sum(vectors[i][t] * vectors[j][t] for t in range(5))
            self.assertAlmostEqual(dot, 1.0 if i == j else 0.0, places=10)

    def test_jacobi_rejects_asymmetric(self):
        with self.assertRaises(ValueError):
            jacobi_eigh([[1.0, 2.0], [0.0, 1.0]])

    def test_cholesky(self):
        m = [[4.0, 2.0], [2.0, 3.0]]
        low = cholesky(m)
        for i, j in itertools.product(range(2), repeat=2):
            self.assertAlmostEqual(sum(low[i][k] * low[j][k] for k in range(2)), m[i][j])
        with self.assertRaises(ValueError):
            cholesky([[1.0, 2.0], [2.0, 1.0]])

    def test_weighted_covariance_matches_repetition(self):
        pts = [[1.0, 2.0], [3.0, 5.0], [0.0, -1.0]]
        repeated = [pts[0]] * 2 + [pts[1]] * 3 + [pts[2]]
        a = covariance(pts, weights=[2.0, 3.0, 1.0])
        b = covariance(repeated)
        for i, j in itertools.product(range(2), repeat=2):
            self.assertAlmostEqual(a[i][j], b[i][j])

    def test_logsumexp_is_stable(self):
        self.assertAlmostEqual(logsumexp([1000.0, 1000.0]), 1000.0 + math.log(2))
        self.assertAlmostEqual(logsumexp([-1000.0, -1000.0]), -1000.0 + math.log(2))
        self.assertEqual(logsumexp([-math.inf, -math.inf]), -math.inf)


class KMeansTests(unittest.TestCase):
    def test_recovers_separated_blobs(self):
        x, truth = blobs()
        res = kmeans(x, 3)
        self.assertEqual(adjusted_rand_index(truth, res.labels), 1.0)
        found = sorted([round(c) for c in center] for center in res.centers)
        self.assertEqual(found, sorted([[int(a), int(b)] for a, b in BLOB_CENTERS]))

    def test_inertia_is_sum_of_squared_distances(self):
        x, _ = blobs()
        res = kmeans(x, 3)
        expected = sum(sq_dist(p, res.centers[lab]) for p, lab in zip(x, res.labels))
        self.assertAlmostEqual(res.inertia, expected)

    def test_result_is_a_fixed_point(self):
        """Every point is nearest its own center, and every center is its members' mean."""
        x = standardize(load_iris()[0])
        res = kmeans(x, 4)
        for p, lab in zip(x, res.labels):
            self.assertLessEqual(sq_dist(p, res.centers[lab]), min(sq_dist(p, c) for c in res.centers) + 1e-12)
        for j, c in enumerate(res.centers):
            members = [p for p, lab in zip(x, res.labels) if lab == j]
            for d in range(len(c)):
                self.assertAlmostEqual(c[d], sum(p[d] for p in members) / len(members))

    def test_restarts_never_hurt(self):
        x = standardize(load_iris()[0])
        one = kmeans(x, 5, n_init=1, seed=7).inertia
        many = kmeans(x, 5, n_init=20, seed=7).inertia
        self.assertLessEqual(many, one)

    def test_inertia_falls_as_k_rises(self):
        x = standardize(load_iris()[0])
        inertias = [kmeans(x, k).inertia for k in range(1, 7)]
        self.assertEqual(inertias, sorted(inertias, reverse=True))

    def test_bad_init_is_rescued_from_empty_cluster(self):
        x = [[0.0], [0.1], [10.0], [10.1]]
        res = kmeans(x, 2, init=[[5.0], [100.0]])  # second center attracts nothing
        self.assertEqual(adjusted_rand_index([0, 0, 1, 1], res.labels), 1.0)

    def test_two_empty_clusters_take_different_points(self):
        # Both far-away centers attract nothing; after one update they must be
        # re-seeded on two *different* points, so all three clusters are used.
        x = [[0.0], [0.1], [10.0], [10.1], [20.0]]
        res = kmeans(x, 3, init=[[0.05], [100.0], [200.0]], max_iter=1)
        self.assertEqual(len({c[0] for c in res.centers}), 3)
        self.assertEqual(len(set(res.labels)), 3)

    def test_plus_plus_never_duplicates_a_center(self):
        x = [[0.0], [0.0], [0.0], [1.0], [2.0]]
        for seed in range(50):
            centers = kmeans_plus_plus(x, 3, random.Random(seed))
            self.assertEqual(len({c[0] for c in centers}), 3)
        with self.assertRaises(ValueError):
            kmeans_plus_plus([[1.0]] * 4, 2, random.Random(0))

    def test_k_equal_n_and_k_one(self):
        x = [[0.0, 1.0], [2.0, 3.0], [5.0, 5.0]]
        self.assertAlmostEqual(kmeans(x, 3).inertia, 0.0)
        self.assertAlmostEqual(kmeans(x, 1).centers[0][0], 7.0 / 3)

    def test_rejects_bad_input(self):
        with self.assertRaises(ValueError):
            kmeans([[1.0], [2.0]], 3)
        with self.assertRaises(ValueError):
            kmeans([[1.0], [2.0, 3.0]], 1)
        with self.assertRaises(ValueError):
            kmeans([[1.0], [math.nan]], 1)
        with self.assertRaises(ValueError):
            kmeans([], 1)

    def test_same_seed_same_answer(self):
        x = standardize(load_iris()[0])
        self.assertEqual(kmeans(x, 4, seed=11).labels, kmeans(x, 4, seed=11).labels)


class HierarchicalTests(unittest.TestCase):
    def test_tiny_example_by_hand(self):
        # 1-D points 0, 1, 5, 6, 20. Single linkage merges (0,1) and (5,6) at 1,
        # then the pairs at 4, then 20 joins at 14.
        x = [[0.0], [1.0], [5.0], [6.0], [20.0]]
        rows = linkage(x, "single")
        self.assertEqual([r[2] for r in rows], [1.0, 1.0, 4.0, 14.0])
        self.assertEqual(rows[0][:2], [0.0, 1.0])
        self.assertEqual(rows[1][:2], [2.0, 3.0])
        self.assertEqual(rows[2][:2], [5.0, 6.0])  # the two new clusters
        self.assertEqual(rows[3], [4.0, 7.0, 14.0, 5.0])
        complete = linkage(x, "complete")
        self.assertEqual([r[2] for r in complete], [1.0, 1.0, 6.0, 20.0])
        average = linkage(x, "average")
        self.assertEqual([r[2] for r in average], [1.0, 1.0, 5.0, 17.0])

    def test_ward_height_is_increase_in_sse(self):
        # Ward's height h satisfies h^2 / 2 = increase in total within-cluster SSE.
        x = standardize(load_iris()[0])[:30]
        rows = linkage(x, "ward")
        n = len(x)
        members = {i: [i] for i in range(n)}

        def sse(ids):
            pts = [x[i] for i in ids]
            c = [sum(p[j] for p in pts) / len(pts) for j in range(len(pts[0]))]
            return sum(sq_dist(p, c) for p in pts)

        for step, (a, b, h, size) in enumerate(rows):
            ma, mb = members.pop(int(a)), members.pop(int(b))
            members[n + step] = ma + mb
            self.assertEqual(size, len(ma) + len(mb))
            gain = sse(ma + mb) - sse(ma) - sse(mb)
            self.assertAlmostEqual(h * h / 2, gain, places=9)

    def test_heights_never_decrease_for_monotone_linkages(self):
        x = standardize(load_iris()[0])
        for method in ("single", "complete", "average", "ward"):
            heights = [r[2] for r in linkage(x, method)]
            for a, b in zip(heights, heights[1:]):
                self.assertLessEqual(a, b + 1e-12, method)

    def test_cut_tree_counts(self):
        x, truth = blobs()
        rows = linkage(x, "ward")
        for k in (1, 2, 3, 7, len(x)):
            self.assertEqual(len(set(cut_tree(rows, len(x), k))), k)
        self.assertEqual(adjusted_rand_index(truth, agglomerative(x, 3)), 1.0)
        with self.assertRaises(ValueError):
            cut_tree(rows, len(x), 0)

    def test_single_linkage_follows_moons(self):
        x, truth = make_moons(100, 0.05, seed=2)
        self.assertEqual(adjusted_rand_index(truth, agglomerative(x, 2, "single")), 1.0)
        self.assertLess(adjusted_rand_index(truth, agglomerative(x, 2, "ward")), 0.6)

    def test_unknown_method(self):
        with self.assertRaises(ValueError):
            linkage([[0.0], [1.0]], "centroid")


class DBSCANTests(unittest.TestCase):
    def test_moons_and_noise(self):
        x, truth = make_moons(150, 0.06, seed=1)
        outlier = [5.0, 5.0]
        labels, is_core = dbscan(x + [outlier], 0.2, 5)
        self.assertEqual(labels[-1], NOISE)
        self.assertFalse(is_core[-1])
        self.assertEqual(adjusted_rand_index(truth, labels[:-1]), 1.0)

    def test_border_point_joins_but_does_not_spread(self):
        # eps=0.125, min_samples=4. The four points near 0 are core. 0.15 is a
        # border point: within eps of the core at 0.03, but it has only 3
        # neighbours itself. 0.27 is within eps of that border point only, so
        # the cluster must not reach it.
        x = [[0.0], [0.01], [0.02], [0.03], [0.15], [0.27]]
        labels, is_core = dbscan(x, 0.125, 4)
        self.assertEqual(is_core, [True, True, True, True, False, False])
        self.assertEqual(labels, [0, 0, 0, 0, 0, NOISE])

    def test_clusters_are_closed_under_core_reachability(self):
        x = standardize(load_iris()[0])
        labels, is_core = dbscan(x, 0.6, 4)
        for i in range(len(x)):
            if not is_core[i]:
                continue
            self.assertNotEqual(labels[i], NOISE)
            for j in range(len(x)):
                if sq_dist(x[i], x[j]) <= 0.36:
                    # A border point near two clusters goes to whichever found
                    # it first, so only core-core neighbours must agree.
                    if is_core[j]:
                        self.assertEqual(labels[i], labels[j])
                    else:
                        self.assertNotEqual(labels[j], NOISE)

    def test_eps_is_inclusive(self):
        # Same as scikit-learn: a point exactly eps away is a neighbour.
        labels, is_core = dbscan([[0.0], [1.0]], 1.0, 2)
        self.assertEqual((labels, is_core), ([0, 0], [True, True]))

    def test_min_samples_one_means_no_noise(self):
        labels, _ = dbscan([[0.0], [10.0], [20.0]], 1.0, 1)
        self.assertEqual(labels, [0, 1, 2])

    def test_rejects_bad_parameters(self):
        with self.assertRaises(ValueError):
            dbscan([[0.0]], 0.0)
        with self.assertRaises(ValueError):
            dbscan([[0.0]], 1.0, 0)


class GMMTests(unittest.TestCase):
    def test_recovers_stretched_clusters(self):
        # Two long thin parallel clusters: k-means cuts across them, a
        # full-covariance mixture follows them.
        rng = random.Random(4)
        x, truth = [], []
        for c, y0 in enumerate((0.0, 3.0)):
            for _ in range(150):
                x.append([rng.gauss(0, 6.0), y0 + rng.gauss(0, 0.4)])
                truth.append(c)
        self.assertEqual(adjusted_rand_index(truth, gmm(x, 2, n_init=3).labels), 1.0)
        self.assertLess(adjusted_rand_index(truth, kmeans(x, 2).labels), 0.2)

    def test_recovers_parameters(self):
        x, _ = make_blobs([[0.0, 0.0], [8.0, 8.0]], 400, 1.0, seed=5)
        res = gmm(x, 2)
        self.assertTrue(res.converged)
        for w in res.weights:
            self.assertAlmostEqual(w, 0.5, places=6)
        for mu, cov in zip(sorted(res.means), [c for _, c in sorted(zip(res.means, res.covariances))]):
            self.assertLess(max(abs(m - round(m)) for m in mu), 0.15)
            self.assertAlmostEqual(cov[0][0], 1.0, delta=0.15)
            self.assertAlmostEqual(cov[0][1], 0.0, delta=0.1)

    def test_responsibilities_are_probabilities(self):
        x = standardize(load_iris()[0])
        res = gmm(x, 3)
        for row in res.responsibilities:
            self.assertAlmostEqual(sum(row), 1.0)
            self.assertTrue(all(0.0 <= r <= 1.0 for r in row))
        again = predict_proba(res, x)
        for a, b in zip(res.responsibilities, again):
            for u, v in zip(a, b):
                self.assertAlmostEqual(u, v, places=6)

    def test_log_likelihood_never_decreases(self):
        x = standardize(load_iris()[0])
        lls = [gmm(x, 3, max_iter=it, tol=0.0).log_likelihood for it in range(1, 25)]
        for a, b in zip(lls, lls[1:]):
            self.assertGreaterEqual(b, a - 1e-9)

    def test_single_component_is_the_ml_gaussian(self):
        x = standardize(load_iris()[0])
        res = gmm(x, 1, reg_covar=0.0)
        expected = covariance(x)
        for i, j in itertools.product(range(4), repeat=2):
            self.assertAlmostEqual(res.covariances[0][i][j], expected[i][j], places=10)

    def test_ridge_keeps_duplicate_points_from_collapsing(self):
        # Five identical points form a cluster with zero variance. Without the
        # reg_covar ridge its covariance is singular and EM blows up.
        x, _ = make_blobs([[10.0, 10.0]], 30, 1.0, seed=6)
        x = [[0.0, 0.0]] * 5 + x
        res = gmm(x, 2)
        self.assertTrue(math.isfinite(res.log_likelihood))
        self.assertEqual(len(set(res.labels[:5])), 1)
        self.assertNotIn(res.labels[0], res.labels[5:])
        with self.assertRaises(ValueError):
            gmm(x, 2, reg_covar=0.0)

    def test_iris_species(self):
        raw, species = load_iris()
        res = gmm(standardize(raw), 3, n_init=5)
        self.assertGreater(adjusted_rand_index(species, res.labels), 0.85)

    def test_bic_prefers_true_k_on_clear_blobs(self):
        x, _ = blobs()
        bics = {k: gmm(x, k, n_init=2).bic(len(x)) for k in (1, 2, 3, 4, 5)}
        self.assertEqual(min(bics, key=bics.get), 3)


class PCATests(unittest.TestCase):
    def test_line_has_one_component(self):
        x = [[t, 2 * t + 1, -t] for t in range(10)]
        pca = fit_pca(x)
        self.assertAlmostEqual(pca.explained_variance_ratio[0], 1.0)
        norm = math.sqrt(6)
        for got, want in zip(pca.components[0], [1 / norm, 2 / norm, -1 / norm]):
            self.assertAlmostEqual(got, want)

    def test_round_trip_and_variance(self):
        raw, _ = load_iris()
        pca = fit_pca(raw)
        scores = pca.transform(raw)
        back = pca.inverse_transform(scores)
        for p, q in zip(raw, back):
            for a, b in zip(p, q):
                self.assertAlmostEqual(a, b, places=9)
        n = len(raw)
        for c in range(4):
            var = sum(s[c] ** 2 for s in scores) / (n - 1)
            self.assertAlmostEqual(var, pca.explained_variance[c], places=9)
        # Scores on different components are uncorrelated.
        cross = sum(s[0] * s[1] for s in scores)
        self.assertAlmostEqual(cross, 0.0, places=8)

    def test_truncation_loses_the_small_components(self):
        raw, _ = load_iris()
        two = fit_pca(raw, 2)
        back = two.inverse_transform(two.transform(raw))
        err = sum(sq_dist(p, q) for p, q in zip(raw, back)) / (len(raw) - 1)
        full = fit_pca(raw)
        self.assertAlmostEqual(err, sum(full.explained_variance[2:]), places=9)

    def test_rejects_bad_input(self):
        with self.assertRaises(ValueError):
            fit_pca([[1.0, 2.0]])
        with self.assertRaises(ValueError):
            fit_pca([[1.0, 2.0], [3.0, 4.0]], 3)


class MetricTests(unittest.TestCase):
    def test_ari_ignores_label_names(self):
        self.assertEqual(adjusted_rand_index([0, 0, 1, 1, 2], ["b", "b", "a", "a", "c"]), 1.0)

    def test_ari_known_value(self):
        # Worked example: truth [0,0,0,1,1,1], pred [0,0,1,1,2,2].
        # Cells give 2 pairs, rows 6, cols 3, total 15 -> (2 - 1.2) / (4.5 - 1.2).
        self.assertAlmostEqual(adjusted_rand_index([0, 0, 0, 1, 1, 1], [0, 0, 1, 1, 2, 2]), 0.8 / 3.3)

    def test_ari_near_zero_for_random(self):
        rng = random.Random(0)
        a = [rng.randrange(3) for _ in range(3000)]
        b = [rng.randrange(3) for _ in range(3000)]
        self.assertLess(abs(adjusted_rand_index(a, b)), 0.01)

    def test_ari_degenerate(self):
        self.assertEqual(adjusted_rand_index([0, 0, 0], [1, 1, 1]), 1.0)
        self.assertEqual(adjusted_rand_index([0], [0]), 1.0)
        with self.assertRaises(ValueError):
            adjusted_rand_index([0], [0, 1])

    def test_silhouette_by_hand(self):
        # Points 0, 1 in one cluster and 4 in another.
        # p0: a=1, b=4 -> 0.75. p1: a=1, b=3 -> 2/3. p2 is a singleton -> 0.
        s = silhouette_samples([[0.0], [1.0], [4.0]], [0, 0, 1])
        self.assertAlmostEqual(s[0], 0.75)
        self.assertAlmostEqual(s[1], 2 / 3)
        self.assertEqual(s[2], 0.0)

    def test_silhouette_high_for_clear_blobs(self):
        x, truth = blobs()
        self.assertGreater(silhouette_score(x, truth), 0.8)
        shuffled = truth[:]
        random.Random(0).shuffle(shuffled)
        self.assertLess(silhouette_score(x, shuffled), 0.05)
        with self.assertRaises(ValueError):
            silhouette_score(x, [0] * len(x))

    def test_contingency(self):
        rows, cols, counts = contingency(["a", "a", "b"], [1, 0, 0])
        self.assertEqual((rows, cols, counts), (["a", "b"], [0, 1], [[1, 1], [1, 0]]))


class DataTests(unittest.TestCase):
    def test_iris(self):
        x, y = load_iris()
        self.assertEqual(len(x), 150)
        self.assertEqual({s: y.count(s) for s in set(y)}, {"setosa": 50, "versicolor": 50, "virginica": 50})
        self.assertEqual(x[0], [5.1, 3.5, 1.4, 0.2])

    def test_standardize(self):
        z = standardize(load_iris()[0])
        for j in range(4):
            col = [p[j] for p in z]
            self.assertAlmostEqual(sum(col) / len(col), 0.0)
            self.assertAlmostEqual(sum(v * v for v in col) / len(col), 1.0)

    def test_constant_feature_does_not_divide_by_zero(self):
        self.assertEqual(standardize([[1.0, 2.0], [1.0, 4.0]]), [[0.0, -1.0], [0.0, 1.0]])


if __name__ == "__main__":
    unittest.main()
