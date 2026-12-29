package rampage;

import java.util.Random;

/** Every picture in the game, drawn by code when it starts. */
final class Art {
    static final int SIZE = 64;

    final Image brick = brick(), stone = stone(), panel = panel(), exit = exit(), door = door(), jamb = jamb();
    final Image secret = secret(), floor = floor(), ceiling = ceiling();
    final Image medkit = medkit(), shotgunPickup = shotgunPickup();
    final Image[] walk = {monster(3, 0, 0), monster(0, 0, 0), monster(-3, 0, 0), monster(0, 0, 0)};
    final Image windup = monster(0, 1, 0), strike = monster(0, 2, 0), hurt = monster(0, 0, 1);
    final Image[] dying = {monster(0, 0, 1), corpse(16), corpse(9)};
    final Image[] pistol = {pistol(0), pistol(1), pistol(2)};
    final Image[] shotgun = {shotgun(0), shotgun(1), shotgun(2)};

    Image wall(int material) {
        return switch (material) {
            case Level.STONE -> stone;
            case Level.PANEL -> panel;
            case Level.EXIT -> exit;
            default -> brick;
        };
    }

    private static Image blank() {
        return new Image(SIZE, SIZE);
    }

    /** The same speckles every time the game starts. */
    private static Image speckle(Image image, long seed, double amount) {
        Random random = new Random(seed);
        for (int i = 0; i < image.pixels.length; i++) {
            image.pixels[i] = Image.scale(image.pixels[i], 1 + (random.nextDouble() - 0.5) * amount);
        }
        return image;
    }

    private static Image blocks(int mortar, int color, int w, int h, long seed) {
        Image image = blank().fill(mortar);
        Random random = new Random(seed);
        for (int row = 0; row * h < SIZE; row++) {
            for (int col = -1; col * w < SIZE; col++) {
                int x = col * w + (row % 2) * w / 2, y = row * h;
                // the stone that is cut by the right edge goes on at the left one
                int tint = Image.scale(color, 0.8 + 0.35 * new Random(seed + row * 31L + Math.floorMod(x, SIZE)).nextDouble());
                image.rect(x, y, w - 1, h - 1, tint);
                image.rect(x, y, w - 1, 1, Image.scale(tint, 1.25));
                image.rect(x, y + h - 2, w - 1, 1, Image.scale(tint, 0.75));
            }
        }
        return speckle(image, random.nextLong(), 0.18);
    }

    private static Image brick() {
        return blocks(0x4A3A34, 0xA8482F, 16, 8, 1);
    }

    private static Image stone() {
        return blocks(0x33363C, 0x767E8A, 32, 16, 2);
    }

    /** Stone with a crack in it. In a stone wall that crack is the only hint at the secret. */
    private static Image secret() {
        Image image = stone();
        int x = 30;
        Random random = new Random(5);
        for (int y = 10; y < 52; y++) {
            image.set(x, y, 0x3C4048);
            x += random.nextInt(3) - 1;
        }
        return image;
    }

    private static Image panel() {
        Image image = blank().fill(0x2F5A63);
        for (int x = 0; x < SIZE; x += 32) {
            image.rect(x, 0, 1, SIZE, 0x16303A).rect(x + 1, 0, 1, SIZE, 0x4C8590);
            for (int y : new int[] {5, 57}) {
                image.rect(x + 5, y, 2, 2, 0x8FB8C0).rect(x + 26, y, 2, 2, 0x8FB8C0);
            }
        }
        image.rect(0, 28, SIZE, 7, 0xC79A2B);
        for (int x = 0; x < SIZE; x++) {
            for (int y = 29; y < 34; y++) {
                if ((x + y) % 8 < 4) {
                    image.set(x, y, 0x26282B);
                }
            }
        }
        return speckle(image, 3, 0.1);
    }

    private static Image exit() {
        Image image = panel();
        image.rect(18, 14, 28, 36, 0x1D2226).rect(20, 16, 24, 32, 0x59626A);
        image.rect(29, 24, 6, 18, 0x15191C).ball(32, 27, 5, 5, 0xE03A2A);
        Font.draw(image, "EXIT", 21, 4, 0x7CFF8A, 1);
        return image;
    }

    private static Image door() {
        Image image = blank().fill(0x7C858C);
        image.rect(0, 0, 2, SIZE, 0xB7C0C6).rect(62, 0, 2, SIZE, 0x454C52);
        for (int y = 6; y < 56; y += 18) {
            image.rect(8, y, 48, 14, 0x545C63).rect(9, y + 1, 47, 13, 0x8C969E);
        }
        image.rect(4, 28, 4, 10, 0xD8B040);
        return speckle(image, 4, 0.08);
    }

    private static Image jamb() {
        Image image = blank().fill(0x4C545A);
        image.rect(28, 0, 8, SIZE, 0x1C2024).rect(26, 0, 2, SIZE, 0x8A949B).rect(36, 0, 2, SIZE, 0x8A949B);
        return speckle(image, 6, 0.1);
    }

    private static Image floor() {
        Image image = blank().fill(0x5B5348);
        image.rect(0, 0, SIZE, 1, 0x3A352E).rect(0, 0, 1, SIZE, 0x3A352E);
        image.rect(32, 0, 1, SIZE, 0x3A352E).rect(0, 32, SIZE, 1, 0x3A352E);
        return speckle(image, 7, 0.2);
    }

    private static Image ceiling() {
        Image image = blank().fill(0x34383F);
        image.rect(0, 0, SIZE, 1, 0x20232A).rect(0, 0, 1, SIZE, 0x20232A);
        image.rect(24, 24, 16, 16, 0x8E9688).rect(26, 26, 12, 12, 0xD9E2C2);
        return speckle(image, 8, 0.12);
    }

