import unittest
from types import SimpleNamespace

import numpy as np

import world
from pano import canvas
from pano.image import sample
from pano.stitch import StitchError, compose, crop, prepare, stitch


def compare(panorama, real, seed=0):
    """Average difference between a panorama and the world it was photographed in."""
    c0, r0 = panorama.cameras[0], real[panorama.members[0]]
    sizes = [world.SIZE] * len(panorama.members)
    target = canvas.make_canvas(panorama.cameras, sizes, panorama.kind, float(np.median([c.f for c in panorama.cameras])), 32)
    assert (target.height, target.width) == panorama.mask.shape
    d = target.directions(np.arange(target.width), np.arange(target.height)) @ c0.R.T @ r0.R
    sphere = world.sphere(seed)
    h, w = sphere.shape[:2]
    u = (np.arctan2(d[..., 0], d[..., 2]) / (2 * np.pi) + 0.5) * w - 0.5
    v = (np.arctan2(d[..., 1], np.hypot(d[..., 0], d[..., 2])) / np.pi + 0.5) * h - 0.5
    return np.abs(sample(sphere, u, v) - panorama.image)[panorama.mask].mean()


class Stitching(unittest.TestCase):
    def test_unsorted_photos_with_different_exposure(self):
        photos, real = world.take([(60, 2, 1), (0, -3, 2), (90, 1, -2), (30, 3, 0)], exposures=[0.8, 1.25, 1, 1.1],
                                  noise=0.01)
        (p,), alone, misfits = stitch(photos)
        self.assertEqual((p.members, alone, misfits, p.kind), ([0, 1, 2, 3], [], [], "sphere"))
        self.assertLess(world.worst_turn(p.cameras, real), 0.5)
        for c, r in zip(p.cameras, real):
            self.assertAlmostEqual(c.f / r.f, 1, delta=0.01)
        relative = p.gains.mean(axis=1) * [0.8, 1.25, 1, 1.1]
        np.testing.assert_allclose(relative / relative.mean(), 1, atol=0.03)
        self.assertLess(p.miss, 1)

    def test_exposure_is_corrected_in_light_not_in_pixel_values(self):
        photos, real = world.take([(0,), (20,)], exposures=[0.7, 1 / 0.7])
        (p,), _, _ = stitch(photos, kind="sphere")
        self.assertLess(compare(p, real), 0.025)

    def test_burnt_out_areas_do_not_count_as_brightness(self):
        photos, _ = world.take([(0,), (18,)], exposures=[1, 3])
        self.assertGreater((photos[1] == 255).mean(), 0.1)
        (p,), _, _ = stitch(photos)
        np.testing.assert_allclose(p.gains[0] / p.gains[1], 3, rtol=0.05)

    def test_a_burnt_out_place_is_taken_from_another_photo(self):
        real = [world.Camera(460, world.aim(a)) for a in (-4, 4)]
        good, burnt = np.full((360, 480, 3), 120, np.uint8), np.full((360, 480, 3), 120, np.uint8)
        burnt[:180] = 255
        good[:180] = (90, 120, 200)
        image, mask, *_ = compose([prepare(good), prepare(burnt)], real, "sphere")
        middle = image.shape[1] // 2
        np.testing.assert_allclose(image[60, middle - 100:middle + 140:40] * 255, [[90, 120, 200]] * 6, atol=8)

    def test_a_full_circle_is_closed_and_looks_like_the_world(self):
        photos, real = world.take([(k * 36, 4 * (-1) ** k, k % 3) for k in range(10)], fov=60)
        (p,), _, _ = stitch(photos)
        self.assertTrue(p.closed)
        self.assertEqual(p.image.shape[1] % 32, 0)
        self.assertLess(world.worst_turn(p.cameras, real), 0.1)
        self.assertLess(compare(p, real), 0.03)
        # the join between the last and the first column looks like any other pair of columns
        both = p.mask[:, 0] & p.mask[:, -1]
        join = np.abs(p.image[both, 0] - p.image[both, -1]).mean()
        others = np.abs(np.diff(p.image, axis=1))[p.mask[:, 1:] & p.mask[:, :-1]].mean()
        self.assertLess(join, 2 * others)

    def test_straight_up(self):
        photos, real = world.take([(k * 60, 62, 0) for k in range(6)] + [(10, 90, 0)], fov=70, seed=1)
        (p,), _, _ = stitch(photos, kind="sphere")
        self.assertEqual(len(p.members), 7)
        self.assertTrue(p.closed)
        self.assertLess(world.worst_turn(p.cameras, real), 0.3)
        self.assertTrue(p.mask[0].all())         # the sky has no hole

    def test_two_scenes_and_a_stranger(self):
        a, _ = world.take([(0,), (22,)], seed=0)
        b, _ = world.take([(0,), (20,), (40,)], seed=1)
        c, _ = world.take([(0,)], seed=2)
        panoramas, alone, _ = stitch([a[0], b[0], c[0], b[1], a[1], b[2]])
        self.assertEqual([p.members for p in panoramas], [[1, 3, 5], [0, 4]])
        self.assertEqual(alone, [2])

    def test_order_does_not_matter(self):
        photos, _ = world.take([(0,), (25,), (50,)])
        (p,), _, _ = stitch(photos)
        (q,), _, _ = stitch(photos[::-1])
        self.assertLess(world.worst_turn(p.cameras, q.cameras[::-1]), 0.3)

    def test_photos_that_do_not_belong_to_one_spot(self):
        # the same painting seen from two sides: a fine matrix, but no turn of a camera does this
        rng = np.random.default_rng(3)
        picture = (world.sphere()[500:900, 500:1000] * 255).astype(np.uint8)
        y, x = np.mgrid[0:400, 0:500].astype(float)
        w = 1 + 0.0009 * (x - 250)
        side = sample(picture, 250 + (x - 250) / w * 1.1, 200 + (y - 200) / w * 0.75)
        panoramas, alone, misfits = stitch([picture, np.round(side).astype(np.uint8)])
        self.assertEqual((panoramas, alone, misfits), ([], [], [[0, 1]]))

    def test_odd_input(self):
        (a, b), _ = world.take([(0,), (20,)])
        plain = np.full((300, 300, 3), 128, np.uint8)
        dot = np.zeros((1, 1, 3), np.uint8)
        (p,), alone, _ = stitch([plain, a, dot, b])
        self.assertEqual((p.members, alone), ([1, 3], [0, 2]))
        (p,), _, _ = stitch([a, a.copy()])        # the same photo twice
        self.assertEqual(p.members, [0, 1])
        self.assertLess(np.abs(p.view[0] - p.view[1] * 4 / 3), 0.3)

    def test_large_photos_are_matched_small_and_drawn_large(self):
        photos, real = world.take([(0,), (22,)], size=(1401, 1003))
        (p,), _, _ = stitch(photos)
        self.assertLess(world.worst_turn(p.cameras, real), 0.3)
        self.assertAlmostEqual(p.cameras[0].f / real[0].f, 1, delta=0.02)
        self.assertGreater(p.image.shape[1], 1900)

    def test_photos_of_different_sizes(self):
        a, real = world.take([(0,)], size=(1200, 900))
        b, _ = world.take([(22,)], size=(480, 360))
        (p,), _, _ = stitch(a + b)
        self.assertAlmostEqual(p.cameras[0].f / p.cameras[1].f, 2.5, delta=0.05)

    def test_width_limit(self):
        photos, real = world.take([(k * 45,) for k in range(8)], fov=60, size=(160, 120))
        shots = [prepare(p) for p in photos]
        for limit in range(600, 664, 5):        # the width of a closed circle moves in steps of 32
            width = compose(shots, real, "sphere", limit, even_out=False)[0].shape[1]
            self.assertLessEqual(width, limit)
            self.assertGreater(width, limit - 64)

    def test_the_border_runs_halfway_between_two_photos(self):
        real = [world.Camera(460, world.aim(a)) for a in (-10, 10)]
        photos = [np.full((360, 480, 3), v, np.uint8) for v in (60, 180)]
        for order in (1, -1):
            image, *_ = compose([prepare(p) for p in photos[::order]], real[::order], "sphere", even_out=False)
            row = image[image.shape[0] // 2, :, 0] * 255
            self.assertAlmostEqual(row[len(row) // 2], 120, delta=6)
            np.testing.assert_allclose(row[[5, -5]], [60, 180], atol=4)

    def test_fine_patterns_are_averaged_when_drawn_small(self):
        y, x = np.mgrid[0:600, 0:800]
        board = np.repeat(((x // 2 + y // 2) % 2 * 255).astype(np.uint8)[..., None], 3, axis=2)
        image, mask, *_ = compose([prepare(board)], [world.Camera(800, np.eye(3))], "flat", 90, even_out=False)
        self.assertLess(image[5:-5, 5:-5].std(), 0.06)

    def test_no_dark_fringes(self):
        photos, _ = world.take([(0,), (22,)], fov=50)
        bright = [np.maximum(p, 150) for p in photos]
        (p,), _, _ = stitch(bright, even_out=False)
        self.assertGreater(p.image[p.mask].min(), 0.5)

    def test_flat_refuses_very_wide_views(self):
        photos, real = world.take([(a,) for a in range(0, 200, 30)])
        with self.assertRaises(StitchError):
            compose([prepare(p) for p in photos], real, "flat")

    def test_crop_has_no_empty_corner(self):
        photos, _ = world.take([(0, 0, 8), (25, 5, -5)])
        (p,), _, _ = stitch(photos)
        left, top, right, bottom = crop(p)
        self.assertTrue(p.mask[top:bottom, left:right].all())
        self.assertGreater((right - left) * (bottom - top), 0.5 * p.mask.sum())

    def test_crop_sees_small_holes_in_big_pictures(self):
        mask = np.ones((700, 2100), bool)
        mask[333, 1001] = False
        left, top, right, bottom = crop(SimpleNamespace(mask=mask))
        self.assertTrue(mask[top:bottom, left:right].all())
        self.assertGreater((right - left) * (bottom - top), 700 * 1050)


if __name__ == "__main__":
    unittest.main()
