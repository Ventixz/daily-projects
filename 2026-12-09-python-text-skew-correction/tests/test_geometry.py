import math
import unittest

import numpy as np

from deskew.geometry import Rect, convex_hull, min_area_rect


def brute_force_min_area(points, step=0.01):
    """Try every orientation in [0, 90) at a fine step and keep the smallest box."""
    best = math.inf
    for deg in np.arange(0, 90, step):
        a = math.radians(deg)
        u = np.array([math.cos(a), math.sin(a)])
        n = np.array([-math.sin(a), math.cos(a)])
        pu, pn = points @ u, points @ n
        best = min(best, (pu.max() - pu.min()) * (pn.max() - pn.min()))
    return best


def inside_convex(poly, p, eps=1e-7):
    """True if p is inside or on the counter-clockwise polygon ``poly``."""
    for i in range(len(poly)):
        a, b = poly[i], poly[(i + 1) % len(poly)]
        if (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) < -eps:
            return False
    return True


class HullTest(unittest.TestCase):
    def test_square_with_interior_and_edge_points(self):
        pts = np.array([[0, 0], [2, 0], [2, 2], [0, 2], [1, 1], [1, 0], [2, 1]], float)
        hull = convex_hull(pts)
        self.assertEqual({tuple(p) for p in hull}, {(0, 0), (2, 0), (2, 2), (0, 2)})

    def test_random_points_all_inside_and_vertices_are_inputs(self):
        rng = np.random.default_rng(3)
        for _ in range(25):
            pts = rng.normal(size=(rng.integers(3, 200), 2))
            hull = convex_hull(pts)
            input_set = {tuple(p) for p in pts}
            self.assertTrue(all(tuple(v) in input_set for v in hull))
            self.assertTrue(all(inside_convex(hull, p) for p in pts))
            # Strictly convex: every consecutive turn is a left turn.
            for i in range(len(hull)):
                o, a, b = hull[i - 1], hull[i], hull[(i + 1) % len(hull)]
                self.assertGreater((a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]), 0)

    def test_collinear_and_tiny_inputs(self):
        self.assertEqual(len(convex_hull(np.array([[0, 0], [1, 1], [2, 2], [3, 3]], float))), 2)
        self.assertEqual(len(convex_hull(np.array([[5, 5], [5, 5]], float))), 1)


class MinAreaRectTest(unittest.TestCase):
    def test_axis_aligned(self):
        pts = np.array([[1, 1], [11, 1], [11, 4], [1, 4], [5, 2]], float)
        r = min_area_rect(pts)
        self.assertAlmostEqual(r.angle, 0.0)
        self.assertAlmostEqual(r.width, 10.0)
        self.assertAlmostEqual(r.height, 3.0)
        self.assertEqual(r.center, (6.0, 2.5))

    def test_recovers_a_known_rotated_rectangle(self):
        for angle in [-44, -30, -12.5, -1, 0.5, 7, 20, 33, 45]:
            want = Rect((50.0, 40.0), 60.0, 20.0, float(angle))
            r = min_area_rect(want.corners())
            self.assertAlmostEqual(r.angle, angle, places=6, msg=f"angle {angle}")
            self.assertAlmostEqual(r.area, 1200.0, places=6)
            self.assertAlmostEqual(r.center[0], 50.0, places=6)
            self.assertAlmostEqual(r.center[1], 40.0, places=6)

    def test_angle_is_on_screen_counter_clockwise(self):
        # A segment rising to the right *on screen* has decreasing image y.
        r = min_area_rect(np.array([[0, 10], [10, 0], [0.5, 10.5], [10.5, 0.5]], float))
        self.assertAlmostEqual(r.angle, 45.0)
        r = min_area_rect(np.array([[0, 0], [10, 1], [0, 0.2], [10, 1.2]], float))
        self.assertLess(r.angle, 0)  # falls to the right: clockwise

    def test_beyond_45_folds_and_swaps_sides(self):
        r = min_area_rect(Rect((0.0, 0.0), 60.0, 20.0, 60.0).corners())
        self.assertAlmostEqual(r.angle, -30.0)
        self.assertAlmostEqual(r.width, 20.0)
        self.assertAlmostEqual(r.height, 60.0)

    def test_matches_brute_force_and_contains_all_points(self):
        rng = np.random.default_rng(11)
        for _ in range(15):
            pts = rng.normal(size=(40, 2)) * rng.uniform(0.5, 3, size=2)
            r = min_area_rect(pts)
            brute = brute_force_min_area(pts)
            self.assertLessEqual(r.area, brute + 1e-9)
            self.assertGreater(r.area, brute * 0.999)
            box = r.corners()
            # Flip y into math orientation, then make the box counter-clockwise
            # so inside_convex can test containment.
            flipped = box * [1, -1]
            e0, e1 = flipped[1] - flipped[0], flipped[2] - flipped[1]
            if e0[0] * e1[1] - e0[1] * e1[0] < 0:
                flipped = flipped[::-1]
            for p in pts * [1, -1]:
                self.assertTrue(inside_convex(flipped, p, eps=1e-6))

    def test_degenerate_inputs(self):
        self.assertEqual(min_area_rect(np.array([[3.0, 4.0]])).area, 0)
        r = min_area_rect(np.array([[0.0, 0.0], [10.0, 0.0]]))
        self.assertEqual((r.width, r.height, r.angle), (10.0, 0.0, 0.0))
        with self.assertRaises(ValueError):
            min_area_rect(np.empty((0, 2)))


if __name__ == "__main__":
    unittest.main()
