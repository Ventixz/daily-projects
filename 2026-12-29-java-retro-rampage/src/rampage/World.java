package rampage;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;

/**
 * The game's rules. Knows nothing about screens, keys, clocks or speakers: one call to {@link #step} is one
 * sixtieth of a second, and the same level, seed and inputs always give the same game.
 */
final class World {
    static final double TICK = 1.0 / 60;
    static final double EYE = 1e-9;

    enum Sound { PISTOL, SHOTGUN, HIT, GROAN, DEATH, SWIPE, HURT, DOOR, SLIDE, THUD, SQUELCH, MEDKIT, PICKUP, SWITCH, DIE }

    /** A sound and where it came from. */
    record Noise(Sound sound, double x, double y) {}

    enum Weapon {
        PISTOL(10, 1, 0, 0.28), SHOTGUN(12, 6, 0.13, 0.75);

        final double damage, spread, cooldown;
        final int pellets;

        Weapon(double damage, int pellets, double spread, double cooldown) {
            this.damage = damage;
            this.pellets = pellets;
            this.spread = spread;
            this.cooldown = cooldown;
        }
    }

    enum Mood { IDLE, CHASE, ATTACK, HURT, DEAD }

    static class Actor {
        double x, y, health;
        final double radius;

        Actor(double x, double y, double radius, double health) {
            this.x = x;
            this.y = y;
            this.radius = radius;
            this.health = health;
        }

        boolean dead() {
            return health <= 0;
        }

        int cellX() {
            return (int) x;
        }

        int cellY() {
            return (int) y;
        }
    }

    static final class Player extends Actor {
        static final double SPEED = 3, MAX_HEALTH = 100;
        double angle;
        Weapon weapon = Weapon.PISTOL;
        int shells;
        /** Seconds since the last shot. */
        double sinceShot = 10;
        /** Distance walked, for the bobbing weapon. */
        double walked;

        Player(double x, double y) {
            super(x, y, 0.25, MAX_HEALTH);
        }
    }

    static final class Monster extends Actor {
        static final double SPEED = 2.2, REACH = 0.95, WINDUP = 0.3, SWING = 0.7, FLINCH = 0.12;
        Mood mood = Mood.IDLE;
        /** Seconds in this mood. */
        double time;

        Monster(double x, double y) {
            super(x, y, 0.3, 50);
        }

        void enter(Mood next) {
            mood = next;
            time = 0;
        }
    }

    static final class Door {
        static final double SPEED = 2, STAY = 2.5;
        final int x, y;
        final boolean northSouth;
        /** 0 is shut, 1 is open. */
        double open;
        boolean opening;
        double wait;

        Door(int x, int y, boolean northSouth) {
            this.x = x;
            this.y = y;
            this.northSouth = northSouth;
        }
    }

    static final class Pushwall {
        static final double SPEED = 0.8, EFFORT = 0.3;
        double x, y;
        int dx, dy;
        double left;
        boolean used;

        Pushwall(double x, double y) {
            this.x = x;
            this.y = y;
        }

        boolean moving() {
            return left > 0;
        }

        int cell(int width) {
            return (int) Math.round(y) * width + (int) Math.round(x);
        }
    }

    record Pickup(Level.Kind kind, double x, double y) {}

    final Level level;
    final Player player;
    final List<Monster> monsters = new ArrayList<>();
    final List<Door> doors = new ArrayList<>();
    final List<Pushwall> pushwalls = new ArrayList<>();
    final List<Pickup> pickups = new ArrayList<>();
    /** What was heard during the last tick. */
    final List<Noise> noises = new ArrayList<>();
    final RayCaster caster = new RayCaster(this);
    /** Seconds since the player was last hurt, or picked something up. For the screen flashes. */
    double sinceHurt = 10, sincePickup = 10;
    boolean finished;

    private final Random random;
    private final Door[] doorAt;
    private Flow toPlayer;
    private int[] flowKey;
    private double effort;

