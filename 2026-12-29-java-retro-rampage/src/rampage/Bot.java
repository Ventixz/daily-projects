package rampage;

import java.util.List;

/**
 * Plays the game through the same {@link Input} a person uses: shoot what's in sight, otherwise walk to the exit.
 * It runs the demo and finishes hundreds of levels in the tests. It knows the map, but it turns at a human pace.
 */
final class Bot {
    private static final double TURN = 3.5 * World.TICK;

    private final World world;
    private final int exitX, exitY, standX, standY;
    private Flow toExit;
    private int age;
    private World.Monster enemy;

    Bot(World world) {
        this.world = world;
        Level level = world.level;
        Flow fromPlayer = world.flowTo(world.player.cellX(), world.player.cellY());
        int best = Flow.FAR;
        int[] found = null;
        for (int y = 0; y < level.height; y++) {
            for (int x = 0; x < level.width; x++) {
                for (int[] d : Solver.SIDES) {
                    if (level.wall(x + d[0], y + d[1]) == Level.EXIT && fromPlayer.distance(x, y) < best) {
                        best = fromPlayer.distance(x, y);
                        found = new int[] {x + d[0], y + d[1], x, y};
                    }
                }
            }
        }
        if (found == null) {
            throw new IllegalArgumentException("the exit can't be reached");
        }
        exitX = found[0];
        exitY = found[1];
        standX = found[2];
        standY = found[3];
    }

    Input next() {
        World.Player me = world.player;
        // Stay with one enemy. Always taking the nearest means turning to and fro between two, hitting neither.
        if (enemy != null && (enemy.dead() || !world.sees(enemy))) {
            enemy = null;
        }
        double nearest = enemy == null ? 9 : Math.hypot(enemy.x - me.x, enemy.y - me.y);
        for (World.Monster m : enemy == null ? world.monsters : List.<World.Monster>of()) {
            double distance = Math.hypot(m.x - me.x, m.y - me.y);
            if (!m.dead() && distance < nearest && world.sees(m)) {
                nearest = distance;
                enemy = m;
            }
        }
        if (enemy != null) {
            double turn = turnTo(enemy.x, enemy.y);
            boolean aimed = world.target(me.angle) != null;
            return new Input(nearest < 2.2 ? -1 : 0, 0, clamp(turn, TURN), aimed);
        }
        if (toExit == null || age++ % 30 == 0) { // doors open and shut, so look again now and then
            toExit = world.flowTo(standX, standY);
        }
        double goalX = exitX + 0.5, goalY = exitY + 0.5;
        int[] step = toExit.next(me.cellX(), me.cellY());
        if (step != null) {
            goalX = step[0] + 0.5;
            goalY = step[1] + 0.5;
        }
        double turn = turnTo(goalX, goalY);
        // Walk in the direction of the goal whatever way we're looking; slower while turning.
        double speed = Math.abs(turn) > 0.6 ? 0.25 : 1;
        return new Input(Math.cos(turn) * speed, Math.sin(turn) * speed, clamp(turn, TURN), false);
    }

    private double turnTo(double x, double y) {
        double angle = Math.atan2(y - world.player.y, x - world.player.x);
        return Math.IEEEremainder(angle - world.player.angle, 2 * Math.PI);
    }

    private static double clamp(double value, double limit) {
        return Math.max(-limit, Math.min(limit, value));
    }
}
