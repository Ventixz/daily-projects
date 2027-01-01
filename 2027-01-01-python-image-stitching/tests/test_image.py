import unittest

import numpy as np

import world  # noqa: F401
from pano.features import corner_strength, describe, find_features, find_peaks, match, spread_out
from pano.image import blur, resize, sample, to_linear, to_srgb


class Images(unittest.TestCase):
    def setUp(self):
        self.rng = np.random.default_rng(0)

    def test_sampling_follows_a_slope_exactly_and_stops_at_the_edges(self):
        y, x = np.mgrid[0:20, 0:30].astype(np.float32)
        image = np.stack([2 * x + 3 * y, x * y], axis=-1)
        px, py = self.rng.uniform(0, 29, 500), self.rng.uniform(0, 19, 500)
        got = sample(image, px, py)
        np.testing.assert_allclose(got[:, 0], 2 * px + 3 * py, atol=1e-4)
        np.testing.assert_allclose(got[:, 1], px * py, atol=1e-3)
        outside = sample(image, np.array([-5.0, 99]), np.array([-5.0, 99]))
        np.testing.assert_allclose(outside, [image[0, 0], image[19, 29]])

    def test_sampling_an_image_of_one_pixel(self):
        self.assertEqual(sample(np.full((1, 1), 7.0), np.array([0.4]), np.array([3.0]))[0], 7)

    def test_blur_keeps_the_sum_and_has_the_right_width(self):
        image = np.zeros((61, 61), np.float32)
        image[30, 30] = 1
        out = blur(image, 3.0)
        self.assertAlmostEqual(float(out.sum()), 1, places=5)
        x = np.arange(61) - 30
        for axis in (0, 1):
            self.assertAlmostEqual(float((out.sum(axis=axis) * x ** 2).sum()), 9, delta=0.3)

    def test_light_and_pixel_values_convert_both_ways(self):
        v = np.linspace(0, 1, 256)
        np.testing.assert_allclose(to_srgb(to_linear(v)), v, atol=1e-5)
        self.assertAlmostEqual(float(to_linear(np.array(0.5))), 0.21404, places=4)

    def test_resize_keeps_a_slope_in_place(self):
        x = np.tile(np.arange(100, dtype=np.float32), (40, 1))
        small = resize(x, 50, 20)
        np.testing.assert_allclose(small[10, 5:45], np.arange(5, 45) * 2 + 0.5, atol=0.01)


class Corners(unittest.TestCase):
    def test_strength_likes_corners_not_edges(self):
        image = np.zeros((60, 60), np.float32)
        image[20:, 20:] = 1
        s = corner_strength(image)
        self.assertGreater(s[20, 20], 50 * max(s[20, 45], s[45, 20], s[5, 5]))

    def test_peaks_are_found_between_pixels(self):
        y, x = np.mgrid[0:50, 0:50]
        s = np.exp(-((x - 25.3) ** 2 + (y - 20.8) ** 2) / 50)
        points, _ = find_peaks(s)
        self.assertEqual(len(points), 1)
        np.testing.assert_allclose(points[0], [25.3, 20.8], atol=0.02)

    def test_a_flat_top_of_two_pixels_counts_once(self):
        s = np.zeros((40, 40))
        s[20, 20] = s[20, 21] = 1
        self.assertEqual(len(find_peaks(s)[0]), 1)
        self.assertEqual(len(find_peaks(s.T)[0]), 1)

    def test_corners_are_spread_over_the_image(self):
        rng = np.random.default_rng(1)
        crowd, rest = rng.uniform(0, 10, (500, 2)), rng.uniform(0, 200, (50, 2))
        points = np.concatenate([crowd, rest])
        strength = np.concatenate([rng.uniform(5, 10, 500), rng.uniform(1, 2, 50)])
        picked = spread_out(points, strength, 50)
        self.assertEqual(len(picked), 50)
        self.assertGreater((picked.max(axis=1) > 10).sum(), 30)

    def test_description_survives_turning_and_brightness(self):
        gray = world.sphere()[500:800, 500:800].mean(axis=2)
        found = find_features(gray)
        turned = find_features(np.rot90(gray).copy() * 0.6 + 0.1)
        pairs = match(found, turned)
        self.assertGreater(len(pairs), 150)
        x, y = found.points[pairs[:, 0]].T
        expected = np.stack([y, 299 - x], axis=1)     # a quarter turn anticlockwise
        off = np.linalg.norm(turned.points[pairs[:, 1]] - expected, axis=1)
        self.assertGreater((off < 1).mean(), 0.95)

    def test_descriptions_are_normalised_and_plain_patches_are_dropped(self):
        rng = np.random.default_rng(2)
        gray = rng.random((80, 80)).astype(np.float32)
        d, usable = describe(gray, np.array([[40.0, 40.0]]))
        self.assertTrue(usable[0])
        self.assertAlmostEqual(float(np.linalg.norm(d)), 1, places=5)
        self.assertAlmostEqual(float(d.mean()), 0, places=5)
        self.assertFalse(describe(np.full((80, 80), 0.5, np.float32), np.array([[40.0, 40.0]]))[1][0])

    def test_photos_at_different_zoom_match(self):
        gray = world.sphere()[400:900, 400:1000].mean(axis=2)
        small = resize(gray, 400, 333)
        a, b = find_features(gray), find_features(small)
        pairs = match(a, b)
        expected = (a.points[pairs[:, 0]] + 0.5) * [400 / 600, 333 / 500] - 0.5
        off = np.linalg.norm(b.points[pairs[:, 1]] - expected, axis=1)
        self.assertGreater((off < 1.5).sum(), 150)

    def test_a_double_is_not_a_match(self):
        from pano.features import Features
        rng = np.random.default_rng(3)
        d = rng.normal(size=(6, 64))
        d /= np.linalg.norm(d, axis=1, keepdims=True)
        p = np.zeros((6, 2))
        twice = Features(np.zeros((7, 2)), np.concatenate([d, d[:1]]))
        self.assertEqual(match(Features(p, d), twice)[:, 0].tolist(), [1, 2, 3, 4, 5])
        self.assertEqual(match(twice, Features(p, d))[:, 1].tolist().count(0) <= 1, True)

    def test_images_without_corners(self):
        for shape in ((200, 200), (5, 5), (1, 300)):
            found = find_features(np.full(shape, 0.5, np.float32))
            self.assertEqual(len(found.points), 0)
            self.assertEqual(len(match(found, found)), 0)


if __name__ == "__main__":
    unittest.main()
