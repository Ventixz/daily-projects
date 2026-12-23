import os
import subprocess
import sys

import numpy as np
import pytest
from PIL import Image

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
sys.path[:0] = [ROOT, os.path.join(ROOT, "tools")]

import synth  # noqa: E402
from docscan import detect, scan  # noqa: E402
from docscan import geometry as geo  # noqa: E402
from docscan import image as im  # noqa: E402
from docscan.__main__ import main  # noqa: E402

SIZE = (900, 1200)
PAGE = synth.make_page()
PAGE_SIZE = PAGE.shape[1::-1]


def shoot(tilt=(25, -15, 8), page=PAGE, size=SIZE, fill=0.75, **kw):
    h = synth.camera(page.shape[1::-1], size, tilt, fill=fill)
    photo, corners = synth.photograph(page, h, size, **kw)
    return photo, geo.order_corners(corners)


def corner_error(photo, truth):
    return np.linalg.norm(scan.locate(photo) - truth, axis=1).max()


# --- image ---------------------------------------------------------------

def test_gray_weights():
    rgb = np.array([[[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]]], np.uint8)
    assert np.allclose(im.to_gray(rgb), [[76.245, 149.685, 29.07, 255]], atol=1e-2)


def test_blur_keeps_constants_and_spreads_an_impulse_evenly():
    assert np.allclose(im.gaussian_blur(np.full((9, 12), 80, np.float32), 1.5), 80, atol=1e-3)
    dot = np.zeros((31, 31), np.float32)
    dot[15, 15] = 1
    out = im.gaussian_blur(dot, 2)
    assert np.allclose(out, out.T) and np.allclose(out, out[::-1, ::-1])
    assert out.sum() == pytest.approx(1, abs=1e-4)
    assert (out[15] * np.arange(-15, 16) ** 2).sum() / out[15].sum() == pytest.approx(4, rel=0.03)


def test_sobel_on_ramps():
    gx, gy = im.sobel(np.tile(np.arange(10, dtype=np.float32), (8, 1)))
    assert (gx[2:-2, 2:-2] == 8).all() and (gy == 0).all()
    gx, gy = im.sobel(np.tile(np.arange(10, dtype=np.float32), (8, 1)).T)
    assert (gy[2:-2, 2:-2] == 8).all() and (gx == 0).all()


@pytest.mark.parametrize("angle", range(0, 180, 15))
def test_canny_edges_are_thin_at_every_angle(angle):
    y, x = np.mgrid[:80, :80] - 39.7
    a = np.radians(angle)
    img = im.gaussian_blur(np.where(x * np.cos(a) + y * np.sin(a) > 0, 200, 50).astype(np.float32), 1)
    edges = im.canny(img, 75, 200)[5:-5, 5:-5]
    # Per row or column, whichever the edge crosses more steeply. A diagonal is a
    # staircase with up to 2 pixels per step; OpenCV draws it the same way.
    per_line = edges.sum(axis=1 if abs(np.cos(a)) >= abs(np.sin(a)) else 0)
    assert per_line.min() >= 1 and per_line.mean() <= (2 if angle % 90 else 1)
    yy, xx = np.nonzero(edges)
    assert np.abs((xx - 34.7) * np.cos(a) + (yy - 34.7) * np.sin(a)).max() < 1.5


def test_a_perfect_step_gives_one_pixel_not_two():
    img = np.zeros((20, 20), np.float32)
    img[:, 10:] = 200  # the gradient is equally strong in columns 9 and 10
    assert (im.canny(img, 75, 200).sum(axis=1) == 1).all()


def test_hysteresis_needs_a_strong_pixel():
    m = np.zeros((5, 12))
    m[1, 1:5] = 60
    m[2, 5] = 250  # touches the first segment diagonally
    m[3, 8:11] = 60
    out = im.hysteresis(m, 50, 200)
    assert out[1, 1:5].all() and out[2, 5] and not out[3].any()


def flood_labels(mask):
    out, n = np.zeros(mask.shape, int), 0
    for start in zip(*np.nonzero(mask)):
        if out[start]:
            continue
        n += 1
        out[start], todo = n, [start]
        while todo:
            y, x = todo.pop()
            for v in range(max(y - 1, 0), min(y + 2, mask.shape[0])):
                for u in range(max(x - 1, 0), min(x + 2, mask.shape[1])):
                    if mask[v, u] and not out[v, u]:
                        out[v, u] = n
                        todo.append((v, u))
    return out, n


