import unittest

import numpy as np

import world
from pano import blend, canvas
from pano.camera import Camera


class Projections(unittest.TestCase):
    def setUp(self):
        self.rng = np.random.default_rng(7)

    def test_there_and_back(self):
        for kind, most in (("flat", 1.2), ("cylinder", 1.2), ("sphere", 1.5)):
            u, v = self.rng.uniform(-most, most, (2, 200))
            if kind != "flat":
                u = u * 2
            np.testing.assert_allclose(canvas.to_flat(canvas.to_directions(u, v, kind), kind), (u, v), atol=1e-9)

    def test_up_is_up_and_right_is_right(self):
        for kind in ("flat", "cylinder", "sphere"):
            u, v = canvas.to_flat(np.array([0.2, -0.1, 1.0]), kind)     # right and above
            self.assertGreater(u, 0)
            self.assertLess(v, 0)

    def test_outline_holds_every_pixel(self):
        size = (480, 360)
        for _ in range(60):
            cam = Camera(self.rng.uniform(250, 900), world.aim(*self.rng.uniform([-180, -89, -180], [180, 89, 180])))
            p = np.concatenate([self.rng.uniform(-0.5, 0.5, (4000, 2)) * size, np.zeros((1, 2))]) / cam.f
            u, v = canvas.to_flat(np.concatenate([p, np.ones((len(p), 1))], axis=1) @ cam.R, "sphere")
            u0, u1, v0, v1 = canvas.outline(cam, size, "sphere")
            self.assertTrue(((u - u0) % (2 * np.pi) <= u1 - u0 + 2e-3).all())
            self.assertGreaterEqual(v.min(), v0 - 2e-3)
            self.assertLessEqual(v.max(), v1 + 2e-3)

    def test_widest_gap(self):
        start, wide = canvas.widest_gap([(1.0, 2.0), (1.5, 3.0), (-0.5, 0.2)])
        self.assertAlmostEqual(start, 2 * np.pi - 0.5)
        self.assertAlmostEqual(wide, 3.5)
        self.assertEqual(canvas.widest_gap([(k, k + 1.5) for k in range(6)]), (None, 2 * np.pi))
        start, wide = canvas.widest_gap([(3.0, 4.0), (0.0, 2.0)])
        self.assertAlmostEqual(start, 0)
        self.assertAlmostEqual(wide, 4.0)

    def test_the_canvas_fits_and_crosses_the_back(self):
        size = (480, 360)
        cams = [Camera(460, world.aim(a)) for a in (150, 180, 210)]
        c = canvas.make_canvas(cams, [size] * 3, "sphere", 460)
        self.assertFalse(c.closed)
        self.assertAlmostEqual(c.width / 460, np.radians(60) + 2 * np.arctan(240 / 460), delta=0.01)
        firsts = [c.window(cam, size)[0] for cam in cams]
        self.assertEqual(firsts[0], 0)
        self.assertEqual(firsts, sorted(firsts))
        self.assertLessEqual(max(c.window(cam, size)[1] for cam in cams), c.width + 1)

    def test_a_closed_canvas_has_a_width_that_divides(self):
        cams = [Camera(300, world.aim(a)) for a in range(0, 360, 45)]
        c = canvas.make_canvas(cams, [(480, 360)] * 8, "sphere", 301.7, 32)
        self.assertTrue(c.closed)
        self.assertEqual(c.width % 32, 0)
        self.assertAlmostEqual(c.width / c.scale, 2 * np.pi)

    def test_pixels_look_through_their_middle(self):
        for kind in ("flat", "sphere"):
            d = canvas.Canvas(kind, 10, -0.2, -0.1, 4, 2, False).directions(np.arange(4), np.arange(2))
            np.testing.assert_allclose(d[:, ::-1] * [-1, 1, 1], d, atol=1e-12)     # left mirrors right
            np.testing.assert_allclose(d[::-1] * [1, -1, 1], d, atol=1e-12)        # top mirrors bottom

    def test_flat_is_only_chosen_for_narrow_views(self):
        sizes = [(480, 360)] * 2
        self.assertEqual(canvas.choose_kind([Camera(700, world.aim(a)) for a in (-10, 10)], sizes), "flat")
        self.assertEqual(canvas.choose_kind([Camera(700, world.aim(a)) for a in (-40, 40)], sizes), "sphere")
        self.assertEqual(canvas.choose_kind([Camera(700, world.aim(a, 60)) for a in (-5, 5)], sizes), "sphere")
        self.assertEqual(canvas.choose_kind([Camera(2000, world.aim(a, 50)) for a in (-5, 5)], sizes), "sphere")

    def test_nothing_behind_the_camera_is_seen(self):
        x, y, inside = canvas.look_up(Camera(400, np.eye(3)), (480, 360), np.array([[0, 0, 1.0], [0, 0, -1], [0.1, 0, -1]]))
        self.assertEqual(inside.tolist(), [True, False, False])


