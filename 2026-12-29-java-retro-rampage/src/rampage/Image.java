package rampage;

import java.util.Arrays;

/** A picture as 0xAARRGGBB numbers. Alpha is only ever 0 or 255. */
final class Image {
    final int width, height;
    final int[] pixels;

    Image(int width, int height) {
        this.width = width;
        this.height = height;
        this.pixels = new int[width * height];
    }

    void set(int x, int y, int color) {
        if (x >= 0 && y >= 0 && x < width && y < height) {
            pixels[y * width + x] = 0xFF000000 | color;
        }
    }

    Image fill(int color) {
        Arrays.fill(pixels, 0xFF000000 | color);
        return this;
    }

    Image rect(int x, int y, int w, int h, int color) {
        for (int j = y; j < y + h; j++) {
            for (int i = x; i < x + w; i++) {
                set(i, j, color);
            }
        }
        return this;
    }

    /** A ball lit from the top left. */
    Image ball(double cx, double cy, double rx, double ry, int color) {
        for (int y = (int) (cy - ry); y <= cy + ry; y++) {
            for (int x = (int) (cx - rx); x <= cx + rx; x++) {
                double nx = (x + 0.5 - cx) / rx, ny = (y + 0.5 - cy) / ry, d = nx * nx + ny * ny;
                if (d <= 1) {
                    double light = 0.62 + 0.45 * Math.sqrt(1 - d) - 0.18 * (nx + ny);
                    set(x, y, scale(color, d > 0.86 ? light * 0.6 : light));
                }
            }
        }
        return this;
    }

    static int scale(int color, double factor) {
        int r = (int) Math.min(255, (color >> 16 & 255) * factor);
        int g = (int) Math.min(255, (color >> 8 & 255) * factor);
        int b = (int) Math.min(255, (color & 255) * factor);
        return 0xFF000000 | r << 16 | g << 8 | b;
    }

    static int mix(int from, int to, double amount) {
        int result = 0xFF;
        for (int shift = 16; shift >= 0; shift -= 8) {
            int a = from >> shift & 255, b = to >> shift & 255;
            result = result << 8 | (int) Math.round(a + (b - a) * amount);
        }
        return result;
    }
}