def test_components_match_a_flood_fill():
    rng = np.random.default_rng(3)
    for i in range(150):
        mask = rng.random((rng.integers(1, 25), rng.integers(1, 25))) < rng.uniform(.1, .9)
        got, n = im.label_components(mask)
        want, m = flood_labels(mask)
        assert n == m and ((got > 0) == mask).all()
        assert len({*zip(got[mask].tolist(), want[mask].tolist())}) == n


def test_dilate_and_box_mean_match_the_definition():
    rng = np.random.default_rng(4)
    img = rng.uniform(0, 255, (13, 17))
    mask = img > 235
    for r in (1, 2, 20):
        for y in range(13):
            for x in range(17):
                win = np.s_[max(0, y - r):y + r + 1, max(0, x - r):x + r + 1]
                assert im.box_mean(img, r)[y, x] == pytest.approx(img[win].mean())
                assert im.dilate(mask, r)[y, x] == mask[win].any()


def test_box_mean_stays_exact_on_a_big_image():
    assert np.abs(im.box_mean(np.full((3000, 4000), 201.3, np.float32), 9) - 201.3).max() < 1e-3


def test_bilinear():
    img = np.array([[0, 10], [20, 30]], np.float32)
    x, y = np.array([0, .5, 1, -5, 9]), np.array([0, .5, .25, 0, 9])
    assert np.allclose(im.bilinear(img, x, y), [0, 15, 15, 0, 30])
    assert im.bilinear(np.full((1, 1), 7.0), np.array([3.0]), np.array([0.0])) == 7


def test_adaptive_threshold_beats_shadow():
    gray = np.tile(np.linspace(230, 70, 300), (60, 1))
    ink = np.zeros(gray.shape, bool)
    ink[20:40, 10::25] = True
    gray[ink] *= 0.55
    assert ((im.adaptive_threshold(gray, 10, 0.2) == 0) == ink).all()
    # No single threshold can do that: paper in the dark is darker than ink in the light.
    assert gray[ink].max() > gray[~ink].min()


def test_adaptive_threshold_ignores_a_faint_smudge():
    gray = np.full((60, 60), 230.0)
    gray[25:35, 25:35] *= 0.9
    assert (im.adaptive_threshold(gray, 10, 0.2) == 255).all()


# --- geometry ------------------------------------------------------------

def test_hull():
    rng = np.random.default_rng(5)
    square = [[0, 0], [10, 0], [10, 10], [0, 10]]
    pts = np.vstack([rng.uniform(0, 10, (100, 2)), square, [[5, 0], [10, 5]]])
    hull = geo.convex_hull(pts)
    assert {tuple(p) for p in hull} == {tuple(map(float, p)) for p in square}


def test_hull_to_quad_restores_cut_corners():
    c = np.array([[0, 0], [100, 5], [95, 80], [-5, 70]], float)
    nxt, prv = np.roll(c, -1, 0), np.roll(c, 1, 0)
    cut = np.stack([c + (prv - c) * 0.1, c + (nxt - c) * 0.15], axis=1).reshape(-1, 2)
    for start in range(8):
        out = geo.hull_to_quad(geo.convex_hull(np.roll(cut, start, axis=0)))
        assert out.shape == (4, 2)
        assert np.linalg.norm(out[:, None] - c, axis=2).min(axis=0).max() < 1e-9


def test_hull_to_quad_always_encloses_the_hull():
    rng = np.random.default_rng(11)
    for _ in range(2000):
        hull = geo.convex_hull(rng.normal(size=(rng.integers(5, 13), 2)))
        quad = geo.hull_to_quad(hull)
        if len(quad) != 4:
            continue  # nothing left that can be dropped
        for a, b in zip(quad, np.roll(quad, -1, axis=0)):
            assert (geo._cross(b - a, hull - a) >= -1e-6).all()


def test_order_corners_for_any_input_order():
    q = np.array([[10, 12], [90, 5], [100, 80], [3, 95]], float)
    rng = np.random.default_rng(7)
    for _ in range(24):
        assert (geo.order_corners(rng.permutation(q)) == q).all()


def test_order_corners_where_the_sum_and_difference_trick_fails():
    # Smallest/largest x+y and y-x, the tutorial's method, pick one corner twice here.
    q = np.array([[112, 521], [402, 269], [734, 666], [497, 935]], float)  # turned 41 degrees
    s, d = q.sum(1), np.diff(q, axis=1)[:, 0]
    assert len({s.argmin(), s.argmax(), d.argmin(), d.argmax()}) < 4
    got = geo.order_corners(q)
    assert len(np.unique(got, axis=0)) == 4 and geo.is_convex_quad(got)


