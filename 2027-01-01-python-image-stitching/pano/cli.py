"""Command line."""

import argparse
import os
import sys
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image, ImageOps

from .stitch import StitchError, crop, stitch

KINDS = {".jpg", ".jpeg", ".png", ".tif", ".tiff", ".webp", ".bmp"}


def parser():
    p = argparse.ArgumentParser(prog="python -m pano", description="Stitch overlapping photos into a panorama.")
    p.add_argument("photos", nargs="+", type=Path, help="photos in any order, or folders with photos")
    p.add_argument("-o", "--output", type=Path, default=Path("panorama.jpg"))
    p.add_argument("--projection", choices=["auto", "flat", "cylinder", "sphere"], default="auto")
    p.add_argument("--crop", action="store_true", help="cut away the ragged border")
    p.add_argument("--max-width", type=int, default=8000, metavar="PIXELS")
    p.add_argument("--keep-exposure", action="store_true", help="don't even out the brightness")
    return p


def numbered(output, k):
    """panorama.jpg, panorama-2.jpg, panorama-3.jpg, ..."""
    return output if k == 0 else output.with_name(f"{output.stem}-{k + 1}{output.suffix}")


def is_own_output(path, output):
    """An earlier result in the same folder must not be stitched into the next one."""
    stem, _, number = path.stem.rpartition("-")
    same = path.stem == output.stem or (stem == output.stem and number.isdigit())
    return same and path.suffix == output.suffix and path.parent.resolve() == output.parent.resolve()


def collect(paths, output):
    files = []
    for path in paths:
        if path.is_dir():
            files += sorted(f for f in path.iterdir()
                            if f.suffix.lower() in KINDS and f.is_file() and not is_own_output(f, output))
        else:
            files.append(path)
    unique = {}
    for f in files:
        unique.setdefault(f.resolve(), f)
    return list(unique.values())


def load(path):
    try:
        with Image.open(path) as image:
            # phones store the photo lying on its side plus a note which way is up
            upright = ImageOps.exif_transpose(image).convert("RGB")
    except (OSError, ValueError, SyntaxError, Image.DecompressionBombError) as error:
        raise StitchError(f"can't read {path}: {error}") from None
    return np.asarray(upright)


def save(path, image, mask):
    """Writes next to the target first, so a failure can't leave half a file."""
    pixels = np.round(image * 255).astype(np.uint8)
    if not mask.all() and path.suffix.lower() in (".png", ".webp", ".tif", ".tiff"):
        pixels = np.dstack([pixels, mask.astype(np.uint8) * 255])
    handle, temporary = tempfile.mkstemp(suffix=path.suffix, dir=path.parent)
    os.close(handle)
    try:
        options = {"quality": 92} if path.suffix.lower() in (".jpg", ".jpeg", ".webp") else {}
        Image.fromarray(pixels).save(temporary, **options)
        umask = os.umask(0)
        os.umask(umask)
        os.chmod(temporary, 0o666 & ~umask)
        os.replace(temporary, path)
    except BaseException:
        os.unlink(temporary)
        raise


def run(args):
    if args.output.suffix.lower() not in KINDS:
        raise StitchError(f"don't know how to write {args.output.name}; use .jpg or .png")
    if not args.output.parent.is_dir():
        raise StitchError(f"there is no folder {args.output.parent}")
    if args.max_width < 64:
        raise StitchError("--max-width must be at least 64")
    files = collect(args.photos, args.output)
    if len(files) < 2:
        raise StitchError("need at least two photos")
    photos = [load(f) for f in files]
    panoramas, alone, misfits = stitch(photos, args.projection, args.max_width, not args.keep_exposure)
    for group in misfits:
        print(f"skipped: {', '.join(files[k].name for k in group)} overlap, but don't fit together. "
              "All photos have to be taken from one spot", file=sys.stderr)
    if not panoramas:
        raise StitchError("no panorama was made" if misfits else "no two of these photos overlap enough")
    targets = [numbered(args.output, k) for k in range(len(panoramas))]
    for target in targets:
        if target.resolve() in {f.resolve() for f in files}:
            raise StitchError(f"{target} is one of the photos and would be overwritten")
    for target, p in zip(targets, panoramas):
        image, mask = p.image, p.mask
        if args.crop:
            left, top, right, bottom = crop(p)
            image, mask = image[top:bottom, left:right], mask[top:bottom, left:right]
        save(target, image, mask)
        wide, high = np.degrees(p.view)
        print(f"{target}: {image.shape[1]} x {image.shape[0]}, {len(p.members)} photos, {p.kind}, "
              f"{wide:.0f} x {high:.0f} degrees, matches {p.miss:.1f} px apart")
        if p.miss > 0.004 * max(photos[p.members[0]].shape):
            print("  the photos don't fit together well; was the camera moved between shots?", file=sys.stderr)
    for k in alone:
        print(f"left out: {files[k]} (no overlap found)", file=sys.stderr)


def main(argv=None):
    args = parser().parse_args(argv)
    try:
        run(args)
    except (StitchError, OSError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    return 0
