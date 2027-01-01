import unittest

import numpy as np

import world
from pano import camera, homography
from pano.camera import Camera, Link


def view_matrix(i, j):
    """Carries points of photo i onto photo j."""
    ki, kj = np.diag([i.f, i.f, 1]), np.diag([j.f, j.f, 1])
    return kj @ j.R @ i.R.T @ np.linalg.inv(ki)


def made_up_links(cameras, size, rng, noise=0.3, wrong=0.0, count=80):
    links = []
    for i in range(len(cameras)):
        for j in range(i + 1, len(cameras)):
            a = rng.uniform(-0.5, 0.5, (count, 2)) * size
            h = view_matrix(cameras[i], cameras[j])
            b = homography.apply(h, a)
            seen = (np.abs(b) < np.array(size) / 2).all(axis=1)
            if seen.sum() < 12:
                continue
            a, b = a[seen], b[seen] + rng.normal(0, noise, (seen.sum(), 2))
            bad = rng.random(len(b)) < wrong
            b[bad] += rng.uniform(-40, 40, (bad.sum(), 2))
            links.append(Link(i, j, h, a, b))
    return links


class Homographies(unittest.TestCase):
    def setUp(self):
        self.rng = np.random.default_rng(5)
        self.h = view_matrix(Camera(500, world.aim(0)), Camera(520, world.aim(20, 5, 10)))
        self.a = self.rng.uniform(-200, 200, (200, 2))
        self.b = homography.apply(self.h, self.a)

    def test_exact_points_give_the_exact_matrix(self):
        for h in (homography.fit(self.a, self.b), homography.fit(self.a[:4], self.b[:4]),
                  homography.fit_fours(self.a[None, :4], self.b[None, :4])[0]):
            np.testing.assert_allclose(h / h[2, 2], self.h / self.h[2, 2], rtol=1e-6, atol=1e-9)

    def test_ransac_finds_the_right_pairs_among_70_percent_wrong_ones(self):
        b = self.b + self.rng.normal(0, 0.5, self.b.shape)
        b[60:] = self.rng.uniform(-240, 240, (140, 2))
        h, good = homography.ransac(self.a, b)
        self.assertGreaterEqual(good[:60].sum(), 58)
        self.assertLessEqual(good[60:].sum(), 2)
        self.assertLess(np.linalg.norm(homography.apply(h, self.a) - self.b, axis=1).max(), 1.0)
        self.assertAlmostEqual(np.linalg.det(h), 1)

    def test_all_right_pairs_help_to_place_the_matrix(self):
        off = []
        for seed in range(60):
            b = self.b + self.rng.normal(0, 1, self.b.shape)
            b[120:] = self.rng.uniform(-240, 240, (80, 2))
            h, _ = homography.ransac(self.a, b, seed=seed)
            best = homography.fit(self.a[:120], b[:120])      # what you'd get if you knew which pairs are right
            off.append([np.linalg.norm(homography.apply(m, self.a) - self.b, axis=1).mean() for m in (h, best)])
        found, best = np.mean(off, axis=0)
        self.assertLess(found, 1.1 * best)

    def test_noise_is_not_believed(self):
        believed = 0
        for _ in range(30):
            a, b = self.rng.uniform(-240, 240, (2, 60, 2))
            h, good = homography.ransac(a, b, tries=1000)
            believed += homography.believable(h, a, b, good, (480, 480), (480, 480))
        self.assertEqual(believed, 0)

    def test_belief_compares_with_the_matches_inside_the_overlap(self):
        a = self.rng.uniform(-100, 100, (100, 2))
        good = np.arange(100) < 39
        self.assertTrue(homography.believable(np.eye(3), a, a, good, (200, 200), (200, 200)))
        good[38] = False
        self.assertFalse(homography.believable(np.eye(3), a, a, good, (200, 200), (200, 200)))
        # matches outside the overlap say nothing against it
        far = np.concatenate([a, self.rng.uniform(1000, 2000, (200, 2))])
        good = np.arange(300) < 39
        self.assertTrue(homography.believable(np.eye(3), far, far, good, (200, 200), (200, 200)))

    def test_degenerate_input(self):
        line = np.stack([np.arange(50.0), np.arange(50.0) * 2], axis=1) * 4
        self.assertIsNone(homography.ransac(line, line, tries=500)[0])
        self.assertIsNone(homography.ransac(line[:3], line[:3])[0])
        same = np.zeros((20, 2))
        self.assertIsNone(homography.ransac(same, same, tries=500)[0])

    def test_mirrored_scenes_are_refused(self):
        self.assertIsNone(homography.ransac(self.a, self.a * [-1, 1], tries=1000)[0])