    World(Level level, long seed) {
        this.level = level;
        this.random = new Random(seed);
        this.doorAt = new Door[level.width * level.height];
        Level.Thing start = level.player();
        player = new Player(start.x() + 0.5, start.y() + 0.5);
        for (Level.Thing t : level.things) {
            double x = t.x() + 0.5, y = t.y() + 0.5;
            switch (t.kind()) {
                case PLAYER -> { }
                case MONSTER -> monsters.add(new Monster(x, y));
                case MEDKIT, SHOTGUN -> pickups.add(new Pickup(t.kind(), x, y));
                case PUSHWALL -> pushwalls.add(new Pushwall(t.x(), t.y()));
                case DOOR -> {
                    Door door = new Door(t.x(), t.y(), level.doorRunsNorthSouth(t.x(), t.y()));
                    doors.add(door);
                    doorAt[t.y() * level.width + t.x()] = door;
                }
            }
        }
        double longest = 0;
        for (int quarter = 0; quarter < 4; quarter++) { // face the longest view
            double angle = quarter * Math.PI / 2;
            double view = sight(player.x, player.y, angle);
            if (view > longest + 1e-6) {
                longest = view;
                player.angle = angle;
            }
        }
    }

    /** Takes health and weapon over from the level before. */
    void inherit(Player before) {
        player.health = before.health;
        player.weapon = before.weapon;
        player.shells = before.shells;
    }

    void step(Input input) {
        noises.clear();
        if (finished) {
            return;
        }
        sinceHurt += TICK;
        sincePickup += TICK;
        if (!player.dead()) {
            stepPlayer(input);
        }
        for (Monster m : monsters) {
            stepMonster(m);
        }
        for (Door d : doors) {
            stepDoor(d);
        }
        for (Pushwall w : pushwalls) {
            stepPushwall(w);
        }
        if (!player.dead()) {
            pickups.removeIf(this::take);
        }
    }

    // ---- the player

    private void stepPlayer(Input in) {
        player.angle = StrictMath.IEEEremainder(player.angle + in.turn(), 2 * Math.PI);
        // Walking diagonally must not be faster than walking straight.
        double scale = Player.SPEED * TICK / Math.max(1, Math.hypot(in.forward(), in.strafe()));
        double cos = StrictMath.cos(player.angle), sin = StrictMath.sin(player.angle);
        double dx = (cos * in.forward() - sin * in.strafe()) * scale;
        double dy = (sin * in.forward() + cos * in.strafe()) * scale;
        double fromX = player.x, fromY = player.y;
        Pushwall leaning = null;
        if (!slide(player, dx, 0)) {
            leaning = touch((int) Math.signum(dx), 0);
        }
        if (!slide(player, 0, dy)) {
            Pushwall other = touch(0, (int) Math.signum(dy));
            leaning = leaning == null ? other : leaning;
        }
        if (leaning == null) {
            effort = 0;
        }
        player.walked += Math.hypot(player.x - fromX, player.y - fromY);
        player.sinceShot += TICK;
        if (in.fire() && player.sinceShot >= player.weapon.cooldown) {
            fire();
        }
    }

    /** The player walks against something: doors open, the exit switch ends the level, pushwalls give way. */
    private Pushwall touch(int dx, int dy) {
        double reach = player.radius + 0.02;
        int x = (int) (player.x + dx * reach), y = (int) (player.y + dy * reach);
        if (level.wall(x, y) == Level.EXIT) {
            finished = true;
            noise(Sound.SWITCH, x + 0.5, y + 0.5);
        }
        openDoor(x, y);
        for (Pushwall w : pushwalls) {
            if (w.used || w.x != x || w.y != y) {
                continue;
            }
            effort += TICK;
            // One at a time: Solver assumes that each has come to rest before the next one starts.
            if (effort >= Pushwall.EFFORT && pushwalls.stream().noneMatch(Pushwall::moving)) {
                int[] cells = pushwalls.stream().mapToInt(p -> p.cell(level.width)).toArray();
                w.left = Solver.slide(level, cells, x, y, dx, dy);
                w.used = w.left > 0;
                w.dx = dx;
                w.dy = dy;
                if (w.used) {
                    noise(Sound.SLIDE, x + 0.5, y + 0.5);
                }
            }
            return w;
        }
        return null;
    }

