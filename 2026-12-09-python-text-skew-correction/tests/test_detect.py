import unittest

import numpy as np

from deskew import binarize, deskew, detect_skew, skew_by_projection_profile
from deskew.synth import add_speckle, skewed, text_page


class DetectTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.page = text_page()

    def test_both_methods_recover_known_angles(self):
        # The pages are rotated by Pillow, which shares no code with ours.
        for angle in [-44.0, -31.5, -12.0, -3.3, -0.4, 0.0, 0.7, 2.5, 8.0, 19.9, 37.0, 44.0]:
            img = skewed(self.page, angle)
            for method, tol in [("rect", 0.35), ("profile", 0.15)]:
                got = detect_skew(img, method)
                self.assertAlmostEqual(got, angle, delta=tol, msg=f"{method} at {angle}°")

    def test_straightened_text_is_level(self):
        img = skewed(self.page, 9.0)
        fixed, angle = deskew(img)
        self.assertAlmostEqual(angle, 9.0, delta=0.15)
        self.assertAlmostEqual(detect_skew(fixed), 0.0, delta=0.15)
        self.assertGreater(fixed.shape[1], img.shape[1] * 0.9)

    def test_one_speck_of_dust_breaks_the_box_but_not_the_profile(self):
        img = skewed(self.page, 4.0, pad=60)
        img[2:5, 2:5] = 0                              # dust in the top-left corner
        img[-5:-2, img.shape[1] // 2:img.shape[1] // 2 + 3] = 0
        rect = detect_skew(img, "rect")
        prof = detect_skew(img, "profile")
        self.assertGreater(abs(rect - 4.0), 2.0, f"rect unexpectedly survived: {rect}")
        self.assertAlmostEqual(prof, 4.0, delta=0.15)

    def test_profile_tolerates_scattered_speckle(self):
        img = add_speckle(skewed(self.page, -6.0), count=150, seed=2)
        self.assertAlmostEqual(detect_skew(img, "profile"), -6.0, delta=0.2)

    def test_answers_are_modulo_90_unless_you_widen_the_search(self):
        img = skewed(self.page, 60.0)
        self.assertAlmostEqual(detect_skew(img, "rect"), -30.0, delta=0.35)
        mask = binarize(img)
        self.assertAlmostEqual(skew_by_projection_profile(mask, max_angle=90), 60.0, delta=0.15)

    def test_light_text_on_dark(self):
        img = 255 - skewed(self.page, -5.0)
        self.assertAlmostEqual(detect_skew(img, "profile", dark_text=False), -5.0, delta=0.15)
        fixed, _ = deskew(img, dark_text=False)
        self.assertEqual(fixed[0, 0], 0)  # padding matches the dark background

    def test_blank_page_and_bad_method(self):
        blank = np.full((50, 50), 255, np.uint8)
        with self.assertRaises(ValueError):
            detect_skew(blank, "rect")
        with self.assertRaises(ValueError):
            detect_skew(blank, "profile")
        with self.assertRaises(ValueError):
            detect_skew(self.page, "hough")

    def test_large_scan_is_subsampled(self):
        page = text_page(size=60)
        img = skewed(page, 3.0)
        self.assertGreater(int(binarize(img).sum()), 50_000)
        mask = binarize(img)
        self.assertAlmostEqual(skew_by_projection_profile(mask, max_points=20_000), 3.0, delta=0.15)


if __name__ == "__main__":
    unittest.main()