def test_convexity():
    sq = [[0, 0], [10, 0], [10, 10], [0, 10]]
    assert geo.is_convex_quad(sq) and geo.is_convex_quad(sq[::-1])
    for bad in ([[0, 0], [10, 10], [10, 0], [0, 10]],     # bow-tie
                [[0, 0], [10, 0], [2, 2], [0, 10]],       # dented
                [[0, 0], [5, 0], [10, 0], [0, 10]],       # a triangle, really
                [[0, 0], [0, 0], [10, 10], [0, 10]],
                [[0, 0], [np.nan, 0], [10, 10], [0, 10]]):
        assert not geo.is_convex_quad(bad)


def test_homography_recovers_a_known_matrix():
    rng = np.random.default_rng(8)
    for _ in range(50):
        h = np.array([[1, .2, 300], [-.1, 1.3, 50], [1e-4, -2e-4, 1]]) * rng.uniform(.7, 1.3, (3, 3))
        h /= h[2, 2]
        src = np.array([[0, 0], [1000, 0], [1000, 1400], [0, 1400]]) + rng.uniform(-50, 50, (4, 2))
        got = geo.homography(src, geo.apply_homography(h, src))
        more = rng.uniform(0, 1000, (20, 2))
        assert np.allclose(geo.apply_homography(got, more), geo.apply_homography(h, more), atol=1e-6)


@pytest.mark.parametrize("focal", [0.7, 1.1, 2.0])
def test_true_aspect_is_exact_for_exact_corners(focal):
    for tilt in [(25, -15, 8), (-30, 20, -25), (35, 30, 0)]:
        h = synth.camera(PAGE_SIZE, SIZE, tilt, focal=focal)
        q = geo.order_corners(geo.apply_homography(h, synth.page_outline(PAGE_SIZE)))
        assert geo.true_aspect(q, SIZE) == pytest.approx(PAGE_SIZE[0] / PAGE_SIZE[1], rel=1e-6)


def test_true_aspect_gives_up_when_the_photo_cannot_tell():
    for tilt in [(0, 0, 10), (30, 0, 0), (0, 30, 0)]:
        q = geo.apply_homography(synth.camera(PAGE_SIZE, SIZE, tilt), synth.page_outline(PAGE_SIZE))
        assert geo.true_aspect(geo.order_corners(q), SIZE) is None


# --- detection -----------------------------------------------------------

@pytest.mark.parametrize("tilt", [(0, 0, 0), (25, -15, 8), (-35, 10, 30), (10, 35, -40), (30, 30, 45)])
def test_finds_corners_to_a_pixel(tilt):
    assert corner_error(*shoot(tilt)) < 1


@pytest.mark.parametrize("kw", [
    dict(desk=(205, 200, 190), texture=2, shadow=0.2),   # pale desk
    dict(desk=(20, 20, 22)),
    dict(noise=15),
    dict(shadow=0.8),
    dict(texture=22),                                    # busy desk
    dict(fill=0.45),
    dict(size=(1200, 900), fill=0.85),
    dict(size=(400, 520)),                               # smaller than the working size
], ids=lambda kw: "-".join(kw))
def test_finds_corners_in_harder_photos(kw):
    assert corner_error(*shoot(**kw)) < 2


def test_rounded_corners_are_extrapolated():
    page = PAGE.copy().astype(np.float32)
    # Paint desk-coloured triangles over the corners: a dog-eared page.
    y, x = np.mgrid[:page.shape[0], :page.shape[1]]
    for cy in (0, page.shape[0] - 1):
        for cx in (0, page.shape[1] - 1):
            page[np.abs(y - cy) + np.abs(x - cx) < 28] = (92, 70, 52)
    photo, truth = shoot(page=page, shadow=0, texture=3)
    assert corner_error(photo, truth) < 1.5


def test_a_box_printed_on_the_page_is_not_the_page():
    page = PAGE.copy()
    page[100:1000, 100:740] = 30
    assert corner_error(*shoot(page=page)) < 1.5


def test_clutter_touching_the_page_does_not_hide_it():
    # Pale and grainy: at any threshold that shows the page, the desk joins its outline.
    assert corner_error(*shoot((-29, 2, -37), desk=(165, 157, 145), texture=15.6,
                               noise=8.1, shadow=0.29, fill=0.80, seed=23)) < 2


def test_a_gap_in_the_outline_does_not_hide_it():
    photo, truth = shoot(shadow=0, texture=2)
    # A greasy fingerprint on the lens: one stretch of the left side fades out completely.
    x, y = (truth[0] + truth[3]) / 2
    gy, gx = np.mgrid[:photo.shape[0], :photo.shape[1]]
    smear = np.exp(-(np.hypot(gx - x, gy - y) / 80) ** 6)[..., None]
    soft = np.stack([im.gaussian_blur(photo[..., c].astype(np.float32), 50) for c in range(3)], -1)
    photo = np.rint(photo * (1 - smear) + soft * smear).astype(np.uint8)
    assert corner_error(photo, truth) < 2


