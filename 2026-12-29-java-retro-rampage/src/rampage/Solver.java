package rampage;

import java.util.ArrayDeque;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/**
 * Proves that a level can't be spoiled. Pushwalls move once and never come back, so pushing one the wrong way
 * could seal the exit. This tries every order and direction of pushes and checks the exit after each.
 */
final class Solver {
    static final int[][] SIDES = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}};
    static final int SLIDE = 2;

    /** Null if the level is fine, otherwise what is wrong with it. */
    static String problem(Level level) {
        return new Solver(level).run();
    }

    private final Level level;
    private final int[] start;

    private Solver(Level level) {
        this.level = level;
        this.start = level.all(Level.Kind.PUSHWALL).stream().mapToInt(t -> cell(t.x(), t.y())).toArray();
    }

    /** Where the pushwalls are now, and one cell the player can reach. */
    private record State(List<Integer> walls, int region) {}

    private String run() {
        boolean[] everReached = new boolean[level.width * level.height];
        Set<State> seen = new HashSet<>();
        ArrayDeque<int[][]> todo = new ArrayDeque<>();
        todo.add(new int[][] {start.clone(), {cell(level.player().x(), level.player().y())}});
        while (!todo.isEmpty()) {
            int[][] next = todo.remove();
            int[] walls = next[0];
            boolean[] reached = flood(walls, next[1][0]);
            int lowest = 0;
            while (!reached[lowest]) {
                lowest++;
            }
            if (!seen.add(new State(Arrays.stream(walls).boxed().toList(), lowest))) {
                continue;
            }
            if (!touchesExit(reached)) {
                return seen.size() == 1 ? "the exit can't be reached" : "a pushwall can seal off the exit";
            }
            for (int i = 0; i < reached.length; i++) {
                everReached[i] |= reached[i];
            }
            for (int w = 0; w < walls.length; w++) {
                if (walls[w] != start[w]) {
                    continue; // moved already
                }
                int x = walls[w] % level.width, y = walls[w] / level.width;
                for (int[] d : SIDES) {
                    int from = cell(x - d[0], y - d[1]);
                    int steps = reached[from] ? slide(level, walls, x, y, d[0], d[1]) : 0;
                    int[] moved = walls.clone();
                    boolean[] during = reached.clone(); // where the player can be while the wall is moving
                    for (int step = 1; step <= steps; step++) {
                        moved[w] = cell(x + d[0] * step, y + d[1] * step);
                        if (step < steps) {
                            boolean[] now = flood(moved, from);
                            for (int i = 0; i < now.length; i++) {
                                during[i] |= now[i];
                            }
                        }
                    }
                    if (steps > 0) {
                        todo.add(new int[][] {moved, {from}});
                        for (int[] side : SIDES) { // the player may have run past it and be shut in on any side
                            int beside = moved[w] + side[1] * level.width + side[0];
                            if (during[beside]) {
                                todo.add(new int[][] {moved, {beside}});
                            }
                        }
                    }
                }
            }
        }
        for (Level.Thing t : level.things) {
            boolean movable = t.kind() == Level.Kind.PUSHWALL;
            if (!movable && !everReached[cell(t.x(), t.y())]) {
                return "nobody can get to the " + t.kind() + " at " + t.x() + "," + t.y();
            }
        }
        return null;
    }

    /** How many cells a pushwall moves. The game uses this too, so the proof is about the real rule. */
    static int slide(Level level, int[] pushwalls, int x, int y, int dx, int dy) {
        int steps = 0;
        while (steps < SLIDE) {
            int nx = x + dx * (steps + 1), ny = y + dy * (steps + 1);
            int cell = ny * level.width + nx;
            if (level.isWall(nx, ny) || level.has(Level.Kind.DOOR, nx, ny)
                    || Arrays.stream(pushwalls).anyMatch(p -> p == cell)) {
                break;
            }
            steps++;
        }
        return steps;
    }

    private boolean[] flood(int[] walls, int from) {
        boolean[] reached = new boolean[level.width * level.height];
        ArrayDeque<Integer> todo = new ArrayDeque<>();
        reached[from] = true;
        todo.add(from);
        while (!todo.isEmpty()) {
            int c = todo.remove();
            for (int[] d : SIDES) {
                int x = c % level.width + d[0], y = c / level.width + d[1], n = cell(x, y);
                if (!level.isWall(x, y) && !reached[n] && Arrays.stream(walls).noneMatch(p -> p == n)) {
                    reached[n] = true;
                    todo.add(n);
                }
            }
        }
        return reached;
    }

    private boolean touchesExit(boolean[] reached) {
        for (int c = 0; c < reached.length; c++) {
            for (int[] d : SIDES) {
                if (reached[c] && level.wall(c % level.width + d[0], c / level.width + d[1]) == Level.EXIT) {
                    return true;
                }
            }
        }
        return false;
    }

    private int cell(int x, int y) {
        return y * level.width + x;
    }
}
