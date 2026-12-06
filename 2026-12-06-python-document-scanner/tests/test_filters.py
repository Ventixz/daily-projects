import unittest

import numpy as np

from docscan import filters


class GaussianTest(unittest.TestCase):
    def test_kernel_sums_to_one_and_is_symmetric(self):
        k = filters.gaussian_kernel(1.4)
        self.assertAlmostEqual(float(k.sum()), 1.0, places=6)
        np.testing.assert_allclose(k, k[::-1])
        self.assertEqual(len(k), 2 * 5 + 1)  # radius ceil(3 * 1.4) = 5

    def test_blur_keeps_constant_image_and_mean(self):
        img = np.full((20, 30), 77.0, dtype=np.float32)
        np.testing.assert_allclose(filters.gaussian_blur(img, 2.0), 77.0, rtol=1e-5)

    def test_blur_spreads_an_impulse_like_the_kernel(self):
        img = np.zeros((21, 21), dtype=np.float32)
        img[10, 10] = 1.0
        out = filters.gaussian_blur(img, 1.0)
        k = filters.gaussian_kernel(1.0)
        np.testing.assert_allclose(out[10, 7:14], k * k[3], rtol=1e-5)
        self.assertAlmostEqual(float(out.sum()), 1.0, places=5)

    def test_rejects_bad_sigma(self):
        with self.assertRaises(ValueError):
            filters.gaussian_kernel(0)


class SobelTest(unittest.TestCase):
    def test_vertical_step_gives_x_gradient_only(self):
        img = np.zeros((10, 10), dtype=np.float32)
        img[:, 5:] = 100
        gx, gy = filters.sobel(img)
        self.assertEqual(float(gx[5, 4]), 400.0)  # (100 - 0) * (1 + 2 + 1)
        self.assertEqual(float(gx[5, 5]), 400.0)
        self.assertEqual(float(np.abs(gy).max()), 0.0)


class CannyTest(unittest.TestCase):
    def setUp(self):
        self.img = np.full((60, 60), 30.0, dtype=np.float32)
        self.img[15:45, 20:50] = 200.0

    def test_edges_are_thin_and_on_the_boundary(self):
        e = filters.canny(self.img)
        ys, xs = np.nonzero(e)
        self.assertGreater(len(ys), 100)
        # every edge pixel within 1 px of the true square border
        d = np.minimum.reduce([np.abs(ys - 14.5), np.abs(ys - 44.5), np.abs(xs - 19.5), np.abs(xs - 49.5)])
        self.assertLessEqual(float(d.max()), 1.0)
        # thin: along a row through the middle there are exactly two edge pixels
        self.assertEqual(int(e[30].sum()), 2)
        # nothing in flat regions
        self.assertFalse(e[25:35, 28:42].any())
        self.assertFalse(e[:8].any())

    def test_flat_image_has_no_edges(self):
        self.assertFalse(filters.canny(np.full((20, 20), 9.0)).any())

    def test_hysteresis_keeps_connected_weak_and_drops_isolated_weak(self):
        strong = np.zeros((7, 12), dtype=bool)
        weak = np.zeros_like(strong)
        strong[3, 1] = True
        weak[3, 2:6] = True  # touches strong
        weak[3, 8:11] = True  # isolated
        out = filters.hysteresis(strong, weak)
        self.assertTrue(out[3, 1:6].all())
        self.assertFalse(out[3, 8:11].any())

    def test_low_threshold_must_not_exceed_high(self):
        with self.assertRaises(ValueError):
            filters.canny(self.img, low=0.5, high=0.2)


class DilateTest(unittest.TestCase):
    def test_single_pixel_grows_to_3x3_then_5x5(self):
        m = np.zeros((9, 9), dtype=bool)
        m[4, 4] = True
        self.assertEqual(int(filters.dilate(m).sum()), 9)
        self.assertEqual(int(filters.dilate(m, 2).sum()), 25)


if __name__ == "__main__":
    unittest.main()