def test_a_shape_with_one_side_missing_is_refused():
    img = np.full((600, 600), 60.0)
    img[100:500, 150:450] = np.linspace(230, 60, 400)[:, None]  # fades into the desk
    with pytest.raises(scan.ScanError):
        scan.locate(np.repeat(img[..., None], 3, 2).astype(np.uint8))


def test_nothing_to_find():
    rng = np.random.default_rng(9)
    y, x = np.mgrid[:600, :600]
    disc = np.where(np.hypot(x - 300, y - 300) < 200, 230, 60)
    triangle = np.where((y > 100) & (y < 500) & (np.abs(x - 300) < (y - 100) / 2), 230, 60)
    for g in (np.full((600, 600), 128), rng.integers(0, 256, (600, 600)), disc, triangle):
        with pytest.raises(scan.ScanError, match="no four-cornered page"):
            scan.locate(np.repeat(g[..., None], 3, 2).astype(np.uint8))


def test_support_looks_at_the_worst_side():
    edges = np.zeros((100, 100), bool)
    edges[10, 10:91] = edges[10:91, 10] = edges[10:91, 90] = True
    q = np.array([[10, 10], [90, 10], [90, 90], [10, 90]], float)
    assert detect.edge_support(q, edges) < 0.1  # three good sides aren't enough
    edges[90, 10:91] = True
    assert detect.edge_support(q, edges) == 1
    assert detect.edge_support(q + [40, 0], edges) < 0.75  # and it may leave the frame


# --- the whole thing -----------------------------------------------------

def test_warp_identity_and_exact_crop():
    rgb = np.random.default_rng(10).integers(0, 256, (300, 20, 3), np.uint8)
    full = synth.page_outline((20, 300))
    assert (scan.warp(rgb, full, (20, 300)) == rgb).all()
    assert (scan.warp(rgb, synth.page_outline((8, 290)) + [5, 4], (8, 290)) == rgb[4:294, 5:13]).all()


def test_scan_matches_the_original_page():
    photo, _ = shoot((30, -20, 10), size=(1500, 2000), shadow=0, noise=2)
    page, _ = scan.scan(photo, "color")
    assert page.shape[1] / page.shape[0] == pytest.approx(PAGE_SIZE[0] / PAGE_SIZE[1], rel=0.005)
    got = im.to_gray(np.asarray(Image.fromarray(page).resize(PAGE_SIZE, Image.Resampling.BOX)))
    want = im.to_gray(PAGE)
    a, b = im.gaussian_blur(got, 1.5), im.gaussian_blur(want, 1.5)
    assert np.corrcoef(a.ravel(), b.ravel())[0, 1] > 0.98
    # Being one or two pixels out must be visibly worse, or this test proves nothing.
    assert np.corrcoef(a.ravel(), np.roll(b, 3, 1).ravel())[0, 1] < 0.9


def test_bw_scan_of_a_shaded_photo_has_the_right_ink():
    photo, _ = shoot((20, -15, 5), size=(1500, 2000), shadow=0.7)
    page, _ = scan.scan(photo, "bw")
    assert set(np.unique(page)) == {0, 255}
    edge = np.concatenate([page[0], page[-1], page[:, 0], page[:, -1]])
    assert (edge == 255).all()  # no dashes where paper and desk mix
    got = np.asarray(Image.fromarray(page).resize(PAGE_SIZE, Image.Resampling.BOX)) < 128
    ink = im.to_gray(PAGE) < 140
    inner = np.s_[12:-12, 12:-12]
    assert im.dilate(ink, 1)[inner][got[inner]].mean() > 0.99   # little that isn't ink
    assert im.dilate(got, 1)[inner][ink[inner]].mean() > 0.99   # little ink lost


def test_output_size_never_shrinks_a_side_but_caps_the_total():
    q = np.array([[0, 0], [400, 0], [400, 300], [0, 300]], float)
    assert scan.output_size(q, (500, 400)) == (400, 300)
    w, h = scan.output_size(q, (500, 400), "a4")
    assert w >= 400 and h >= 300 and w / h == pytest.approx(297 / 210, rel=0.01)
    w, h = scan.output_size(q * 100, (50000, 40000))
    assert w * h <= scan.MAX_OUTPUT * 1.001


@pytest.fixture
def photo_file(tmp_path):
    photo, truth = shoot()
    path = tmp_path / "in.png"
    Image.fromarray(photo).save(path)
    return path, photo, truth