    private static Image medkit() {
        Image image = blank();
        image.rect(20, 46, 24, 17, 0xE8E8E4).rect(20, 60, 24, 3, 0xA9A9A2).rect(27, 43, 10, 3, 0x8A8A86);
        return image.rect(30, 49, 4, 10, 0xD02020).rect(27, 52, 10, 4, 0xD02020);
    }

    private static Image shotgunPickup() {
        Image image = blank();
        image.rect(8, 53, 34, 3, 0x3B4046).rect(8, 56, 30, 2, 0x22262A).rect(18, 57, 12, 3, 0x7A4A22);
        return image.rect(40, 54, 14, 6, 0x7A4A22).rect(50, 56, 6, 7, 0x643A18);
    }

    /** {@code arms}: 0 hanging, 1 raised, 2 lashing out. */
    private static Image monster(int stride, int arms, int pain) {
        int skin = pain > 0 ? 0xD98BC8 : 0x8A4FA8, dark = Image.scale(skin, 0.7), claw = 0xF0E8C8;
        Image image = blank();
        image.ball(24, 55 + Math.min(0, stride), 6, 8, dark).ball(40, 55 - Math.max(0, stride), 6, 8, dark);
        image.ball(32, 38, 15, 17, skin).ball(32, 43, 9, 10, Image.scale(skin, 1.25));
        image.ball(17, 9, 3, 7, claw).ball(47, 9, 3, 7, claw);
        image.ball(32, 19, 15, 13, skin);
        int[][] hands = {{12, 44, 52, 44}, {9, 12, 55, 12}, {23, 38, 41, 38}};
        int[] h = hands[arms];
        for (int i = 0; i <= 6; i++) {
            image.ball(18 + (h[0] - 18) * i / 6.0, 31 + (h[1] - 31) * i / 6.0, 4, 4, dark);
            image.ball(46 + (h[2] - 46) * i / 6.0, 31 + (h[3] - 31) * i / 6.0, 4, 4, dark);
        }
        for (int i = -1; i <= 1; i++) {
            int down = arms == 1 ? -6 : 3;
            image.rect(h[0] + i * 3, h[1] + down, 2, 4, claw).rect(h[2] + i * 3, h[3] + down, 2, 4, claw);
        }
        if (pain > 0) {
            image.rect(22, 17, 8, 2, 0x201020).rect(35, 17, 8, 2, 0x201020);
        } else {
            image.ball(26, 17, 4, 4, 0xFFE24A).ball(39, 17, 4, 4, 0xFFE24A);
            image.rect(26, 15, 2, 5, 0x201020).rect(38, 15, 2, 5, 0x201020);
        }
        image.rect(24, 24, 17, pain > 0 || arms > 0 ? 6 : 4, 0x3A0A18);
        for (int x = 25; x < 40; x += 4) {
            image.rect(x, 24, 2, 2, claw);
        }
        return image;
    }

    private static Image corpse(int high) {
        Image image = blank();
        image.ball(32, 60, 25, 4, 0x8E1830).ball(31, 63 - high / 2.0, 19, high / 2.0, 0x8A4FA8);
        return image.ball(48, 60, 6, 4, 0x6A3A84).ball(14, 59, 2, 4, 0xF0E8C8);
    }

    private static void flash(Image image, int cx, int cy, int size) {
        for (int y = -size; y <= size; y++) {
            for (int x = -size; x <= size; x++) {
                double angle = Math.atan2(y, x), far = Math.hypot(x, y) / size;
                double edge = 0.65 + 0.35 * Math.cos(angle * 7);
                if (far < edge) {
                    image.set(cx + x, cy + y, far < edge * 0.5 ? 0xFFFBE0 : 0xFFB52E);
                }
            }
        }
    }

    private static Image pistol(int frame) {
        Image image = blank();
        int y = frame == 1 ? 3 : frame == 2 ? 1 : 0;
        if (frame == 1) {
            flash(image, 32, 36, 9);
        }
        image.rect(28, 40 + y, 8, 16, 0x3A4047).rect(29, 40 + y, 2, 16, 0x6B747D).rect(31, 38 + y, 2, 3, 0x20242A);
        image.rect(27, 54 + y, 10, 10, 0x2A2E34);
        image.rect(37, 52 + y, 7, 14, 0x3A4A34).rect(37, 52 + y, 7, 1, 0x5F7655); // a gloved right hand
        for (int finger = 0; finger < 3; finger++) {
            image.rect(26, 54 + y + finger * 4, 13, 3, 0x4C6044).rect(26, 54 + y + finger * 4, 13, 1, 0x6E8762);
        }
        return image;
    }

    private static Image shotgun(int frame) {
        Image image = blank();
        int y = frame == 1 ? 5 : frame == 2 ? 2 : 0;
        if (frame == 1) {
            flash(image, 32, 33, 14);
        }
        image.rect(27, 36 + y, 5, 28, 0x40474E).rect(32, 36 + y, 5, 28, 0x333940);
        image.rect(28, 36 + y, 1, 28, 0x828C95).rect(33, 36 + y, 1, 28, 0x707A83);
        image.rect(28, 36 + y, 3, 1, 0x0C0E10).rect(33, 36 + y, 3, 1, 0x0C0E10);
        int pump = frame == 2 ? 6 : 0;
        image.rect(25, 48 + y + pump, 14, 9, 0x8A5426).rect(25, 48 + y + pump, 14, 2, 0xB4763C);
        for (int finger = 0; finger < 3; finger++) { // the left hand holds the pump
            int fy = 49 + y + pump + finger * 3;
            image.rect(21, fy, 7, 2, 0x4C6044).rect(21, fy, 7, 1, 0x6E8762);
        }
        return image;
    }
}
