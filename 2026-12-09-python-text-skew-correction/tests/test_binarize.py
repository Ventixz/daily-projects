import unittest

import numpy as np

from deskew.binarize import binarize, foreground_points, otsu_threshold, row_extremes
from deskew.geometry import convex_hull


def brute_force_otsu(gray):
    """Score every threshold directly from the class definitions."""
    flat = gray.ravel().astype(np.float64)
    best_t, best = None, -1.0
    for t in range(256):
        a, b = flat[flat <= t], flat[flat > t]
        if a.size == 0 or b.size == 0:
            continue
        score = a.size * b.size * (a.mean() - b.mean()) ** 2
        if score > best + 1e-6 * max(best, 1):
            best_t, best = t, score
    return best_t, best


def between_variance(gray, t):
    flat = gray.ravel().astype(np.float64)
    a, b = flat[flat <= t], flat[flat > t]
    return a.size * b.size * (a.mean() - b.mean()) ** 2


class OtsuTest(unittest.TestCase):
    def test_matches_brute_force_on_random_bimodal_images(self):
        rng = np.random.default_rng(1)
        for _ in range(20):
            dark = rng.normal(rng.uniform(20, 90), rng.uniform(5, 25), 300)
            light = rng.normal(rng.uniform(150, 230), rng.uniform(5, 25), 900)
            gray = np.clip(np.concatenate([dark, light]), 0, 255).astype(np.uint8).reshape(30, 40)
            t = otsu_threshold(gray)
            _, best = brute_force_otsu(gray)
            # Ties are possible, so compare the score, not the index.
            self.assertAlmostEqual(between_variance(gray, t), best, delta=best * 1e-9)

    def test_two_levels_split_between_them(self):
        gray = np.array([[10, 10, 200, 200]], dtype=np.uint8)
        t = otsu_threshold(gray)
        self.assertTrue(10 <= t < 200)
        # Every t in [10, 199] ties; the middle of the 190-long run is chosen.
        self.assertEqual(t, 105)

    def test_flat_image_is_all_background(self):
        gray = np.full((5, 5), 77, dtype=np.uint8)
        self.assertEqual(otsu_threshold(gray), 77)

    def test_rejects_non_uint8(self):
        with self.assertRaises(TypeError):
            otsu_threshold(np.zeros((2, 2), dtype=np.float32))

    def test_binarize_dark_and_light_text(self):
        gray = np.array([[0, 255], [255, 0]], dtype=np.uint8)
        np.testing.assert_array_equal(binarize(gray), [[True, False], [False, True]])
        np.testing.assert_array_equal(binarize(gray, dark_text=False), [[False, True], [True, False]])

    def test_blank_page_has_no_ink(self):
        for level in (0, 128, 255):
            gray = np.full((4, 4), level, dtype=np.uint8)
            self.assertFalse(binarize(gray).any())
            self.assertFalse(binarize(gray, dark_text=False).any())


class PointsTest(unittest.TestCase):
    def test_foreground_points_are_x_y(self):
        mask = np.zeros((3, 4), bool)
        mask[2, 1] = True
        np.testing.assert_array_equal(foreground_points(mask), [[1.0, 2.0]])

    def test_row_extremes_keep_the_same_hull(self):
        rng = np.random.default_rng(7)
        for _ in range(10):
            mask = rng.random((60, 80)) < 0.05
            full = convex_hull(foreground_points(mask))
            reduced = convex_hull(row_extremes(mask))
            np.testing.assert_array_equal(full, reduced)
            self.assertLessEqual(len(row_extremes(mask)), 2 * 60)

    def test_row_extremes_empty(self):
        self.assertEqual(row_extremes(np.zeros((3, 3), bool)).shape, (0, 2))


if __name__ == "__main__":
    unittest.main()
