package rampage;

import static rampage.Tests.*;

import java.util.Random;

final class RayTests {
    /** Compares the clever ray with one that creeps forward in tiny steps and asks "am I inside something?". */
    static void raysAgreeWithCreepingForwardTest() {
        Random random = new Random(3);
        int doors = 0, pushwalls = 0;
        for (int round = 0; round < 1500; round++) {
            World world = new World(LevelGenerator.generate(round % 60, 1 + round % 10), 1);
            for (World.Door d : world.doors) {
                d.open = random.nextInt(3) / 2.0 * random.nextDouble();
            }
            for (World.Pushwall w : world.pushwalls) {
                w.x += random.nextDouble();
            }
            double x, y;
            do {
                x = 1 + random.nextDouble() * (world.level.width - 2);
                y = 1 + random.nextDouble() * (world.level.height - 2);
            } while (solid(world, x, y) != null);
            double angle = round % 10 == 0 ? random.nextInt(4) * Math.PI / 2 : random.nextDouble() * 7;
            double dx = Math.cos(angle), dy = Math.sin(angle), step = 0.0005, t = 0;
            if (round % 20 == 0) { // exactly along the grid, where dividing gives infinity
                dx = Math.rint(dx);
                dy = Math.rint(dy);
            }
            RayCaster.Surface found = null;
            while (found == null) {
                t += step;
                found = solid(world, x + dx * t, y + dy * t);
                World.Door before = world.door((int) (x + dx * (t - step)), (int) (y + dy * (t - step)));
                if (found == null && before != null) {
                    double was = before.northSouth ? x + dx * (t - step) - before.x : y + dy * (t - step) - before.y;
                    double is = before.northSouth ? x + dx * t - before.x : y + dy * t - before.y;
                    double across = before.northSouth ? y + dy * t - before.y : x + dx * t - before.x;
                    if ((was - 0.5) * (is - 0.5) <= 0 && across >= before.open) {
                        found = RayCaster.Surface.DOOR;
                    }
                }
            }
            RayCaster.Hit hit = world.caster.cast(x, y, dx, dy);
            if (Math.abs(hit.distance() - t) > 2 * step && !grazes(world, x, y, dx, dy, Math.min(t, hit.distance()))) {
                throw new AssertionError("round " + round + ": creeping " + t + ", ray " + hit);
            }
            check(hit.u() >= 0 && hit.u() < 1, "u is " + hit.u());
            doors += hit.surface() == RayCaster.Surface.DOOR ? 1 : 0;
            pushwalls += hit.surface() == RayCaster.Surface.PUSHWALL ? 1 : 0;
        }
        check(doors > 50 && pushwalls > 10, "hit " + doors + " doors and " + pushwalls + " pushwalls");
    }

    private static RayCaster.Surface solid(World world, double x, double y) {
        if (world.level.isWall((int) x, (int) y)) {
            return RayCaster.Surface.WALL;
        }
        for (World.Pushwall w : world.pushwalls) {
            if (x > w.x && x < w.x + 1 && y > w.y && y < w.y + 1) {
                return RayCaster.Surface.PUSHWALL;
            }
        }
        return null;
    }

    /** Creeping can step over a corner. Then a ray a hair to the left or right must see what this one saw. */
    private static boolean grazes(World world, double x, double y, double dx, double dy, double nearer) {
        double min = Double.MAX_VALUE, max = 0;
        for (double shift : new double[] {-0.002, 0.002}) {
            double t = world.caster.cast(x - dy * shift, y + dx * shift, dx, dy).distance();
            min = Math.min(min, t);
            max = Math.max(max, t);
        }
        return Math.abs(min - nearer) < 0.05 && max - min > 0.002;
    }

    static void hitsSayWhichSurfaceAndWhereTest() {
        World world = new World(Level.parse("#######\n#P.D..%\n#######"), 1);
        RayCaster.Hit door = world.caster.cast(1.5, 1.25, 1, 0);
        equal(RayCaster.Surface.DOOR, door.surface(), "door");
        near(2, door.distance(), 1e-9, "the panel stands in the middle of its cell");
        near(0.25, door.u(), 1e-9, "across the door");
        world.doors.get(0).open = 0.2;
        near(0.05, world.caster.cast(1.5, 1.25, 1, 0).u(), 1e-9, "the picture moves with the door");
        world.doors.get(0).open = 0.3;
        RayCaster.Hit wall = world.caster.cast(1.5, 1.25, 1, 0);
        equal(RayCaster.Surface.WALL, wall.surface(), "through the gap");
        equal(Level.STONE, wall.material(), "material");
        near(4.5, wall.distance(), 1e-9, "distance");
        equal(RayCaster.Surface.JAMB, world.caster.cast(3.2, 1.5, 0, 1).surface(), "beside the door");
        near(2.25, world.caster.cast(1.5, 1.25, 2, 0).distance(), 1e-9, "distance counts in direction lengths");
    }
}
