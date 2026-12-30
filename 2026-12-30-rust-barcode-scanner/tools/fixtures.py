"""Makes the reference data for the tests with programs that share no code with this one.

    pip install qrcode segno python-barcode opencv-python-headless zxing-cpp pillow
    python3 tools/fixtures.py

tests/codes.txt: what the qrcode library draws for all 160 kinds of QR codes. Each line: version, level,
mask, mode, length of the text, and a hash of all squares. The text follows from mode and length.

tests/pictures/: made-up photos. tests/formats/: one picture stored in many ways. (segno isn't used for codes.txt: it adds a needless zero byte when the
text ends exactly at a byte. Harmless, but not the same squares.)
"""

import os, random
import barcode, cv2, numpy as np, qrcode, segno
from PIL import Image
from qrcode.util import QRData
from compare import ROOT, photograph

SETS = {"numeric": "0123456789", "alphanumeric": "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:",
        "byte": "abcdefghijklmnopqrstuvwxyz"}


def draw(mode, length, version, level, mask):
    letters = SETS[mode]
    text = "".join(letters[(i * 7 + i // 5) % len(letters)] for i in range(length))
    code = qrcode.QRCode(version, dict(L=1, M=0, Q=3, H=2)[level], border=0, mask_pattern=mask)
    code.add_data(QRData(text.encode(), mode=dict(numeric=1, alphanumeric=2, byte=4)[mode]), optimize=0)
    code.make(fit=False)
    return code.modules


def codes():
    for version in range(1, 41):
        for n, level in enumerate("LMQH"):
            mode = list(SETS)[(version + n) % 3]
            low, high = 1, 7100
            while low < high:  # the longest text that fits
                middle = (low + high + 1) // 2
                try:
                    segno.make("0" * middle if mode == "numeric" else "A" * middle, version=version, error=level,
                               mode=mode, micro=False, boost_error=False, mask=0)
                    low = middle
                except segno.DataOverflowError:
                    high = middle - 1
            # Full to the last letter, or half empty, so that padding is covered too.
            length = low if (version + n) % 2 else low // 2 + 1
            mask = (version * 3 + n) % 8
            value = 0xCBF29CE484222325  # FNV-1a
            for row in draw(mode, length, version, level, mask):
                for square in row:
                    value = (value ^ int(square)) * 0x100000001B3 % 2**64
            yield f"{version} {level} {mask} {mode} {length} {value:016x}\n"


def flat_qr(content, **options):
    code = segno.make(content, micro=False, **options)
    img = 255 - 255 * np.array([[c & 1 for c in row] for row in code.matrix], np.uint8)
    return cv2.copyMakeBorder(img, 4, 4, 4, 4, cv2.BORDER_CONSTANT, value=255)


def flat_stripes(kind, text):
    bits = barcode.get(kind, text).build()[0]
    row = np.array([[0 if b in "1G" else 255 for b in bits]], np.uint8)
    img = np.repeat(row, len(bits) // 3, axis=0)
    return cv2.copyMakeBorder(img, 6, 6, 11, 11, cv2.BORDER_CONSTANT, value=255)


def formats():
    """One small picture in many kinds of PNG and JPEG."""
    y, x = np.mgrid[0:45, 0:61]
    rgb = np.stack([x * 4, y * 5, 128 + 100 * np.sin(x / 5) * np.cos(y / 4)], -1).astype(np.uint8)
    rgb[15:30, 15:30] = np.random.default_rng(1).integers(0, 256, (15, 15, 3))
    img, grey = Image.fromarray(rgb), Image.fromarray(rgb).convert("L")
    yield "rgb.png", img, {}
    yield "grey.png", grey, {}
    yield "grey16.png", Image.fromarray(np.asarray(grey).astype(np.uint16) * 257), {}
    yield "rgba.png", Image.fromarray(np.dstack([rgb, x * 4]).astype(np.uint8)), {}
    yield "palette8.png", img.quantize(200), {}
    yield "palette4.png", img.quantize(13), {}
    yield "palette2.png", img.quantize(4), {}
    yield "palette-clear.png", img.quantize(13), {"transparency": bytes([0, 90, 255])}
    yield "one-bit.png", img.convert("1"), {}
    for i in range(5):
        yield f"filter{i}.png", rgb, [cv2.IMWRITE_PNG_FILTER, 8 << i]
    yield "colour-444.jpg", img, dict(quality=60, subsampling=0)
    yield "colour-422.jpg", img, dict(quality=60, subsampling=1)
    yield "colour-420.jpg", img, dict(quality=60, subsampling=2)
    yield "grey.jpg", grey, dict(quality=60)
    yield "grey-odd.jpg", grey, dict(quality=60)
    yield "restart.jpg", img, dict(quality=60, restart_marker_blocks=3)
    yield "optimised.jpg", img, dict(quality=60, optimize=True)
    yield "progressive.jpg", img, dict(progressive=True)


def write_formats(folder):
    """Next to each picture, <name>.pgm holds its brightness as Pillow sees it."""
    os.makedirs(folder, exist_ok=True)
    for name, img, options in formats():
        path = os.path.join(folder, name)
        if isinstance(options, list):
            cv2.imwrite(path, img[:, :, ::-1], options)
        else:
            img.save(path, **options)
        if name == "grey-odd.jpg":  # some cameras claim 2x2 blocks for the only colour, which means nothing
            data = open(path, "rb").read()
            at = data.index(b"\xff\xc0") + 11
            assert data[at] == 0x11
            open(path, "wb").write(data[:at] + b"\x22" + data[at + 1:])
        img = Image.open(path)
        if name.endswith("jpg"):
            img.draft("L", img.size)
            want = np.asarray(img.convert("L"))
        elif name == "grey16.png":
            want = np.asarray(img) >> 8
        else:
            p = np.asarray(img.convert("RGBA")).astype(int)
            want = ((p[..., :3] @ [299, 587, 114] + 500) // 1000 * p[..., 3] + 255 * (255 - p[..., 3]) + 127) // 255
        Image.fromarray(want.astype(np.uint8)).save(path + ".pgm")


def crop(img):
    """Cuts away most of the table around a white label."""
    ys, xs = np.where(cv2.blur(img, (5, 5)) > 185)
    return img[max(0, ys.min() - 12):ys.max() + 12, max(0, xs.min() - 12):xs.max() + 12]


def pictures():
    r = random.Random(1)
    shot = lambda flat, module=4, turn=0, tilt=0, blur=0.1, noise=4, shade=0: photograph(
        r, flat, module, turn, tilt, blur, noise, shade)
    yield "qr-tilted.png", shot(flat_qr("https://example.com/tilted", error="M"), turn=33, tilt=0.25)
    yield "qr-blurred.png", shot(flat_qr("A blurred picture", error="Q"), turn=-8, blur=0.48)
    yield "qr-blurred-more.png", shot(flat_qr("0123456789abcdef" * 6, version=7, error="M"), turn=9, blur=0.5, noise=2)
    yield "qr-steep.png", shot(flat_qr("steep " * 20, version=10, error="M"), module=5, turn=20, tilt=0.28)
    yield "qr-small.png", shot(flat_qr("two pixels per square", error="L"), module=2, turn=61, noise=2)
    yield "qr-shadow.png", shot(flat_qr("half in the dark", error="M"), turn=170, shade=0.85)
    yield "qr-mirror.png", cv2.flip(shot(flat_qr("through the window", error="M"), turn=20), 1)
    yield "qr-light-on-dark.png", 255 - shot(flat_qr("night mode", error="M"), turn=10)
    yield "qr-version-20.png", shot(flat_qr("version twenty " * 20, version=20, error="M"), module=3, turn=5, tilt=0.05)
    yield "qr-kanji.png", shot(flat_qr("点茗", mode="kanji", error="M"))
    dirty = shot(flat_qr("coffee stain", version=4, error="H"), module=5, turn=12)
    cv2.circle(dirty, (dirty.shape[1] // 2, dirty.shape[0] // 2), 24, 90, -1)
    yield "qr-stained.png", dirty
    yield "ean13.jpg", crop(shot(flat_stripes("ean13", "400638133393"), module=2, turn=7))
    yield "ean13-upside-down.png", crop(shot(flat_stripes("ean13", "978030640615"), module=2, turn=184, tilt=0.2))
    yield "ean13-thin.png", crop(shot(flat_stripes("ean13", "400638133393"), module=1.25, turn=2, noise=1))
    yield "upca.png", crop(shot(flat_stripes("ean13", "003600029145"), module=2, turn=93))
    yield "ean8.png", crop(shot(flat_stripes("ean8", "7351353"), module=3, turn=48))
    yield "code128.png", crop(shot(flat_stripes("code128", "Parcel 0042-1234567890"), module=2, turn=-12, blur=0.4))
    both = shot(flat_qr("https://example.com/shelf", error="M"), module=4, turn=14, tilt=0.12)
    other = shot(flat_stripes("ean13", "400638133393"), module=2, turn=-9, noise=6)
    twin = shot(flat_stripes("ean13", "400638133393"), module=2, turn=4, tilt=0.1)
    scene = np.full((both.shape[0] + 30, both.shape[1] + other.shape[1] + 30), 160, np.uint8)
    scene[10:10 + both.shape[0], 10:10 + both.shape[1]] = both
    half = other.shape[0] // 2
    for img, top in ((other, 0), (twin, scene.shape[0] // 2)):
        cut = img[max(0, half - scene.shape[0] // 4):][: scene.shape[0] // 2]
        scene[top:top + cut.shape[0], both.shape[1] + 20:both.shape[1] + 20 + cut.shape[1]] = cut
    yield "several.png", scene
    # The first guess of the grid is just wrong enough here: unreadable unless it is nudged into place.
    yield "qr-nudge.png", photograph(random.Random(1), flat_qr("needs a nudge " * 6, version=7, error="M"), 4, 235, 0.3, 0.1, 4, 0)


if __name__ == "__main__":
    with open(os.path.join(ROOT, "tests", "codes.txt"), "w") as f:
        f.writelines(codes())
    for name, img in pictures():
        cv2.imwrite(os.path.join(ROOT, "tests", "pictures", name), img)
    write_formats(os.path.join(ROOT, "tests", "formats"))
