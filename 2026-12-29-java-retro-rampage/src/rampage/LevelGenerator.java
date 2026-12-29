package rampage;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Random;

/**
 * Makes up levels. The floor is split into rooms that share walls, the rooms are joined into a tree by doors,
 * and a few extra doors make loops. Some dead ends become secret rooms behind a pushwall.
 */
final class LevelGenerator {
    private static final int SMALLEST = 3;

    private record Room(int x, int y, int w, int h) {
        boolean contains(int cx, int cy) {
            return cx >= x && cy >= y && cx < x + w && cy < y + h;
        }
    }

    /** A wall cell with room {@code a} on one side and room {@code b} on the other. */
    private record Link(int x, int y, int a, int b, int dx, int dy) {}

    private final Random random;
    private final int width, height, depth;
    private final int[] walls;
    private final List<Room> rooms = new ArrayList<>();
    private final List<Level.Thing> things = new ArrayList<>();

    /** The same seed and depth always give the same level. Deeper levels are larger and fuller. */
    static Level generate(long seed, int depth) {
        Random random = new Random(seed * 1_000_003 + depth);
        while (true) {
            Level level = new LevelGenerator(random, depth).build();
            if (Solver.problem(level) == null) {
                return level;
            }
        }
    }

    private LevelGenerator(Random random, int depth) {
        this.random = random;
        this.depth = Math.min(depth, 12);
        width = 17 + this.depth;
        height = 15 + this.depth;
        walls = new int[width * height];
    }

    private Level build() {
        java.util.Arrays.fill(walls, Level.BRICK);
        split(1, 1, width - 2, height - 2);
        for (Room r : rooms) {
            paint(r);
        }
        List<List<Link>> joined = join();
        int start = random.nextInt(rooms.size());
        int[] steps = distances(joined, start);
        int exit = start;
        for (int r = 0; r < rooms.size(); r++) {
            if (steps[r] > steps[exit]) {
                exit = r;
            }
        }
        List<Integer> secrets = new ArrayList<>();
        for (int r = 0; r < rooms.size() && secrets.size() < 2; r++) {
            if (r != start && r != exit && joined.get(r).size() == 1 && roomToSlide(joined.get(r).get(0), r)) {
                secrets.add(r);
            }
        }
        for (int r = 0; r < rooms.size(); r++) {
            for (Link link : joined.get(r)) {
                if (link.a == r) {
                    boolean secret = secrets.contains(link.a) || secrets.contains(link.b);
                    walls[link.y * width + link.x] = Level.FLOOR;
                    if (secret) {
                        things.add(new Level.Thing(Level.Kind.PUSHWALL, link.x, link.y));
                    } else if (random.nextInt(4) > 0) { // the rest are open archways
                        things.add(new Level.Thing(Level.Kind.DOOR, link.x, link.y));
                    }
                }
            }
        }
        placeExit(rooms.get(exit));
        furnish(start, secrets);
        return new Level(width, height, walls, things);
    }

    private void split(int x, int y, int w, int h) {
        int most = 6 + random.nextInt(3);
        boolean canX = w >= 2 * SMALLEST + 1, canY = h >= 2 * SMALLEST + 1;
        if (w <= most && h <= most || !canX && !canY) {
            rooms.add(new Room(x, y, w, h));
        } else if (canX && (w > h || !canY)) {
            int at = SMALLEST + random.nextInt(w - 2 * SMALLEST);
            split(x, y, at, h);
            split(x + at + 1, y, w - at - 1, h);
        } else {
            int at = SMALLEST + random.nextInt(h - 2 * SMALLEST);
            split(x, y, w, at);
            split(x, y + at + 1, w, h - at - 1);
        }
    }

    private void paint(Room r) {
        int material = Level.BRICK + random.nextInt(3);
        for (int y = r.y - 1; y <= r.y + r.h; y++) {
            for (int x = r.x - 1; x <= r.x + r.w; x++) {
                walls[y * width + x] = r.contains(x, y) ? Level.FLOOR : material;
            }
        }
    }

    /** Kruskal: take the links in random order and keep those that join two parts, plus a few more. */
    private List<List<Link>> join() {
        List<Link> links = new ArrayList<>();
        for (int y = 1; y < height - 1; y++) {
            for (int x = 1; x < width - 1; x++) {
                for (int[] d : new int[][] {{1, 0}, {0, 1}}) {
                    int a = roomAt(x - d[0], y - d[1]), b = roomAt(x + d[0], y + d[1]);
                    if (roomAt(x, y) < 0 && a >= 0 && b >= 0 && a != b) {
                        links.add(new Link(x, y, a, b, d[0], d[1]));
                    }
                }
            }
        }
        Collections.shuffle(links, random);
        int[] part = new int[rooms.size()];
        List<List<Link>> joined = new ArrayList<>();
        for (int r = 0; r < part.length; r++) {
            part[r] = r;
            joined.add(new ArrayList<>());
        }
        int extra = rooms.size() / 5;
        for (Link link : links) {
            int a = part[link.a], b = part[link.b];
            boolean neighbours = joined.get(link.a).stream().anyMatch(l -> l.a == link.b || l.b == link.b);
            if (a == b && (extra == 0 || neighbours)) {
                continue;
            }
            if (a == b) {
                extra--;
            }
            for (int r = 0; r < part.length; r++) {
                if (part[r] == b) {
                    part[r] = a;
                }
            }
            joined.get(link.a).add(link);
            joined.get(link.b).add(link);
        }
        return joined;
    }

