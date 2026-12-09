import math
import unittest

import numpy as np

from deskew.rotate import rotate


class RotateTest(unittest.TestCase):
    def setUp(self):
        rng = np.random.default_rng(5)
        self.img = rng.integers(0, 256, size=(13, 21), dtype=np.uint8)

    def test_zero_is_identity(self):
        np.testing.assert_array_equal(rotate(self.img, 0), self.img)

    def test_quarter_turns_match_numpy_exactly(self):
        # np.rot90 turns counter-clockwise as the array is displayed.
        np.testing.assert_array_equal(rotate(self.img, 90), np.rot90(self.img, 1))
        np.testing.assert_array_equal(rotate(self.img, 180), np.rot90(self.img, 2))
        np.testing.assert_array_equal(rotate(self.img, -90), np.rot90(self.img, -1))

    def test_expand_fits_the_rotated_bounds(self):
        out = rotate(np.zeros((100, 200), np.uint8), 30)
        c, s = math.cos(math.radians(30)), math.sin(math.radians(30))
        self.assertEqual(out.shape, (math.ceil(200 * s + 100 * c), math.ceil(200 * c + 100 * s)))
        self.assertEqual(rotate(self.img, 30, expand=False).shape, self.img.shape)

    def test_a_dot_moves_counter_clockwise_on_screen(self):
        img = np.full((41, 41), 255, np.uint8)
        img[20, 35] = 0                       # right of centre
        out = rotate(img, 90, expand=False)
        y, x = np.unravel_index(out.argmin(), out.shape)
        self.assertEqual((y, x), (5, 20))     # now above centre

    def test_round_trip_keeps_the_middle(self):
        img = np.zeros((60, 60), np.uint8)
        img[20:40, 15:45] = 200
        back = rotate(rotate(img, 17, fill=0), -17, fill=0)
        h, w = back.shape
        mid = back[(h - 60) // 2:(h - 60) // 2 + 60, (w - 60) // 2:(w - 60) // 2 + 60]
        # Bilinear blurs edges a little. The interior must survive both turns.
        np.testing.assert_array_equal(mid[25:35, 20:40], 200)
        self.assertLess(np.abs(mid.astype(int) - img).mean(), 4)

    def test_corners_are_filled_not_smeared(self):
        out = rotate(np.zeros((20, 20), np.uint8), 45, fill=255)
        self.assertEqual(out[0, 0], 255)
        self.assertEqual(out[out.shape[0] // 2, out.shape[1] // 2], 0)

    def test_rejects_colour(self):
        with self.assertRaises(ValueError):
            rotate(np.zeros((2, 2, 3), np.uint8), 10)


if __name__ == "__main__":
    unittest.main()
