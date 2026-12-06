import unittest

import numpy as np

from docscan import geometry


def rect_outline(x0, y0, x1, y1):
    pts = []
    for x in range(x0, x1 + 1):
        pts += [(x, y0), (x, y1)]
    for y in range(y0, y1 + 1):
        pts += [(x0, y), (x1, y)]
    return np.array(pts, dtype=np.float64)


class ComponentsTest(unittest.TestCase):
    def test_counts_8_connected_blobs_largest_first(self):
        m = np.zeros((10, 10), dtype=bool)
        m[1, 1:5] = True  # 4 px
        m[5, 5] = m[6, 6] = True  # diagonal neighbours: one blob of 2
        m[9, 0] = True
        comps = geometry.label_components(m)
        self.assertEqual([len(c) for c in comps], [4, 2, 1])
        self.assertEqual(sorted(map(tuple, comps[1].tolist())), [(5, 5), (6, 6)])  # (x, y)


class HullTest(unittest.TestCase):
    def test_hull_of_square_with_interior_points(self):
        rng = np.random.default_rng(0)
        pts = np.vstack([rng.uniform(1, 9, (200, 2)), [[0, 0], [10, 0], [10, 10], [0, 10]]])
        hull = geometry.convex_hull(pts)
        self.assertEqual(sorted(map(tuple, hull.tolist())), [(0, 0), (0, 10), (10, 0), (10, 10)])

    def test_hull_matches_brute_force_on_large_pixel_set(self):
        # > 64 points takes the row-extremes shortcut; must give the same hull
        rng = np.random.default_rng(1)
        pts = rng.integers(0, 50, (2000, 2)).astype(float)
        fast = geometry.convex_hull(pts)
        full = geometry.convex_hull(pts, prefilter=False)
        np.testing.assert_array_equal(fast, full)
        # and every input point is inside or on it
        for i in range(len(fast)):
            a, b = fast[i], fast[(i + 1) % len(fast)]
            cross = (b[0] - a[0]) * (pts[:, 1] - a[1]) - (b[1] - a[1]) * (pts[:, 0] - a[0])
            self.assertTrue((cross >= -1e-9).all())

    def test_area_and_perimeter(self):
        sq = np.array([[0, 0], [4, 0], [4, 3], [0, 3]], dtype=float)
        self.assertEqual(geometry.polygon_area(sq), 12.0)
        self.assertEqual(geometry.perimeter(sq), 14.0)


class SimplifyTest(unittest.TestCase):
    def test_douglas_peucker_drops_near_collinear_points(self):
        chain = np.array([[0, 0], [1, 0.1], [2, -0.1], [3, 5], [4, 0]], dtype=float)
        out = geometry.douglas_peucker(chain, 0.5)
        self.assertEqual(out.tolist(), [[0, 0], [2, -0.1], [3, 5], [4, 0]])

    def test_rectangle_outline_simplifies_to_its_corners(self):
        hull = geometry.convex_hull(rect_outline(10, 20, 110, 80))
        quad = geometry.approx_quad(hull)
        self.assertEqual(sorted(map(tuple, quad.tolist())), [(10, 20), (10, 80), (110, 20), (110, 80)])

    def test_start_vertex_in_the_middle_of_a_side_is_not_kept(self):
        # Regression: closed Douglas-Peucker used to always keep vertex 0.
        # Here vertex 0 sits halfway down the left side.
        poly = np.array([[0, 50], [0, 0], [60, 0], [60, 100], [0, 100]], dtype=float)
        out = geometry.approx_closed(poly, 2.0)
        self.assertEqual(len(out), 4)
        self.assertNotIn((0.0, 50.0), set(map(tuple, out.tolist())))

    def test_split_points_are_opposite_corners_without_cleanup(self):
        # the split alone must already avoid the mid-side start vertex
        poly = np.array([[0, 50], [0, 0], [60, 0], [60, 100], [0, 100]], dtype=float)
        out = geometry.approx_closed(poly, 2.0, cleanup=False)
        self.assertEqual(sorted(map(tuple, out.tolist())), [(0, 0), (0, 100), (60, 0), (60, 100)])

    def test_no_vertex_left_within_epsilon_of_its_neighbours(self):
        # Douglas-Peucker on two halves can leave a vertex that is nearly on the
        # line through its final neighbours; the cleanup pass removes those
        rng = np.random.default_rng(7)
        for _ in range(60):
            t = np.sort(rng.uniform(0, 2 * np.pi, 300))
            r = 1 + 0.15 * np.cos(rng.integers(3, 7) * t + rng.uniform(0, 6))
            pts = np.c_[r * np.cos(t), r * np.sin(t)] * rng.uniform(50, 200) + rng.normal(0, 1.0, (300, 2))
            hull = geometry.convex_hull(pts, prefilter=False)
            eps = rng.uniform(0.01, 0.08) * geometry.perimeter(hull)
            out = geometry.approx_closed(hull, eps)
            for k in range(len(out)):
                if len(out) <= 3:
                    break
                d = geometry._point_line_dist(out[k : k + 1], out[k - 1], out[(k + 1) % len(out)])[0]
                self.assertGreater(d, eps)

    def test_rounded_corners_still_give_four(self):
        t = np.linspace(0, 2 * np.pi, 400, endpoint=False)
        # superellipse |x|^8 + |y|^8 = 1: a square with rounded corners
        x = 100 * np.sign(np.cos(t)) * np.abs(np.cos(t)) ** 0.25
        y = 60 * np.sign(np.sin(t)) * np.abs(np.sin(t)) ** 0.25
        quad = geometry.approx_quad(geometry.convex_hull(np.c_[x, y]))
        self.assertIsNotNone(quad)
        self.assertEqual(len(quad), 4)

    def test_triangle_is_not_a_quad(self):
        tri = geometry.convex_hull(np.array([[0, 0], [100, 0], [50, 80]], dtype=float))
        self.assertIsNone(geometry.approx_quad(tri))