    private void fire() {
        Weapon weapon = player.weapon;
        player.sinceShot = 0;
        noise(weapon == Weapon.PISTOL ? Sound.PISTOL : Sound.SHOTGUN, player.x, player.y);
        for (int i = 0; i < weapon.pellets; i++) {
            double angle = player.angle + (random.nextDouble() * 2 - 1) * weapon.spread;
            Monster hit = target(angle);
            if (hit != null) {
                hurt(hit, weapon.damage);
            }
        }
        if (weapon == Weapon.SHOTGUN && --player.shells == 0) {
            player.weapon = Weapon.PISTOL;
        }
        Flow flow = flow();
        for (Monster m : monsters) { // the shot is heard along the corridors, not through walls
            if (m.mood == Mood.IDLE && flow.distance(m.cellX(), m.cellY()) <= 10) {
                alert(m);
            }
        }
    }

    /** The first living monster in this direction that isn't behind something. */
    Monster target(double angle) {
        double dx = StrictMath.cos(angle), dy = StrictMath.sin(angle);
        double nearest = sight(player.x, player.y, angle);
        Monster result = null;
        for (Monster m : monsters) {
            double rx = m.x - player.x, ry = m.y - player.y;
            double along = rx * dx + ry * dy, aside = rx * dy - ry * dx;
            if (m.dead() || along <= 0 || Math.abs(aside) >= m.radius) {
                continue;
            }
            double entry = along - Math.sqrt(m.radius * m.radius - aside * aside);
            if (entry < nearest) {
                nearest = entry;
                result = m;
            }
        }
        return result;
    }

    private void hurt(Monster m, double damage) {
        if (m.dead()) {
            return;
        }
        m.health -= damage;
        noise(m.dead() ? Sound.DEATH : Sound.HIT, m.x, m.y);
        m.enter(m.dead() ? Mood.DEAD : Mood.HURT);
    }

    void hurtPlayer(double damage) {
        if (player.dead()) {
            return;
        }
        player.health = Math.max(0, player.health - damage);
        sinceHurt = 0;
        noise(player.dead() ? Sound.DIE : Sound.HURT, player.x, player.y);
    }

    private boolean take(Pickup p) {
        if (Math.hypot(p.x - player.x, p.y - player.y) > 0.5) {
            return false;
        }
        if (p.kind == Level.Kind.MEDKIT) {
            if (player.health >= Player.MAX_HEALTH) {
                return false; // leave it for later
            }
            player.health = Math.min(Player.MAX_HEALTH, player.health + 25);
            noise(Sound.MEDKIT, p.x, p.y);
        } else {
            player.weapon = Weapon.SHOTGUN;
            player.shells += 10;
            noise(Sound.PICKUP, p.x, p.y);
        }
        sincePickup = 0;
        return true;
    }

    // ---- monsters

    private void stepMonster(Monster m) {
        m.time += TICK;
        double distance = Math.hypot(player.x - m.x, player.y - m.y);
        switch (m.mood) {
            case IDLE -> {
                if (!player.dead() && sees(m)) {
                    alert(m);
                }
            }
            case CHASE -> {
                if (player.dead()) {
                    m.enter(Mood.IDLE);
                } else if (distance < Monster.REACH && sees(m)) {
                    m.enter(Mood.ATTACK);
                } else {
                    chase(m);
                }
            }
            case ATTACK -> {
                boolean strikes = m.time >= Monster.WINDUP && m.time - TICK < Monster.WINDUP;
                if (strikes) { // stepping back during the windup avoids the blow
                    noise(Sound.SWIPE, m.x, m.y);
                    if (distance < Monster.REACH && sees(m)) {
                        hurtPlayer(10);
                    }
                }
                if (m.time >= Monster.SWING) {
                    m.enter(Mood.CHASE);
                }
            }
            case HURT -> {
                if (m.time >= Monster.FLINCH) {
                    m.enter(Mood.CHASE);
                }
            }
            case DEAD -> { }
        }
    }

