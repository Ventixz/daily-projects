package rampage;

import java.util.ArrayList;
import java.util.List;

/** A level as it was designed: walls and starting positions. Nothing in here changes during play. */
final class Level {
    static final int FLOOR = 0, BRICK = 1, STONE = 2, PANEL = 3, EXIT = 4;
    static final int MAX_SIZE = 64, MAX_PUSHWALLS = 4;
    private static final String WALLS = ".#%=X";

    enum Kind { PLAYER, MONSTER, MEDKIT, SHOTGUN, DOOR, PUSHWALL }

    /** Something that stands in a cell. */
    record Thing(Kind kind, int x, int y) {}

    final int width, height;
    final List<Thing> things;
    private final int[] walls;

    Level(int width, int height, int[] walls, List<Thing> things) {
        this.width = width;
        this.height = height;
        this.walls = walls.clone();
        this.things = List.copyOf(things);
        validate();
    }

    /**
     * Reads a level from text: one character per cell.
     * {@code # % =} walls, {@code X} the exit switch, {@code .} floor, {@code D} door, {@code W} pushwall,
     * {@code P} player, {@code M} monster, {@code +} medkit, {@code S} shotgun.
     */
    static Level parse(String text) {
        List<String> rows = text.strip().lines().map(String::strip).toList();
        int height = rows.size(), width = rows.get(0).length();
        int[] walls = new int[width * height];
        List<Thing> things = new ArrayList<>();
        for (int y = 0; y < height; y++) {
            String row = rows.get(y);
            if (row.length() != width) {
                throw new IllegalArgumentException(
                        "row " + (y + 1) + " has " + row.length() + " cells, the first has " + width);
            }
            for (int x = 0; x < width; x++) {
                char c = row.charAt(x);
                Kind kind = switch (c) {
                    case 'P' -> Kind.PLAYER;
                    case 'M' -> Kind.MONSTER;
                    case '+' -> Kind.MEDKIT;
                    case 'S' -> Kind.SHOTGUN;
                    case 'D' -> Kind.DOOR;
                    case 'W' -> Kind.PUSHWALL;
                    default -> null;
                };
                if (kind != null) {
                    things.add(new Thing(kind, x, y));
                } else if (WALLS.indexOf(c) >= 0) {
                    walls[y * width + x] = WALLS.indexOf(c);
                } else {
                    throw new IllegalArgumentException("unknown character '" + c + "' " + at(x, y));
                }
            }
        }
        return new Level(width, height, walls, things);
    }

    /** The wall material at a cell, or FLOOR. Doors and pushwalls stand on floor. Outside is wall. */
    int wall(int x, int y) {
        return x < 0 || y < 0 || x >= width || y >= height ? BRICK : walls[y * width + x];
    }

    boolean isWall(int x, int y) {
        return wall(x, y) != FLOOR;
    }

    List<Thing> all(Kind kind) {
        return things.stream().filter(t -> t.kind == kind).toList();
    }

    Thing player() {
        return all(Kind.PLAYER).get(0);
    }

    boolean has(Kind kind, int x, int y) {
        return things.stream().anyMatch(t -> t.kind == kind && t.x == x && t.y == y);
    }

    /** True if the door's panel runs north to south, so that you walk through it east to west. */
    boolean doorRunsNorthSouth(int x, int y) {
        return isWall(x, y - 1) && isWall(x, y + 1);
    }

    private void validate() {
        check(width >= 3 && height >= 3 && width <= MAX_SIZE && height <= MAX_SIZE,
                "a level is 3 to " + MAX_SIZE + " cells each way, not " + width + "x" + height);
        for (int y = 0; y < height; y++) {
            for (int x = 0; x < width; x++) {
                boolean edge = x == 0 || y == 0 || x == width - 1 || y == height - 1;
                check(!edge || isWall(x, y), "the outer edge must be wall " + at(x, y));
            }
        }
        check(all(Kind.PLAYER).size() == 1, "a level needs exactly one player");
        check(all(Kind.PUSHWALL).size() <= MAX_PUSHWALLS, "at most " + MAX_PUSHWALLS + " pushwalls");
        for (Thing d : all(Kind.DOOR)) {
            boolean ns = isWall(d.x, d.y - 1) && isWall(d.x, d.y + 1)
                    && !isWall(d.x - 1, d.y) && !isWall(d.x + 1, d.y);
            boolean ew = isWall(d.x - 1, d.y) && isWall(d.x + 1, d.y)
                    && !isWall(d.x, d.y - 1) && !isWall(d.x, d.y + 1);
            check(ns || ew, "a door needs wall on two opposite sides and floor on the others " + at(d.x, d.y));
        }
    }

    private static void check(boolean ok, String message) {
        if (!ok) {
            throw new IllegalArgumentException(message);
        }
    }

    private static String at(int x, int y) {
        return "at column " + (x + 1) + ", row " + (y + 1);
    }

    @Override public String toString() {
        StringBuilder out = new StringBuilder();
        for (int y = 0; y < height; y++) {
            for (int x = 0; x < width; x++) {
                char c = WALLS.charAt(wall(x, y));
                for (Thing t : things) {
                    if (t.x == x && t.y == y) {
                        c = "PM+SDW".charAt(t.kind.ordinal());
                    }
                }
                out.append(c);
            }
            out.append('\n');
        }
        return out.toString();
    }
}
