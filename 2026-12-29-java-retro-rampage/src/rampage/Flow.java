package rampage;

import java.util.Arrays;
import java.util.PriorityQueue;
import java.util.function.IntBinaryOperator;

/**
 * Walking distance from every cell to one goal (Dijkstra, run backwards from the goal). One search steers any
 * number of monsters: each steps to the neighbour with the smallest number.
 */
final class Flow {
    static final int BLOCKED = -1, FAR = Integer.MAX_VALUE;

    private final int width, height;
    private final int[] distance;
    private final IntBinaryOperator cost;

    /** {@code cost} says what it takes to enter a cell, or BLOCKED. */
    Flow(int width, int height, int goalX, int goalY, IntBinaryOperator cost) {
        this.width = width;
        this.height = height;
        this.cost = cost;
        distance = new int[width * height];
        Arrays.fill(distance, FAR);
        PriorityQueue<int[]> queue = new PriorityQueue<>((a, b) -> Integer.compare(a[1], b[1]));
        distance[goalY * width + goalX] = 0;
        queue.add(new int[] {goalY * width + goalX, 0});
        while (!queue.isEmpty()) {
            int[] next = queue.remove();
            int cell = next[0], x = cell % width, y = cell / width;
            if (next[1] > distance[cell]) {
                continue; // a shorter way here was found after this entry was queued
            }
            int enter = cost.applyAsInt(x, y);
            if (enter == BLOCKED) {
                continue;
            }
            for (int[] d : Solver.SIDES) {
                int nx = x + d[0], ny = y + d[1], n = ny * width + nx;
                if (nx < 0 || ny < 0 || nx >= width || ny >= height || cost.applyAsInt(nx, ny) == BLOCKED) {
                    continue;
                }
                if (next[1] + enter < distance[n]) {
                    distance[n] = next[1] + enter;
                    queue.add(new int[] {n, distance[n]});
                }
            }
        }
    }

    int distance(int x, int y) {
        return x < 0 || y < 0 || x >= width || y >= height ? FAR : distance[y * width + x];
    }

    /** The neighbouring cell to go to next as {x, y}, or null at the goal or when there is no way. */
    int[] next(int x, int y) {
        if (distance(x, y) == 0 || distance(x, y) == FAR) {
            return null;
        }
        int[] best = null;
        long bestTotal = Long.MAX_VALUE;
        for (int[] d : Solver.SIDES) {
            int nx = x + d[0], ny = y + d[1];
            if (distance(nx, ny) == FAR) {
                continue;
            }
            long total = (long) distance(nx, ny) + cost.applyAsInt(nx, ny);
            if (total < bestTotal) {
                bestTotal = total;
                best = new int[] {nx, ny};
            }
        }
        return best;
    }
}