    private void alert(Monster m) {
        m.enter(Mood.CHASE);
        noise(Sound.GROAN, m.x, m.y);
    }

    private void chase(Monster m) {
        double goalX = player.x, goalY = player.y;
        int[] next = flow().next(m.cellX(), m.cellY());
        if (next != null) {
            goalX = next[0] + 0.5;
            goalY = next[1] + 0.5;
        } else if (m.cellX() != player.cellX() || m.cellY() != player.cellY()) {
            return; // walled off
        }
        double dx = goalX - m.x, dy = goalY - m.y, distance = Math.hypot(dx, dy);
        double step = Math.min(distance, Monster.SPEED * TICK);
        if (distance < EYE) {
            return;
        }
        boolean free = slide(m, dx / distance * step, 0) & slide(m, 0, dy / distance * step);
        if (!free && next != null) {
            openDoor(next[0], next[1]);
        }
    }

    boolean sees(Monster m) {
        double dx = player.x - m.x, dy = player.y - m.y;
        double distance = Math.hypot(dx, dy);
        return distance < EYE || caster.cast(m.x, m.y, dx / distance, dy / distance).distance() > distance;
    }

    /** How far you can see from a point before something is in the way. */
    double sight(double x, double y, double angle) {
        return caster.cast(x, y, StrictMath.cos(angle), StrictMath.sin(angle)).distance();
    }

    /** Distances to the player, worked out again only when the player or a wall changed cells. */
    private Flow flow() {
        int[] key = new int[1 + doors.size() + 2 * pushwalls.size()];
        int i = 0;
        key[i++] = player.cellY() * level.width + player.cellX();
        for (Door d : doors) {
            key[i++] = d.open >= 1 ? 1 : 0;
        }
        for (Pushwall w : pushwalls) { // the one or two cells it stands in
            key[i++] = (int) Math.floor(w.y) * level.width + (int) Math.floor(w.x);
            key[i++] = (int) Math.ceil(w.y) * level.width + (int) Math.ceil(w.x);
        }
        if (!Arrays.equals(key, flowKey)) {
            toPlayer = flowTo(player.cellX(), player.cellY());
            flowKey = key;
        }
        return toPlayer;
    }

    Flow flowTo(int x, int y) {
        return new Flow(level.width, level.height, x, y, this::cost);
    }

    private int cost(int x, int y) {
        if (level.isWall(x, y)) {
            return Flow.BLOCKED;
        }
        for (Pushwall w : pushwalls) {
            if (Math.abs(w.x - x) < 1 && Math.abs(w.y - y) < 1) {
                return Flow.BLOCKED;
            }
        }
        Door door = door(x, y);
        return door != null && door.open < 1 ? 3 : 1;
    }

    // ---- doors and pushwalls

    Door door(int x, int y) {
        return x < 0 || y < 0 || x >= level.width || y >= level.height ? null : doorAt[y * level.width + x];
    }

    private void openDoor(int x, int y) {
        Door d = door(x, y);
        if (d != null && !d.opening) {
            d.opening = true;
            d.wait = Door.STAY;
            noise(Sound.DOOR, x + 0.5, y + 0.5);
        }
    }

    private void stepDoor(Door d) {
        if (d.opening) {
            d.open = Math.min(1, d.open + Door.SPEED * TICK);
            if (d.open == 1) {
                d.wait = inDoorway(d) ? Door.STAY : d.wait - TICK;
                if (d.wait <= 0) {
                    d.opening = false;
                    noise(Sound.DOOR, d.x + 0.5, d.y + 0.5);
                }
            }
        } else {
            d.open = Math.max(0, d.open - Door.SPEED * TICK);
        }
    }