    private int[] distances(List<List<Link>> joined, int start) {
        int[] steps = new int[rooms.size()];
        java.util.Arrays.fill(steps, -1);
        steps[start] = 0;
        List<Integer> todo = new ArrayList<>(List.of(start));
        for (int i = 0; i < todo.size(); i++) {
            int r = todo.get(i);
            for (Link link : joined.get(r)) {
                int other = link.a == r ? link.b : link.a;
                if (steps[other] < 0) {
                    steps[other] = steps[r] + 1;
                    todo.add(other);
                }
            }
        }
        return steps;
    }

    /** The wall slides two cells into the room, so it takes a third to get past and a second row beside it. */
    private boolean roomToSlide(Link link, int room) {
        Room r = rooms.get(room);
        return link.dx != 0 ? r.w >= 3 && r.h >= 2 : r.h >= 3 && r.w >= 2;
    }

    private void placeExit(Room r) {
        List<int[]> spots = new ArrayList<>();
        for (int y = r.y - 1; y <= r.y + r.h; y++) {
            for (int x = r.x - 1; x <= r.x + r.w; x++) {
                boolean corner = (x < r.x || x >= r.x + r.w) && (y < r.y || y >= r.y + r.h);
                if (!r.contains(x, y) && !corner && walls[y * width + x] != Level.FLOOR && !besideOpening(x, y)
                        && onlyTouches(r, x, y)) {
                    spots.add(new int[] {x, y});
                }
            }
        }
        if (!spots.isEmpty()) { // without an exit the solver rejects the level and we start over
            int[] spot = spots.get(random.nextInt(spots.size()));
            walls[spot[1] * width + spot[0]] = Level.EXIT;
        }
    }

    private boolean besideOpening(int x, int y) {
        for (int[] d : Solver.SIDES) {
            int nx = x + d[0], ny = y + d[1];
            if (nx > 0 && ny > 0 && nx < width - 1 && ny < height - 1
                    && walls[ny * width + nx] == Level.FLOOR && roomAt(nx, ny) < 0) {
                return true;
            }
        }
        return false;
    }

    /** The switch must not stick out on the back, where it would be a shortcut from the next room. */
    private boolean onlyTouches(Room r, int x, int y) {
        for (int[] d : Solver.SIDES) {
            int other = roomAt(x + d[0], y + d[1]);
            if (other >= 0 && rooms.get(other) != r) {
                return false;
            }
        }
        return true;
    }

    private void furnish(int start, List<Integer> secrets) {
        Room home = rooms.get(start);
        put(Level.Kind.PLAYER, home);
        List<Room> guarded = new ArrayList<>();
        for (int i = 0; i < rooms.size(); i++) {
            Room r = rooms.get(i);
            if (secrets.contains(i)) {
                put(Level.Kind.MEDKIT, r);
                put(Level.Kind.SHOTGUN, r);
                continue;
            }
            if (r.w >= 5 && r.h >= 5) { // pillars, never against a wall, so nothing gets cut off
                int x = r.x + 1 + random.nextInt(r.w - 2), y = r.y + 1 + random.nextInt(r.h - 2);
                if (free(x, y)) {
                    walls[y * width + x] = Level.PANEL;
                }
            }
            if (i != start) {
                guarded.add(r);
            }
        }
        for (int i = 0; i < 4 + depth * 3 / 2 && !guarded.isEmpty(); i++) {
            put(Level.Kind.MONSTER, guarded.get(random.nextInt(guarded.size())));
        }
        for (int i = 0; i < 2 + depth / 3 && !guarded.isEmpty(); i++) {
            put(Level.Kind.MEDKIT, guarded.get(random.nextInt(guarded.size())));
        }
        if (random.nextInt(3) > 0) {
            put(Level.Kind.SHOTGUN, home);
        }
    }

    private void put(Level.Kind kind, Room r) {
        for (int attempt = 0; attempt < 50; attempt++) {
            int x = r.x + random.nextInt(r.w), y = r.y + random.nextInt(r.h);
            if (free(x, y)) {
                things.add(new Level.Thing(kind, x, y));
                return;
            }
        }
    }

    private boolean free(int x, int y) {
        return walls[y * width + x] == Level.FLOOR && things.stream().noneMatch(t -> t.x() == x && t.y() == y);
    }

    private int roomAt(int x, int y) {
        for (int i = 0; i < rooms.size(); i++) {
            if (rooms.get(i).contains(x, y)) {
                return i;
            }
        }
        return -1;
    }
}
