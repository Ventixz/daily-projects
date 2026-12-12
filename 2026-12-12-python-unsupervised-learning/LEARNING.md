# Learning: unsupervised learning in Python, from scratch

**Source:** "Learn Unsupervised Learning with Python", the scikit-learn user guide on unsupervised learning, listed
in the Python → Machine Learning section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The guide couldn't be reached from the build environment (the proxy refused scikit-learn.org), so this project
follows its main topics (clustering, Gaussian mixtures and PCA), not its text. The guide shows how to *call*
scikit-learn. This project writes the algorithms themselves on the Python standard library, then uses
scikit-learn and SciPy only as an answer key in the tests.

> Written by the daily-project routine (Claude), not by the repo owner.

## What it does

```sh
make test         # 57 tests, standard library only (the 7 cross-checks skip)
make crosscheck   # same tests in a throwaway venv with scikit-learn + SciPy, so all 57 run
make demo         # the three tours below
```

`python -m unsup iris` clusters Fisher's 150 iris flowers six ways. The species labels are never shown to the
algorithms; they are only used afterwards to score each result.

```
PCA on the raw measurements
  PC1:  92.5% of variance   [+0.36, -0.08, +0.86, +0.36]
  PC2:   5.3% of variance   [+0.66, +0.73, -0.17, -0.08]
  ...
method                      ARI vs species  silhouette
k-means (k=3)                        0.620       0.460
ward linkage (k=3)                   0.615       0.447
average linkage (k=3)                0.562       0.480
single linkage (k=3)                 0.558       0.505
gaussian mixture (k=3)               0.904       0.374
dbscan (eps=0.8, min=5)              0.552       0.522

Gaussian mixture clusters vs species:
                0     1     2
    setosa      0    50     0
versicolor     45     0     5
 virginica      0     0    50
```

`python -m unsup moons` uses two interlocking half-moons. `python -m unsup choose-k` tries to pick the number of
clusters without the labels.

| Module | What's in it |
|---|---|
| `unsup/kmeans.py` | Lloyd's algorithm, k-means++ seeding, best of `n_init` restarts, empty-cluster rescue |
| `unsup/hierarchical.py` | Agglomerative clustering (single, complete, average and Ward linkage) via Lance–Williams updates, SciPy-style linkage matrix, `cut_tree` |
| `unsup/dbscan.py` | DBSCAN with core, border and noise points |
| `unsup/gmm.py` | Full-covariance Gaussian mixture fitted by EM: Cholesky log-densities, log-sum-exp, covariance ridge, BIC |
| `unsup/pca.py` | PCA from a Jacobi eigen-decomposition of the covariance matrix |
| `unsup/metrics.py` | Adjusted Rand index, silhouette, contingency table |
| `unsup/linalg.py` | Distances, covariance, Cholesky, Jacobi eigen-solver, log-sum-exp on plain lists |

## What I learned

**1. k-means minimises one number, and only finds a local minimum.** Each step either reassigns points to their
nearest center or moves each center to its members' mean. Both steps can only lower the *inertia* (the sum of
squared distances to the centers), so the algorithm always stops. But it stops at whatever valley it started in.
Two cheap fixes work together. k-means++ picks each new seed with probability proportional to its squared distance
from the seeds so far, which spreads the seeds out. Then the whole thing runs 10 times and keeps the lowest inertia.
A test checks that 20 restarts never do worse than 1. Another checks the final answer is a fixed point: every
point is nearest its own center, and every center is its members' mean.

**2. Empty clusters are a real case, not a theory.** Start a center far from all the data and it attracts no
points, so "the mean of its members" is undefined. The fix moves it onto the worst-served point. When *two*
clusters are empty in the same step, the first fix moved both onto the same point. Zeroing that point's distance
after taking it fixes this. It was one of three planted bugs that got past the first version of the tests (see 8).

