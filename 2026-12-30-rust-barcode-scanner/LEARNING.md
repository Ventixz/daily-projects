# Learning: a barcode and QR code scanner in Rust

**Source:** "An OpenCV barcode and QR code scanner with ZBar" by Adrian Rosebrock
([PyImageSearch](https://www.pyimagesearch.com/2018/05/21/an-opencv-barcode-and-qr-code-scanner-with-zbar/)),
listed as "Build A Barcode Scanner" under Python in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).

Give it a picture, and it finds the codes and tells what they say: QR, EAN-13, UPC-A, EAN-8 and Code 128. The
tutorial lets a library called ZBar do the reading. Here the reading *is* the project: no libraries at all, not even
for opening PNG and JPEG files. The tutorial's site couldn't be reached from where this was built, so only its topic
is used, not its text or code.

![A QR code and two barcodes on a table, outlined in red](screenshot.png)

> Written by the daily-project routine (Claude), not by the repo owner.

## Run it

Needs Rust 1.82 or newer.

```sh
cargo run --release -- scan tests/pictures/several.png
cargo run --release -- scan --mark out.png photo.jpg       # also saves the picture with the codes outlined
cargo run --release -- make "https://example.com" qr.png   # makes a QR code
cargo test
```

## Layout

```
src/scan.rs           looks at a picture in several ways and collects the codes
src/view.rs           decides for every pixel what counts as dark
src/finder.rs         QR: finds the three eyes, fits a grid, reads the squares
src/qr.rs             QR: what is printed where, and from squares to text
src/reed_solomon.rs   repairs damaged bytes
src/linear.rs         striped barcodes
src/encode.rs         makes QR codes
src/geometry.rs       perspective
src/png.rs, inflate.rs, jpeg.rs, image.rs   opening pictures
tools/compare.py      compares this scanner with ZXing and OpenCV
tools/fixtures.py     makes the test pictures, with other people's libraries
```

A good order to read the code: `view`, `finder`, `qr`, `reed_solomon`, then `linear`.

## What I learned

### 1. "Dark" depends on where you look

In a photo with a shadow, white paper in the shade is darker than black ink in the sun. So each pixel is compared
with the average around it. On blank paper that average makes no sense: half of all pixels are below it, and the
paper fills with specks. Sauvola's rule lowers the limit where the surroundings are nearly uniform, and the specks
disappear. But it also misses faint codes, so the scanner looks twice, once with each rule.

### 2. The eyes are recognisable from every direction

A straight line through the middle of a QR code's eye crosses dark, light, dark, light, dark in the proportion
1:1:3:1:1. That stays true when the code is turned. A second test removes nearly all false alarms: the middle must
be an island, not connected to the ring around it, and be about 9/24 as large.

### 3. Three eyes are twelve points

A photographed square has four corners, and a QR code marks only three of them. The fourth has to be worked out.
The trick is not to use the middles of the eyes but the outer corners of their rings: that's twelve points, and
eight numbers describe any perspective. The grid is then nudged until the squares whose colour is known in advance
match best. For the largest codes that matters: 9 of 10 read with it, 3 without.

I had also written a separate search for the fourth corner. When I switched it off to see whether the tests would
notice, nothing changed, not even on 144 large and tilted codes made for the purpose. So I deleted it.

### 4. Blur can be subtracted

In a blurred picture, one white square among black ones receives so much of their black that it looks black itself.
No threshold can fix that. But what every square received came from its neighbours, and those are known: subtract
part of them. That's five lines in `decide`. With a blur of half a square, medium codes (version 15) went from
0 of 10 read to 10 of 10.

It is safe to try several strengths, because a wrong guess practically never gives a wrong text: the error correction
refuses it.

### 5. Reed-Solomon: errors as a riddle with one answer

The check bytes are chosen so that the message, read as a polynomial, is zero at certain points. If it isn't, the
values at those points depend only on the errors. Berlekamp-Massey finds the shortest explanation for them, its
roots tell *where* the errors are, and Forney's formula tells *how large*.

The smallest codes have 7 check bytes. That is enough to repair 3 errors, but the standard allows only 2. With so
few bytes, too much random garbage lies within 3 errors of *some* valid message.

### 6. For stripes, compare with the neighbour

Seen at an angle, the stripes of a barcode are wide at one end and narrow at the other. My first version compared
each digit with the average of the whole code, and read none of the steeply tilted ones. Now each digit is compared
only with the one before it, and it reads all of them.

Very thin stripes (1.25 pixels) read better if the code is *slightly* crooked. If it's perfectly straight, every
line across it meets the pixels in the same unlucky way. If it leans a little, each line gets another chance.

### 7. The text in a barcode is written by a stranger

A QR code can contain any bytes: commands for your terminal, a line break followed by a fake result, or the mark
that makes text run backwards and turns a link into another. The program spells such characters out (`\u{1b}`).
`--raw` gives the exact bytes, for use in scripts.

## How it was tested

48 tests, and as far as possible against programs that share no code with this one:

- **QR codes made here** are identical, square for square, to those of the Python library `qrcode`, for all 40 sizes
  at all 4 levels. (I first compared with `segno`. It adds a needless zero byte when a text ends exactly at a byte.
  Harmless, but not the same.) ZXing also reads them.
- **PNG and JPEG** are compared with Pillow: PNG exactly, JPEG to within 1 of 255 levels.
- **Pictures** with known content: tilted, blurred, shaded, stained, mirrored, white on black.
- **Nothing there:** noise and random stripes must give no result. A larger run outside the tests, 40,000 random
  stripe patterns with the right number of stripes, gave no false alarm.
- **Damaged files:** thousands, none of which may crash it.

I also broke the code on purpose, one place at a time. The first round missed more than half of 60: the tests for
opening files were only a script of my own then, and many checks were never tried. After new tests, and after deleting
what turned out to be useless, 52 of 55 are caught. The other 3 don't change the result: one step only saves time, one
gives a slightly better first guess that is corrected later anyway, and one can't make a difference at all.

### Compared with other scanners

Made-up photos, 10 of each. Read by this scanner / ZXing / OpenCV:

| | QR 21x21 | QR 29x29 | QR 45x45 | QR 77x77 | QR 117x117 | EAN-13 | EAN-8 | Code 128 |
|---|---|---|---|---|---|---|---|---|
| any turn | 10/10/10 | 10/10/9 | 10/10/10 | 10/10/2 | 10/10/1 | 10/8/10 | 10/8/10 | 10/6/- |
| steep tilt | 10/10/10 | 10/0/10 | 10/0/6 | 3/0/0 | 0/0/0 | 10/4/4 | 10/0/8 | 10/4/- |
| blur, half a square | 8/5/0 | 9/3/0 | 10/5/0 | 10/1/0 | 9/2/0 | 10/7/6 | 8/7/8 | 10/7/- |
| strong noise | 10/10/10 | 10/10/8 | 10/9/8 | 10/10/2 | 10/10/0 | 10/8/10 | 10/10/10 | 10/3/- |
| bit of everything | 10/5/2 | 10/5/1 | 10/8/1 | 10/6/0 | 10/7/0 | 10/3/9 | 10/4/10 | 10/3/- |

**Don't read this as "better than ZXing".** I tuned this scanner on just this kind of picture. ZXing was made for
real photos and for speed, and reads many more kinds of codes. The table does show that the method works. With
a blur of 0.7 squares, nobody reads anything. `python3 tools/compare.py 10` repeats the comparison.

## Limits

- **Never tried on a real photo.** All pictures are computed. Real ones have curved bottles, reflections, motion blur
  and lenses that bend straight lines.
- The perspective grid is flat. Large QR codes on a curved surface will fail.
- Progressive JPEG, interlaced PNG, HEIC and WebP aren't supported, and there is no live camera.
- Kanji in QR codes are recognised but not named, as that needs a table of 7,000 characters. `--raw` gives them in
  Shift JIS.
- No Micro QR, UPC-E, Code 39, Data Matrix or PDF417.
- The outline of a striped barcode covers only the part that was read.
- A photo of 12 megapixels takes about 2 seconds, on one core.

## Try next

1. Take ten photos with your phone, and see which fail. That will teach more than the next feature.
2. UPC-E: six digits, and the check digit is hidden in the way they're written.
3. Tell Reed-Solomon which squares were hard to read. A known bad place costs half as much to repair.
4. Follow the curve of a bottle: use the small alignment patterns in larger codes to bend the grid.

## License

Licensed under the MIT License; see the LICENSE file at the repository root.
Topic from "An OpenCV barcode and QR code scanner with ZBar" by Adrian Rosebrock (PyImageSearch); no code or text
from it is used. "QR Code" is a registered trademark of DENSO WAVE.