class OrderTest(unittest.TestCase):
    def test_orders_any_permutation(self):
        want = np.array([[10, 10], [90, 15], [95, 80], [5, 85]], dtype=float)
        for perm in ([2, 0, 3, 1], [3, 2, 1, 0], [1, 3, 0, 2]):
            np.testing.assert_array_equal(geometry.order_corners(want[perm]), want)

    def test_foreshortened_trapezoid(self):
        # the tutorial's independent min/max of x+y and y-x returns the
        # top-right corner twice here, and loses the bottom-right one
        want = np.array([[0, 0], [200, 10], [120, 60], [80, 60]], dtype=float)
        out = geometry.order_corners(want[[2, 0, 3, 1]])
        np.testing.assert_array_equal(out, want)

    def test_rotated_page_keeps_four_distinct_corners(self):
        for deg in range(0, 360, 15):
            c, s = np.cos(np.radians(deg)), np.sin(np.radians(deg))
            base = np.array([[-50, -70], [50, -70], [50, 70], [-50, 70]], float) @ np.array([[c, -s], [s, c]]).T
            out = geometry.order_corners(base[::-1])
            self.assertEqual(len({tuple(p) for p in out.round(6).tolist()}), 4)
            self.assertTrue(geometry.is_convex(out))
            self.assertEqual(int(np.argmin(out.sum(1))), 0)

    def test_convexity(self):
        self.assertTrue(geometry.is_convex(np.array([[0, 0], [10, 0], [10, 10], [0, 10]], float)))
        self.assertFalse(geometry.is_convex(np.array([[0, 0], [10, 0], [3, 3], [0, 10]], float)))


class LineTest(unittest.TestCase):
    def test_fit_vertical_line(self):
        pts = np.c_[np.full(20, 7.0), np.arange(20.0)]
        n, c = geometry.fit_line(pts)
        self.assertAlmostEqual(abs(n[0]), 1.0)
        self.assertAlmostEqual(c / n[0], 7.0)

    def test_intersect(self):
        p = geometry.intersect((np.array([1.0, 0]), 3.0), (np.array([0, 1.0]), 4.0))
        np.testing.assert_allclose(p, [3, 4])
        self.assertIsNone(geometry.intersect((np.array([1.0, 0]), 3.0), (np.array([1.0, 0]), 5.0)))

    def test_refine_moves_cut_corners_out_to_the_true_corner(self):
        edge = rect_outline(0, 0, 200, 120)
        # remove a 6 px chamfer at every corner, as blur does
        keep = np.ones(len(edge), dtype=bool)
        for cx, cy in [(0, 0), (200, 0), (200, 120), (0, 120)]:
            keep &= np.abs(edge[:, 0] - cx) + np.abs(edge[:, 1] - cy) > 6
        edge = edge[keep]
        rough = np.array([[4, 3], [197, 3], [197, 116], [3, 117]], dtype=float)
        refined = geometry.refine_quad_iter(rough, edge)
        np.testing.assert_allclose(refined, [[0, 0], [200, 0], [200, 120], [0, 120]], atol=1e-6)


if __name__ == "__main__":
    unittest.main()