    private boolean inDoorway(Door d) {
        return overlaps(player, d.x, d.y)
                || monsters.stream().anyMatch(m -> !m.dead() && overlaps(m, d.x, d.y));
    }

    private void stepPushwall(Pushwall w) {
        if (!w.moving()) {
            return;
        }
        double step = Math.min(w.left, Pushwall.SPEED * TICK);
        w.left -= step;
        w.x += w.dx * step;
        w.y += w.dy * step;
        if (w.left < EYE) {
            w.left = 0;
            w.x = Math.round(w.x);
            w.y = Math.round(w.y);
            noise(Sound.THUD, w.x + 0.5, w.y + 0.5);
        }
        shove(player, w, step);
        for (Monster m : monsters) {
            shove(m, w, step);
        }
    }

    /** A moving wall takes along whoever is in front of it, and crushes them when there is no room left. */
    private void shove(Actor a, Pushwall w, double step) {
        if (a.dead() || !overlaps(a, w.x, w.y)) {
            return;
        }
        a.x += w.dx * step;
        a.y += w.dy * step;
        if (blocked(a, a.x + w.dx * 0.01, a.y + w.dy * 0.01)) {
            noise(Sound.SQUELCH, a.x, a.y);
            if (a instanceof Monster m) {
                hurt(m, m.health);
            } else {
                hurtPlayer(player.health);
            }
        }
    }

    // ---- moving about

    /** Moves along one axis up to the first obstacle. Returns false if there was one. */
    private boolean slide(Actor a, double dx, double dy) {
        if (dx == 0 && dy == 0) {
            return true;
        }
        if (!obstructed(a, a.x + dx, a.y + dy)) {
            a.x += dx;
            a.y += dy;
            return true;
        }
        double free = 0, stuck = 1;
        for (int i = 0; i < 12; i++) {
            double middle = (free + stuck) / 2;
            if (obstructed(a, a.x + dx * middle, a.y + dy * middle)) {
                stuck = middle;
            } else {
                free = middle;
            }
        }
        a.x += dx * free;
        a.y += dy * free;
        return false;
    }

    private boolean obstructed(Actor a, double x, double y) {
        if (blocked(a, x, y) || a != player && !player.dead() && crowds(a, player, x, y)) {
            return true;
        }
        for (Monster m : monsters) {
            if (m != a && !m.dead() && crowds(a, m, x, y)) {
                return true;
            }
        }
        return false;
    }

    /** Too close, and getting closer: two who already overlap may always walk apart. */
    private static boolean crowds(Actor a, Actor b, double x, double y) {
        double then = Math.hypot(x - b.x, y - b.y);
        return then < a.radius + b.radius && then < Math.hypot(a.x - b.x, a.y - b.y);
    }

    /** Would this actor be in a wall, a door that isn't fully open, or a pushwall? */
    boolean blocked(Actor a, double x, double y) {
        double r = a.radius - EYE;
        for (int cy = (int) Math.floor(y - r); cy <= (int) Math.floor(y + r); cy++) {
            for (int cx = (int) Math.floor(x - r); cx <= (int) Math.floor(x + r); cx++) {
                Door door = door(cx, cy);
                if (level.isWall(cx, cy) || door != null && door.open < 1) {
                    return true;
                }
            }
        }
        for (Pushwall w : pushwalls) {
            // Somebody behind a wall that is moving off overlaps by a rounding error at most.
            if (x + r > w.x && x - r < w.x + 1 && y + r > w.y && y - r < w.y + 1) {
                return true;
            }
        }
        return false;
    }

    private static boolean overlaps(Actor a, double cellX, double cellY) {
        double r = a.radius - EYE;
        return a.x + r > cellX && a.x - r < cellX + 1 && a.y + r > cellY && a.y - r < cellY + 1;
    }

    private void noise(Sound sound, double x, double y) {
        noises.add(new Noise(sound, x, y));
    }

    int kills() {
        return (int) monsters.stream().filter(Actor::dead).count();
    }
}