class Blending(unittest.TestCase):
    def setUp(self):
        self.rng = np.random.default_rng(8)

    def test_pyramid_gives_the_image_back(self):
        for around in (False, True):
            a = self.rng.random((96, 160, 3)).astype(np.float32)
            np.testing.assert_allclose(blend.join(blend.split(a, around), around), a, atol=1e-5)

    def test_plain_areas_stay_plain(self):
        flat = np.full((64, 64, 1), 0.7, np.float32)
        bands = blend.split(flat)
        self.assertLess(max(np.abs(b).max() for b in bands[:-1]), 1e-6)
        np.testing.assert_allclose(bands[-1], 0.7, atol=1e-6)

    def test_expand_is_centred_on_the_kept_pixels(self):
        x = np.tile(np.arange(64, dtype=np.float32)[None, :, None], (64, 1, 1))
        back = blend.expand(blend.reduce(x), x.shape)
        np.testing.assert_allclose(back[8:-8, 8:-8], x[8:-8, 8:-8], atol=1e-4)

    def test_expand_is_smooth(self):
        dot = np.zeros((1, 9, 1), np.float32)
        dot[0, 4] = 1
        np.testing.assert_allclose(blend.expand(dot, (1, 18, 1))[0, 6:12, 0], [0.125, 0.5, 0.75, 0.5, 0.125, 0])

    def blend_two(self, left, right, border, closed=False):
        h, w = left.shape[:2]
        b = blend.Blender(w, h, closed)
        for image, mask in ((left, np.arange(w) < border), (right, np.arange(w) >= border)):
            first, end = np.nonzero(mask)[0][[0, -1]] + [0, 1]
            window, around = b.window(first, end, 0, h)
            columns = np.arange(*window[:2])
            inside = (columns >= 0) & (columns < w) if not closed else np.ones(len(columns), bool)
            m = np.zeros((window[3], len(columns)), bool)
            m[:h, inside] = mask[columns[inside] % w]
            rows = np.minimum(np.arange(window[3]), h - 1)
            b.add(window, around, image[np.ix_(rows, np.clip(columns, 0, w - 1) if not closed else columns % w)], m)
        return b.finish()

    def test_photos_that_agree_are_not_changed(self):
        for closed in (False, True):
            a = self.rng.random((96, 320, 3)).astype(np.float32)
            np.testing.assert_allclose(self.blend_two(a, a, 150, closed), a, atol=2e-3)

    def test_a_brightness_step_becomes_a_slope(self):
        a = np.full((64, 320, 3), 0.4, np.float32)
        out = self.blend_two(a, a + 0.2, 160)
        self.assertLess(np.abs(np.diff(out[32, :, 0])).max(), 0.012)
        np.testing.assert_allclose(out[32, [2, -3], 0], [0.4, 0.6], atol=0.01)

    def test_a_closed_picture_has_no_step_between_the_last_and_first_column(self):
        a = np.full((64, 320, 3), 0.4, np.float32)
        out = self.blend_two(a, a + 0.2, 160, closed=True)
        self.assertLess(abs(out[32, 0, 0] - out[32, -1, 0]), 0.012)

    def test_gains_are_found(self):
        real = np.exp(self.rng.normal(0, 0.4, (4, 3)))
        scene = self.rng.uniform(0.1, 0.5, (5000, 3))
        usable = np.zeros((4, 5000), bool)
        for k in range(4):
            usable[k, k * 1000:k * 1000 + 2000] = True
        light = scene[None] / real[:, None]
        light[1, 1500:1600] = 9        # burnt out and marked as such
        usable[1, 1500:1600] = False
        gains = blend.find_gains(light.astype(np.float32), usable)
        np.testing.assert_allclose(gains / gains[0], real / real[0], rtol=0.01)
        np.testing.assert_allclose(np.log(gains).sum(axis=0), 0, atol=1e-6)

    def test_gains_without_overlap(self):
        np.testing.assert_allclose(blend.find_gains(np.ones((2, 10, 3)), np.zeros((2, 10), bool)), 1)

    def test_largest_rectangle(self):
        for _ in range(200):
            mask = self.rng.random((self.rng.integers(1, 8), self.rng.integers(1, 8))) < 0.7
            h, w = mask.shape
            best = max((y1 - y0) * (x1 - x0) for y0 in range(h) for y1 in range(y0, h + 1)
                       for x0 in range(w) for x1 in range(x0, w + 1) if mask[y0:y1, x0:x1].all())
            x0, y0, x1, y1 = blend.largest_rectangle(mask)
            self.assertEqual((x1 - x0) * (y1 - y0), best)
            self.assertTrue(mask[y0:y1, x0:x1].all())


if __name__ == "__main__":
    unittest.main()