def test_cli(photo_file, tmp_path):
    path, _, _ = photo_file
    out, dbg = tmp_path / "o.png", tmp_path / "d.png"
    r = subprocess.run([sys.executable, "-m", "docscan", path, "-o", out, "--debug", dbg],
                       cwd=ROOT, capture_output=True, text=True)
    assert r.returncode == 0, r.stderr
    assert r.stdout.startswith("corners: ")
    assert Image.open(out).mode == "L" and Image.open(dbg).size == SIZE


def test_cli_pdf_rotate_and_manual_corners(photo_file, tmp_path):
    path, _, truth = photo_file
    corners = " ".join(f"{x},{y}" for x, y in truth[[2, 0, 3, 1]])
    a, b = tmp_path / "a.png", tmp_path / "b.png"
    assert main([str(path), "-o", str(a), "--mode", "gray", "--corners", corners]) == 0
    assert main([str(path), "-o", str(b), "--mode", "gray", "--corners", corners, "--rotate", "90"]) == 0
    assert (np.asarray(Image.open(a).transpose(Image.Transpose.ROTATE_270)) == np.asarray(Image.open(b))).all()
    pdf = tmp_path / "c.pdf"
    assert main([str(path), "-o", str(pdf)]) == 0
    assert pdf.read_bytes().startswith(b"%PDF")


def test_cli_honours_exif_orientation(photo_file, tmp_path):
    path, photo, truth = photo_file
    turned = Image.fromarray(photo).transpose(Image.Transpose.ROTATE_90)
    exif = Image.Exif()
    exif[0x0112] = 6  # "rotate 90 clockwise to view"
    turned.save(tmp_path / "phone.png", exif=exif)
    a, b = tmp_path / "a.png", tmp_path / "b.png"
    assert main([str(path), "-o", str(a)]) == 0
    assert main([str(tmp_path / "phone.png"), "-o", str(b)]) == 0
    assert (np.asarray(Image.open(a)) == np.asarray(Image.open(b))).all()


def test_cli_errors(photo_file, tmp_path, capsys):
    path, photo, _ = photo_file
    out = str(tmp_path / "o.png")
    junk = tmp_path / "junk.jpg"
    junk.write_bytes(b"not an image")
    tiny = tmp_path / "tiny.png"
    Image.new("RGB", (10, 10)).save(tiny)
    before = path.read_bytes()
    for args in ([str(junk), "-o", out],
                 [str(tmp_path / "missing.jpg"), "-o", out],
                 [str(tiny), "-o", out],
                 [str(path), "-o", str(path)],
                 [str(path), "-o", str(tmp_path / "o.nope")],
                 [str(path), "-o", out, "--corners", "0,0 9,9 9,0 5,5"],
                 [str(path), "-o", out, "--corners", "0,0 9999,0 9999,900 0,900"]):
        assert main(args) == 1, args
        assert capsys.readouterr().err.startswith("docscan: ")
    assert path.read_bytes() == before and not os.path.exists(out)
    with pytest.raises(SystemExit):
        main([str(path), "-o", out, "--corners", "1,2 3,4"])


def test_against_opencv():
    """Optional: only runs where opencv is installed. The project doesn't need it."""
    cv2 = pytest.importorskip("cv2")
    photo, truth = shoot()
    gray = np.rint(im.to_gray(photo)).astype(np.uint8)
    assert np.abs(gray.astype(int) - cv2.cvtColor(photo, cv2.COLOR_RGB2GRAY)).max() <= 1
    gx, gy = im.sobel(gray.astype(np.float32))
    assert (gx == cv2.Sobel(gray, cv2.CV_32F, 1, 0, borderType=cv2.BORDER_REFLECT_101)).all()
    assert (gy == cv2.Sobel(gray, cv2.CV_32F, 0, 1, borderType=cv2.BORDER_REFLECT_101)).all()
    smooth = cv2.GaussianBlur(gray, (5, 5), 0)
    ours = im.canny(smooth.astype(np.float32), 75, 200)
    theirs = cv2.Canny(smooth, 75, 200, L2gradient=True) > 0
    assert im.dilate(theirs)[ours].mean() > 0.98 and im.dilate(ours)[theirs].mean() > 0.98
    target = np.array([[0, 0], [600, 0], [600, 800], [0, 800]], np.float32)
    want = cv2.getPerspectiveTransform(truth.astype(np.float32), target)
    p = np.random.default_rng(0).uniform(200, 800, (50, 2))
    assert np.allclose(geo.apply_homography(geo.homography(truth, target), p),
                       geo.apply_homography(want, p), atol=0.01)