**3. Lance–Williams turns four linkages into one loop.** Single (nearest pair), complete (farthest pair), average
and Ward linkage all define the distance from cluster k to a merged cluster i∪j using only the old distances
d(k,i), d(k,j), d(i,j) and the cluster sizes. So after building the first n×n distance matrix, the coordinates are
never touched again. Ward is the odd one: the update holds for *squared* distances, so it runs on squares and
reports √ as the height (SciPy's convention). A test checks the meaning of the height directly: for Ward, h²/2 is
exactly how much the merge raised the total within-cluster sum of squares.

**4. Shape decides which algorithm wins.** On the two moons, k-means and Ward (ARI 0.25 and 0.27) cut straight
across both moons, because they look for round blobs. Single linkage and DBSCAN (ARI 1.000) follow chains of
near neighbours, so they trace each curve. On iris it goes the other way. Versicolor and virginica overlap, and
single linkage and DBSCAN chain them together into one group.

**5. A Gaussian mixture is "soft, stretched k-means".** Each component has its own full covariance, so it can
fit long, tilted clusters. Each point gets a probability for each component instead of one hard label. On iris
this is the clear winner (ARI 0.90 against 0.62 for k-means): the two overlapping species are elongated in the
same direction, and only a model with covariances can represent that. A test builds two long, thin, parallel
clusters. The mixture separates them perfectly, while k-means scores below 0.2 because it cuts across them.

**6. EM needs numerical care.** Three things mattered:
- Densities in 4-D underflow fast. Every probability stays in log space, and responsibilities are normalised with
  log-sum-exp.
- No matrix inverse is ever formed. The Mahalanobis term is ‖L⁻¹(x−μ)‖² via a triangular solve with the
  Cholesky factor L, and log|Σ| is twice the sum of log diag(L).
- A component sitting on identical points has zero variance, and its likelihood goes to infinity. A 1e-6 ridge on
  the diagonal (`reg_covar`, as in scikit-learn) prevents that. The test with five duplicate points raises an
  error without the ridge and works with it.

A test also checks that the log-likelihood never goes down from one EM iteration to the next, which is EM's
guarantee.

**7. "How many clusters?" has no single answer.** `choose-k` on iris:

```
 k  k-means inertia  silhouette    GMM BIC
 2            222.4       0.582      794.7
 3            139.8       0.460      801.5
 4            114.4       0.419      796.2
```

Inertia always falls as k grows, so you look for an "elbow", and there isn't a sharp one here. Silhouette and BIC
both prefer **k=2**, even though there are three species. That isn't a bug. From the measurements alone, setosa is
one obvious group, and versicolor + virginica look like a second. Unsupervised scores measure structure in the
data, not the categories a botanist cares about. On clearly separated blobs, BIC does pick the right k (that's a
test).

**8. scikit-learn as an answer key, plus planted bugs.** `tests/test_against_sklearn.py` checks:
- The linkage heights match `scipy.cluster.hierarchy.linkage` to 1e-9 for all four methods, and the flat clusters
  agree at k = 2, 3, 4, 6 and 10. Iris has duplicate rows, so ties make the merge *order* ambiguous; the test
  compares heights and partitions, not row-by-row order.
- k-means started from the same centers gives the same labels and inertia as `KMeans(algorithm="lloyd")`.
- DBSCAN gives identical labels and core points.
- The mixture, started from the same point, converges to scikit-learn's weights, means, per-point log-likelihood
  and BIC.
- PCA variances and directions match up to sign. Silhouette and ARI match to 12 decimal places.

Then I planted 13 bugs, one at a time: unweighted average linkage, Ward without the d(i,j) term, `<` instead of
`<=` for eps, silhouette dividing by n instead of n−1, no covariance ridge, and so on. Ten were caught. Three got
through: DBSCAN's eps comparison, the missing ridge, and two empty clusters taking the same point. Each now has
its own test, and all 13 are caught.

**9. Hand-worked expected values can be wrong too.** Four tests first failed because my *expected* values were
wrong, not the code. Examples: the average-linkage height of the last merge is (20+19+15+14)/4 = 17, not 16.5, and
a "border" point I'd placed by hand actually had enough neighbours to be core. Each time, I recomputed the value
by hand before changing anything, and the cross-checks against SciPy and scikit-learn backed up the code.

## Not covered

- **Speed.** Everything is pure Python on lists. Agglomerative clustering is O(n³) and DBSCAN computes every
  pairwise distance. Iris takes milliseconds, but 10,000 points would be slow. Real libraries use NumPy, KD-trees
  or ball trees for neighbour search, and nearest-neighbour chains for linkage.
- **Other methods in the guide:** mean shift, spectral clustering, OPTICS, BIRCH, affinity propagation, manifold
  learning (t-SNE, Isomap), ICA/NMF, kernel density estimation, and outlier detection.
- **Choosing eps for DBSCAN.** The demos use hand-picked values. The usual method plots each point's distance to
  its k-th nearest neighbour and looks for the knee.
- **Diagonal, tied and spherical covariances** for the mixture, and variational/Dirichlet-process mixtures that
  choose k themselves.

## License

Licensed under the MIT License; see the LICENSE file at the repository root.
`unsup/data/iris.csv` is Fisher's iris data as shipped with scikit-learn (BSD-3-Clause), which follows Fisher's
1936 paper (R. A. Fisher, "The use of multiple measurements in taxonomic problems", *Annals of Eugenics* 7).
