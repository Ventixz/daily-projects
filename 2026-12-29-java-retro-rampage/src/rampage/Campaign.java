package rampage;

import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/** The hand-made levels first, then generated ones without end. */
final class Campaign {
    private final List<Level> handmade = new ArrayList<>();

    Campaign() {
        for (int n = 1; ; n++) {
            try (InputStream in = Campaign.class.getResourceAsStream("/levels/" + n + ".txt")) {
                if (in == null) {
                    break;
                }
                handmade.add(read(new String(in.readAllBytes(), StandardCharsets.UTF_8)));
            } catch (IOException e) {
                throw new UncheckedIOException(e);
            }
        }
    }

    /** Parses a level and refuses one that can't be finished. */
    static Level read(String text) {
        Level level = Level.parse(text);
        String problem = Solver.problem(level);
        if (problem != null) {
            throw new IllegalArgumentException(problem);
        }
        return level;
    }

    int handmade() {
        return handmade.size();
    }

    Level level(int number, long seed) {
        return number <= handmade.size()
                ? handmade.get(number - 1)
                : LevelGenerator.generate(seed, number - handmade.size());
    }
}
