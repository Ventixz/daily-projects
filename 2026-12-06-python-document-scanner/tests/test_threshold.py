import unittest

import numpy as np

from docscan import synth, threshold


class BoxMeanTest(unittest.TestCase):
    def test_matches_brute_force(self):
        img = np.random.default_rng(0).uniform(0, 255, (17, 23)).astype(np.float32)
        out = threshold.box_mean(img, 5)
        p = np.pad(img.astype(np.float64), 2, mode="edge")
        for y in (0, 8, 16):
            for x in (0, 11, 22):
                self.assertAlmostEqual(float(out[y, x]), float(p[y : y + 5, x : x + 5].mean()), places=3)

    def test_rejects_even_block(self):
        with self.assertRaises(ValueError):
            threshold.box_mean(np.zeros((5, 5)), 4)


class LocalThresholdTest(unittest.TestCase):
    def test_uneven_light_beats_a_global_threshold(self):
        """Light falls from 1.0 to 0.3 across the page: shadowed paper ends up
        darker than ink on the bright side, so no single cutoff works."""
        page = synth.render_page(400, 520, seed=2)
        ink = page < 128
        light = np.linspace(1.0, 0.3, page.shape[1], dtype=np.float32)[None, :]
        photo = page * light + np.random.default_rng(0).normal(0, 2, page.shape)

        def f1(pred):
            return 2 * (pred & ink).sum() / (pred.sum() + ink.sum())

        local = ~threshold.threshold_local(photo, 25, 10)
        global_ = photo < threshold.otsu(photo)
        self.assertGreater(f1(local), 0.8)
        self.assertLess(f1(global_), 0.5)
        # and flat paper stays white: hardly any speckles away from the text
        self.assertLess(local[-60:, :].mean(), 0.01)

    def test_otsu_splits_two_levels(self):
        img = np.r_[np.full(500, 40.0), np.full(500, 210.0)]
        t = threshold.otsu(img)
        self.assertTrue(40 <= t < 210)


if __name__ == "__main__":
    unittest.main()
