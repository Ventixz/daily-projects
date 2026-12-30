"""Makes pictures of codes that are turned, tilted, blurred and noisy, and lets three scanners read them.

    pip install segno python-barcode opencv-python-headless zxing-cpp
    cargo build --release && python3 tools/compare.py [ROUNDS] [FOLDER FOR THE PICTURES WE MISS]
"""

import collections, multiprocessing, os, random, subprocess, sys, tempfile
import barcode, cv2, numpy as np, segno, zxingcpp
from barcode.writer import ImageWriter

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OURS = os.path.join(ROOT, "target", "release", "barcode")


def qr(rng, version):
    level = rng.choice("LMQH")
    n = {1: 7, 3: 20, 7: 50, 15: 150, 25: 400}[version]
    text = "".join(rng.choice("abcdefghijklmnopqrstuvwxyz0123456789:/.") for _ in range(n))
    code = segno.make(text, version=version, error=level, boost_error=False, mode="byte", micro=False)
    img = 255 - 255 * np.array([list(r) for r in code.matrix], np.uint8)
    return text, cv2.copyMakeBorder(img, 4, 4, 4, 4, cv2.BORDER_CONSTANT, value=255)


def stripes(rng, kind):
    if kind == "code128":
        text = "".join(rng.choice("ABCDEFGHJKabcdef0123456789-") for _ in range(rng.randint(5, 14)))
        bits = barcode.get("code128", text).build()[0]
    else:
        digits = "".join(rng.choice("123456789") for _ in range(12 if kind == "ean13" else 7))
        code = barcode.get(kind, digits)
        text, bits = code.get_fullcode(), code.build()[0]
    row = np.array([[0 if b in "1G" else 255 for b in bits]], np.uint8)
    img = np.repeat(row, max(20, len(bits) // 2), axis=0)
    return text, cv2.copyMakeBorder(img, 6, 6, 11, 11, cv2.BORDER_CONSTANT, value=255)


def photograph(rng, img, module, turn, tilt, blur, noise, shade):
    """The flat code `img`, one pixel per module, as a camera might see it."""
    h, w = img.shape
    big = cv2.resize(img, None, fx=8, fy=8, interpolation=cv2.INTER_NEAREST)
    size = int(max(h, w) * module * 1.6) + 60
    rad = np.radians(turn)
    pts = []
    for x, y in [(-w, -h), (w, -h), (w, h), (-w, h)]:
        x, y = x * module / 2, y * module / 2
        depth = 1 + tilt * (x + y * 0.6) / (max(w, h) * module / 2)
        x, y = x / depth, y / depth
        pts.append([size / 2 + x * np.cos(rad) - y * np.sin(rad), size / 2 + x * np.sin(rad) + y * np.cos(rad)])
    m = cv2.getPerspectiveTransform(np.float32([[0, 0], [w * 8, 0], [w * 8, h * 8], [0, h * 8]]), np.float32(pts))
    # Drawn four times as large and then shrunk, as the pixels of a camera do.
    m = np.diag([4.0, 4.0, 1.0]) @ m
    out = cv2.warpPerspective(big, m, (size * 4, size * 4), flags=cv2.INTER_AREA, borderValue=170)
    out = cv2.resize(out, (size, size), interpolation=cv2.INTER_AREA).astype(np.float32)
    out = 30 + out * 0.75
    if shade:
        ramp = np.linspace(1, 1 - shade, size)
        out *= ramp[None, :] if rng.random() < 0.5 else ramp[:, None]
    if blur:
        out = cv2.GaussianBlur(out, (0, 0), blur * module)
    out += np.random.default_rng(rng.getrandbits(32)).normal(0, noise, out.shape)
    return out.clip(0, 255).astype(np.uint8)


def ours(path):
    done = subprocess.run([OURS, "scan", "--raw", path], capture_output=True)
    assert done.returncode in (0, 1), done.stderr
    return done.stdout.decode("latin1").split("\n")[:-1]


CASES = [  # name, module size, turn, tilt, blur (modules), noise, shade
    ("upright", 4, 0, 0, 0, 0, 0),
    ("any turn", 4, 360, 0, 0.2, 5, 0),
    ("small (2 px)", 2, 360, 0, 0.1, 3, 0),
    ("tilt 0.15", 4, 360, 0.15, 0.2, 5, 0),
    ("tilt 0.3", 5, 360, 0.3, 0.2, 5, 0),
    ("blur 0.5", 4, 10, 0, 0.5, 3, 0),
    ("blur 0.7", 4, 10, 0, 0.7, 2, 0),
    ("noise 25", 4, 10, 0, 0.1, 25, 0),
    ("shadow", 4, 10, 0.05, 0.2, 4, 0.8),
    ("all at once", 5, 360, 0.15, 0.35, 10, 0.5),
]


MAKERS = {f"QR v{v}": lambda r, v=v: qr(r, v) for v in (1, 3, 7, 15, 25)}
MAKERS.update({k: lambda r, k=k: stripes(r, k) for k in ("ean13", "ean8", "code128")})


def one(job):
    """One picture. Returns which scanners read it, and how many wrong texts each gave."""
    case, kind, i, keep = job
    name, module, turn, tilt, blur, noise, shade = case
    cv2.setNumThreads(1)
    rng = random.Random(f"{name} {kind} {i}")
    text, flat = MAKERS[kind](rng)
    img = photograph(rng, flat, module, rng.uniform(-turn, turn) / 2, tilt, blur, noise, shade)
    with tempfile.TemporaryDirectory() as tmp:
        cv2.imwrite(tmp + "/x.png", img)
        mine = ours(tmp + "/x.png")
    if kind.startswith("QR"):
        cv = cv2.QRCodeDetector().detectAndDecode(img)[0]
    else:
        cv = cv2.barcode.BarcodeDetector().detectAndDecode(img)[0]
    seen = [mine, [r.text for r in zxingcpp.read_barcodes(img)], [cv]]
    if text not in mine and keep:
        os.makedirs(keep, exist_ok=True)
        cv2.imwrite(f"{keep}/{kind}-{name}-{i}.png".replace(" ", "_"), img)
    return name, kind, [text in s for s in seen], [sum(1 for t in s if t and t != text) for s in seen]


def main():
    rounds = int(sys.argv[1]) if len(sys.argv) > 1 else 5
    keep = sys.argv[2] if len(sys.argv) > 2 else None
    print(f"{'':14}" + "".join(f"{n:>12}" for n in MAKERS), f"    (ours/zxing/opencv, of {rounds} each)")
    good, wrong = collections.defaultdict(lambda: [0, 0, 0]), [0, 0, 0]
    jobs = [(case, kind, i, keep) for case in CASES for kind in MAKERS for i in range(rounds)]
    with multiprocessing.Pool() as pool:
        for name, kind, hits, lies in pool.imap(one, jobs, chunksize=4):
            for k in range(3):
                good[name, kind][k] += hits[k]
                wrong[k] += lies[k]
    for name, *_ in CASES:
        print(f"{name:14}" + "".join(f"{'/'.join(map(str, good[name, kind])):>12}" for kind in MAKERS))
    print("wrong texts, ours/zxing/opencv:", *wrong)


if __name__ == "__main__":
    main()
