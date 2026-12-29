package rampage;

/**
 * Wolfenstein's "fizzlefade": pixels turn red one by one, in an order that looks random, and every pixel turns
 * exactly once. No shuffled list is needed. A 17-bit shift register runs through all numbers from 1 to 131071
 * before it repeats, and each number is read as a pixel position. Numbers outside the picture are skipped.
 */
final class Fizzle {
    static final int LENGTH = (1 << 17) - 1;
    private static final int TAPS = 0x12000; // bits 17 and 14: x^17 + x^14 + 1 is primitive

    private final int width, height;
    private int register = 1, taken;

    Fizzle(int width, int height) {
        if ((long) width * height > LENGTH) {
            throw new IllegalArgumentException("too many pixels for a 17-bit register");
        }
        this.width = width;
        this.height = height;
    }

    static int next(int register) {
        return (register >> 1) ^ (-(register & 1) & TAPS);
    }

    /** Colours in the pixels that are due when {@code progress} goes from 0 to 1. */
    void advance(boolean[] mask, double progress) {
        int until = (int) Math.round(Math.max(0, Math.min(1, progress)) * LENGTH);
        for (; taken < until; taken++) {
            int pixel = register - 1;
            if (pixel < width * height) {
                mask[pixel] = true;
            }
            register = next(register);
        }
    }
}
