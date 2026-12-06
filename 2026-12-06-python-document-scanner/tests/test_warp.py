import unittest

import numpy as np

from docscan import synth, warp


class HomographyTest(unittest.TestCase):
    def test_maps_the_four_points_exactly(self):
        src = np.array([[10, 20], [300, 40], [280, 400], [30, 380]], dtype=float)
        dst = np.array([[0, 0], [199, 0], [199, 299], [0, 299]], dtype=float)
        h = warp.homography(src, dst)
        np.testing.assert_allclose(warp.apply_homography(h, src), dst, atol=1e-8)
        self.assertEqual(h[2, 2], 1.0)

    def test_inverse_round_trip(self):
        src = np.array([[0, 0], [100, 10], [90, 120], [-5, 100]], dtype=float)
        dst = np.array([[3, 7], [50, 0], [60, 80], [0, 66]], dtype=float)
        h = warp.homography(src, dst)
        pts = np.random.default_rng(0).uniform(0, 100, (50, 2))
        back = warp.apply_homography(np.linalg.inv(h), warp.apply_homography(h, pts))
        np.testing.assert_allclose(back, pts, atol=1e-8)

    def test_collinear_points_are_rejected(self):
        src = np.array([[0, 0], [1, 1], [2, 2], [0, 5]], dtype=float)
        with self.assertRaises(ValueError):
            warp.homography(src, src * 2)


class WarpTest(unittest.TestCase):
    def test_identity_warp_returns_same_image(self):
        img = np.random.default_rng(1).uniform(0, 255, (30, 40)).astype(np.float32)
        out = warp.warp_perspective(img, np.eye(3), img.shape)
        np.testing.assert_allclose(out, img, atol=1e-4)

    def test_bilinear_interpolates_between_pixels(self):
        img = np.array([[0, 100], [200, 300]], dtype=np.float32)
        v = warp.bilinear_sample(img, np.array([0.5, 0.25]), np.array([0.5, 0.0]))
        np.testing.assert_allclose(v, [150, 25])
        outside = warp.bilinear_sample(img, np.array([-1.0]), np.array([0.0]), fill=-7)
        self.assertEqual(float(outside[0]), -7)

    def test_four_point_transform_undoes_a_projection(self):
        page = synth.render_page(200, 260, seed=3)
        corners = np.array([[60, 40], [250, 70], [230, 330], [40, 300]], dtype=float)
        src = np.array([[0, 0], [199, 0], [199, 259], [0, 259]], dtype=float)
        photo = warp.warp_perspective(page, warp.homography(src, corners), (380, 300), fill=0)
        flat = warp.four_point_transform(photo, corners, size=(260, 200))
        inner = (slice(4, -4), slice(4, -4))
        corr = np.corrcoef(flat[inner].ravel(), page[inner].ravel())[0, 1]
        self.assertGreater(corr, 0.9)
        # resampled twice, so not exact: but well under the error of a 1 px shift (~22)
        self.assertLess(float(np.abs(flat[inner] - page[inner]).mean()), 12.0)

    def test_output_size_is_the_longer_of_opposite_sides(self):
        c = np.array([[0, 0], [100, 0], [90, 50], [10, 50]], dtype=float)
        self.assertEqual(warp.output_size(c), (52, 101))  # 51 and 100 px apart, +1 each


class AspectTest(unittest.TestCase):
    """Zhang & He: recover the page's real width/height from perspective."""

    def setUp(self):
        self.size = (900, 1200)
        self.f = 0.8 * 1200

    def test_recovers_aspect_and_focal_length_for_tilted_pages(self):
        for seed in range(12):
            rng = np.random.default_rng(seed)
            c = synth.camera_corners(rng, self.size, 0.7727, focal=self.f, max_tilt=35)
            ratio, f, measured = warp.true_aspect(c, self.size)
            if not measured:
                continue
            self.assertAlmostEqual(ratio, 0.7727, delta=0.002, msg=f"seed {seed}")
            self.assertAlmostEqual(f, self.f, delta=1.0)

    def test_beats_the_side_length_rule(self):
        worst_true = worst_sides = 0.0
        for seed in range(30):
            rng = np.random.default_rng(seed)
            c = synth.camera_corners(rng, self.size, 0.7727, focal=self.f)
            oh, ow = warp.output_size(c)
            worst_sides = max(worst_sides, abs((ow / oh) / 0.7727 - 1))
            worst_true = max(worst_true, abs(warp.true_aspect(c, self.size)[0] / 0.7727 - 1))
        self.assertLess(worst_true, 0.01)
        self.assertGreater(worst_sides, 0.15)

    def test_head_on_photo_falls_back_and_keeps_proportions(self):
        # no perspective at all: f is unmeasurable, the ratio is the 2-D one
        c = np.array([[400, 200], [800, 200], [800, 700], [400, 700]], dtype=float)
        ratio, f, measured = warp.true_aspect(c, self.size)
        self.assertFalse(measured)
        self.assertAlmostEqual(ratio, 400 / 500)

    def test_tilt_about_one_axis_uses_the_focal_prior(self):
        # pure tilt about x: the top and bottom sides stay parallel, so f is
        # noise; with the right focal supplied, the ratio is right.
        # Project a page rotated 30 degrees about x by hand.
        a = np.radians(30)
        base = np.array([[-0.38635, -0.5, 0], [0.38635, -0.5, 0], [0.38635, 0.5, 0], [-0.38635, 0.5, 0]])
        r = np.array([[1, 0, 0], [0, np.cos(a), -np.sin(a)], [0, np.sin(a), np.cos(a)]])
        pts = base @ r.T + [0.05, 0.02, 1.6]
        c = self.f * pts[:, :2] / pts[:, 2:3] + [599.5, 449.5]
        ratio, f, measured = warp.true_aspect(c, self.size, focal=self.f)
        self.assertFalse(measured)
        self.assertEqual(f, self.f)
        self.assertAlmostEqual(ratio, 0.7727, delta=0.003)


if __name__ == "__main__":
    unittest.main()
