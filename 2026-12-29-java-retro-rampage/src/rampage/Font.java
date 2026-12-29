package rampage;

import java.util.Map;
import static java.util.Map.entry;

/** Letters of 3 by 5 pixels. Each glyph is five octal digits, one per row, with 4 for the left pixel. */
final class Font {
    static final int ADVANCE = 4, HEIGHT = 5;
    private static final Map<Character, String> GLYPHS = Map.ofEntries(
            entry('0', "75557"), entry('1', "26227"), entry('2', "71747"), entry('3', "71317"),
            entry('4', "55711"), entry('5', "74717"), entry('6', "74757"), entry('7', "71122"),
            entry('8', "75757"), entry('9', "75717"), entry('A', "25755"), entry('B', "65656"),
            entry('C', "34443"), entry('D', "65556"), entry('E', "74647"), entry('F', "74644"),
            entry('G', "34553"), entry('H', "55755"), entry('I', "72227"), entry('J', "11152"),
            entry('K', "55655"), entry('L', "44447"), entry('M', "57755"), entry('N', "65555"),
            entry('O', "25552"), entry('P', "65644"), entry('Q', "25563"), entry('R', "65655"),
            entry('S', "34216"), entry('T', "72222"), entry('U', "55557"), entry('V', "55552"),
            entry('W', "55775"), entry('X', "55255"), entry('Y', "55222"), entry('Z', "71247"),
            entry('/', "11244"), entry(':', "02020"), entry('-', "00700"), entry('.', "00002"),
            entry('+', "02720"), entry(' ', "00000"));

    static int width(String text, int scale) {
        return (text.length() * ADVANCE - 1) * scale;
    }

    static void draw(Image image, String text, int x, int y, int color, int scale) {
        for (int i = 0; i < text.length(); i++) {
            String glyph = GLYPHS.get(text.charAt(i));
            if (glyph == null) {
                throw new IllegalArgumentException("no glyph for '" + text.charAt(i) + "'");
            }
            for (int row = 0; row < HEIGHT; row++) {
                for (int col = 0; col < 3; col++) {
                    if ((glyph.charAt(row) - '0' & 4 >> col) != 0) {
                        image.rect(x + (i * ADVANCE + col) * scale, y + row * scale, scale, scale, color);
                    }
                }
            }
        }
    }

    static void centred(Image image, String text, int y, int color, int scale) {
        int x = (image.width - width(text, scale)) / 2;
        draw(image, text, x + scale, y + scale, 0x101010, scale);
        draw(image, text, x, y, color, scale);
    }
}
