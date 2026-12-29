package rampage;

/** Follows a straight line through the grid to the first wall, door or pushwall. */
final class RayCaster {
    enum Surface { WALL, DOOR, JAMB, PUSHWALL }

    /**
     * What a ray ran into. {@code distance} counts in lengths of the direction that was passed in, {@code u}
     * is how far across the surface it hit, from 0 to 1, and {@code side} is true for surfaces facing north or
     * south.
     */
    record Hit(double distance, Surface surface, int material, double u, boolean side) {}

    private final World world;

    RayCaster(World world) {
        this.world = world;
    }

    Hit cast(double ox, double oy, double dx, double dy) {
        Hit hit = castGrid(ox, oy, dx, dy);
        for (World.Pushwall w : world.pushwalls) {
            Hit other = castBox(w, ox, oy, dx, dy);
            if (other != null && other.distance < hit.distance) {
                hit = other;
            }
        }
        return hit;
    }

    /** Amanatides and Woo: step from grid line to grid line, whichever comes first. */
    private Hit castGrid(double ox, double oy, double dx, double dy) {
        int x = (int) Math.floor(ox), y = (int) Math.floor(oy);
        int stepX = dx > 0 ? 1 : -1, stepY = dy > 0 ? 1 : -1;
        double perX = Math.abs(1 / dx), perY = Math.abs(1 / dy); // infinite when parallel, which works out
        double nextX = dx == 0 ? Double.POSITIVE_INFINITY : (dx > 0 ? x + 1 - ox : ox - x) * perX;
        double nextY = dy == 0 ? Double.POSITIVE_INFINITY : (dy > 0 ? y + 1 - oy : oy - y) * perY;
        double entered = 0;
        while (true) {
            World.Door door = world.door(x, y);
            if (door != null) {
                Hit hit = castDoor(door, ox, oy, dx, dy, entered, Math.min(nextX, nextY));
                if (hit != null) {
                    return hit;
                }
            }
            boolean side = nextY < nextX;
            if (side) {
                entered = nextY;
                nextY += perY;
                y += stepY;
            } else {
                entered = nextX;
                nextX += perX;
                x += stepX;
            }
            int material = world.level.wall(x, y);
            if (material != Level.FLOOR) {
                double across = side ? ox + dx * entered : oy + dy * entered;
                boolean jamb = door != null;
                return new Hit(entered, jamb ? Surface.JAMB : Surface.WALL, material, fraction(across), side);
            }
        }
    }

    /** A door is a thin panel in the middle of its cell that slides sideways into the wall. */
    private static Hit castDoor(
            World.Door door, double ox, double oy, double dx, double dy, double from, double to) {
        double t = door.northSouth ? (door.x + 0.5 - ox) / dx : (door.y + 0.5 - oy) / dy;
        if (!(t >= from && t <= to)) { // also when t isn't a number
            return null;
        }
        double across = door.northSouth ? oy + dy * t - door.y : ox + dx * t - door.x;
        if (across < door.open) {
            return null;
        }
        return new Hit(t, Surface.DOOR, 0, Math.min(across - door.open, 0.999999), !door.northSouth);
    }

    private static Hit castBox(World.Pushwall w, double ox, double oy, double dx, double dy) {
        double x1 = (w.x - ox) / dx, x2 = (w.x + 1 - ox) / dx;
        double y1 = (w.y - oy) / dy, y2 = (w.y + 1 - oy) / dy;
        if (dx == 0) {
            boolean between = ox > w.x && ox < w.x + 1;
            x1 = between ? Double.NEGATIVE_INFINITY : Double.POSITIVE_INFINITY;
            x2 = Double.POSITIVE_INFINITY;
        }
        if (dy == 0) {
            boolean between = oy > w.y && oy < w.y + 1;
            y1 = between ? Double.NEGATIVE_INFINITY : Double.POSITIVE_INFINITY;
            y2 = Double.POSITIVE_INFINITY;
        }
        double inX = Math.min(x1, x2), inY = Math.min(y1, y2);
        double in = Math.max(inX, inY), out = Math.min(Math.max(x1, x2), Math.max(y1, y2));
        if (in < 0 || in >= out) {
            return null;
        }
        boolean side = inY > inX;
        double across = side ? ox + dx * in - w.x : oy + dy * in - w.y;
        return new Hit(in, Surface.PUSHWALL, Level.STONE, fraction(across), side);
    }

    private static double fraction(double value) {
        return value - Math.floor(value);
    }
}