class Cameras(unittest.TestCase):
    def setUp(self):
        self.rng = np.random.default_rng(6)
        self.size = (480, 360)

    def test_rotations(self):
        quarter = camera.rotation([0, np.pi / 2, 0])
        np.testing.assert_allclose(quarter @ [0, 0, 1], [1, 0, 0], atol=1e-12)
        for _ in range(50):
            r = camera.rotation(self.rng.normal(size=3))
            np.testing.assert_allclose(r @ r.T, np.eye(3), atol=1e-12)
            np.testing.assert_allclose(camera.nearest_rotation(r + self.rng.normal(0, 1e-9, (3, 3))), r, atol=1e-7)
        self.assertAlmostEqual(np.linalg.det(camera.nearest_rotation(-np.eye(3))), 1)

    def test_derivatives_match_small_steps(self):
        a, b = Camera(400, world.aim(10, 5, 3)), Camera(450, world.aim(-15, -4, 8))
        points = self.rng.uniform(-150, 150, (20, 2))
        _, d_a, d_b = camera.predict(a, b, points)

        def nudge(c, k, e):
            s = np.zeros(4)
            s[k] = e
            return Camera(c.f * np.exp(s[3]), camera.rotation(s[:3]) @ c.R)
        for k in range(4):
            e = 1e-5
            along_a = (camera.predict(nudge(a, k, e), b, points)[0] - camera.predict(nudge(a, k, -e), b, points)[0])
            along_b = (camera.predict(a, nudge(b, k, e), points)[0] - camera.predict(a, nudge(b, k, -e), points)[0])
            np.testing.assert_allclose(along_a / (2 * e), d_a[:, :, k], rtol=1e-5, atol=1e-3)
            np.testing.assert_allclose(along_b / (2 * e), d_b[:, :, k], rtol=1e-5, atol=1e-3)

    def test_focal_length_from_matrices(self):
        for f in (250, 480, 1500):
            cams = [Camera(f, world.aim(x, x / 7, x / 9)) for x in (0, 8, 15)]
            links = made_up_links(cams, self.size, self.rng)
            self.assertAlmostEqual(camera.guess_focal(links, 480) / f, 1, delta=0.01)

    def test_random_rigs_are_recovered(self):
        for trial in range(12):
            f = self.rng.uniform(300, 900)
            step = np.degrees(2 * np.arctan(240 / f)) * 0.55
            cams = [Camera(f * np.exp(self.rng.normal(0, 0.03)), world.aim(k * step, *self.rng.normal(0, 4, 2)))
                    for k in range(4)]
            links = made_up_links(cams, self.size, self.rng, wrong=0.05)
            found, _ = camera.solve(4, links, 480)
            # noise moves the best answer a little away from the truth, so the truth must not fit better
            cost = camera._equations(found, links, 2.0)[2]
            self.assertLessEqual(cost, camera._equations(cams, links, 2.0)[2] * 1.0001, f"trial {trial}")
            self.assertLess(world.worst_turn(found, cams), 2)
            self.assertLess(np.median(camera.misses(found, links)), 1)
            for c, r in zip(found, cams):
                self.assertAlmostEqual(c.f / r.f, 1, delta=0.04)

    def test_long_lenses(self):
        # with these, a start at the wrong zoom gets stuck more often than not
        for f in (3000, 4500, 6000):
            fov = np.degrees(2 * np.arctan(240 / f))
            cams = [Camera(f, world.aim(k * fov * 0.55, *self.rng.normal(0, fov / 10, 2))) for k in range(7)]
            links = made_up_links(cams, self.size, self.rng, noise=0.5, count=150)
            for link in links:
                link.H = homography.fit(link.a, link.b)
            found, _ = camera.solve(7, links, 480)
            truth = camera._equations(cams, links, 2.0)[2]
            self.assertLess(camera._equations(found, links, 2.0)[2], truth * 1.01)

    def test_a_link_that_contradicts_the_others_is_dropped(self):
        cams = [Camera(400, world.aim(k * 25, 3 * (-1) ** k)) for k in range(5)]
        for count, pair in ((30, (0, 3)), (60, (0, 4)), (90, (1, 4))):
            links = made_up_links(cams, self.size, self.rng)
            a = self.rng.uniform(-150, 150, (count, 2))
            h = view_matrix(cams[0], Camera(400, world.aim(30, 10, 20)))
            wrong = Link(*pair, h, a, homography.apply(h, a))
            found, used = camera.solve(5, links + [wrong], 480)
            self.assertFalse(any(l is wrong for l in used))
            self.assertEqual(len(used), len(links))
            self.assertLess(world.worst_turn(found, cams), 0.5)

    def test_a_bad_link_is_kept_if_it_is_the_only_one(self):
        a = self.rng.uniform(-200, 200, (50, 2))
        b = a * [1, 0.3]
        _, used = camera.solve(2, [Link(0, 1, homography.fit(a, b), a, b)], 480)
        self.assertEqual(len(used), 1)

    def test_a_full_circle_closes(self):
        cams = [Camera(400, world.aim(k * 36, *self.rng.normal(0, 3, 2))) for k in range(10)]
        links = made_up_links(cams, self.size, self.rng)
        self.assertTrue(any({l.i, l.j} == {0, 9} for l in links))
        found, _ = camera.solve(10, links, 480)
        self.assertLess(world.worst_turn(found, cams), 0.2)
        # only a full circle fixes the focal length this sharply: the turns have to add up to 360 degrees
        self.assertLess(max(abs(c.f / 400 - 1) for c in found), 0.003)

    def test_the_first_guess_follows_the_strongest_links(self):
        cams = [Camera(400, world.aim(a)) for a in (0, 20, 40)]
        h = [view_matrix(cams[i], cams[j]) for i, j in ((0, 1), (1, 2))]
        p = np.zeros((90, 2))
        links = [Link(0, 2, view_matrix(cams[0], Camera(400, world.aim(90))), p[:10], p[:10]),     # a wrong one
                 Link(0, 1, h[0], p[:50], p[:50]), Link(1, 2, h[1], p, p)]
        self.assertLess(world.worst_turn(camera.first_guess(3, links, 400), cams), 1e-4)

    def test_zooms_stay_together_when_the_matches_say_little(self):
        cams = [Camera(400, world.aim(0)), Camera(400, world.aim(20))]
        apart = []
        for _ in range(40):
            a = self.rng.uniform(-1, 1, (12, 2)) + [60, 0]
            b = homography.apply(view_matrix(*cams), a) + self.rng.normal(0, 1, a.shape)
            start = [Camera(f, c.R) for c, f in zip(cams, (400, 560))]
            found = camera.adjust(start, [Link(0, 1, None, a, b)])
            apart.append(abs(np.log(found[0].f / found[1].f)))
        self.assertLess(np.median(apart), 0.33)     # about 0.2; without the pull it is about 0.5

    def test_few_steps_are_enough(self):
        cams = [Camera(400, world.aim(k * 36)) for k in range(10)]
        links = made_up_links(cams, self.size, self.rng)
        start = camera.first_guess(10, links, 480)
        few, many = (camera._equations(camera.adjust(start, links, steps=n), links, 2.0)[2] for n in (12, 200))
        self.assertLess(few, many * 1.001)

    def test_straighten_without_a_middle(self):
        for angles in ([(0,), (90,), (180,), (270,)], [(30,), (210,)], [(0, 90), (40, 90)]):
            cams = [Camera(400, world.aim(*a)) for a in angles]
            for c in camera.straighten(cams):
                np.testing.assert_allclose(c.R @ c.R.T, np.eye(3), atol=1e-9)
        np.testing.assert_allclose(camera.straighten([Camera(4, world.aim(a)) for a in (30, 210)])[0].R,
                                   np.eye(3), atol=1e-9)

    def test_groups(self):
        link = lambda i, j: Link(i, j, None, None, None)
        self.assertEqual(camera.groups(7, [link(4, 6), link(1, 4), link(0, 2)]), [[1, 4, 6], [0, 2], [3], [5]])

    def test_the_horizon_is_levelled(self):
        for angles in ([(0, 12, 0), (30, 15, 0), (60, 9, 0)], [(k * 45, 3, 0) for k in range(8)]):
            real = [Camera(400, world.aim(*a)) for a in angles]
            tilted = camera.rotation(self.rng.normal(size=3))
            found = camera.straighten([Camera(c.f, c.R @ tilted.T) for c in real])
            for c, (_, pitch, _) in zip(found, angles):
                self.assertAlmostEqual(c.R[0, 1], 0, delta=0.02)                       # right is level
                self.assertAlmostEqual(np.degrees(np.arcsin(-c.R[2, 1])), pitch, delta=1)  # and up is up
            self.assertLess(world.worst_turn(found, real), 1e-5)

    def test_photos_above_each_other_stay_upright(self):
        for angles in ([(0, -30, 0), (0.1, 20, 0)], [(0, 5, 0), (0, 25, 0), (0, 50, 0)]):
            tilted = camera.rotation(self.rng.normal(size=3))
            found = camera.straighten([Camera(400, world.aim(*a) @ tilted.T) for a in angles])
            pitches = [np.degrees(np.arcsin(-c.R[2, 1])) for c in found]
            for c in found:
                self.assertAlmostEqual(c.R[0, 1], 0, delta=0.01)
            # how far up they really looked can't be known, but the order and the steps can
            np.testing.assert_allclose(np.diff(pitches), np.diff([a[1] for a in angles]), atol=0.1)
            self.assertLess(abs(np.mean(pitches)), 5)

    def test_the_photos_are_centred(self):
        found = camera.straighten([Camera(400, world.aim(a)) for a in (100, 120, 140)])
        np.testing.assert_allclose(found[1].R, np.eye(3), atol=1e-9)


if __name__ == "__main__":
    unittest.main()
