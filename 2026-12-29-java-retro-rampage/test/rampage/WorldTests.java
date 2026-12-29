package rampage;

import static rampage.Tests.*;

import java.util.Random;

final class WorldTests {
    private static final Input AHEAD = new Input(1, 0, 0, false), FIRE = new Input(0, 0, 0, true);

    private static World world(String... rows) {
        return new World(Level.parse(String.join("\n", rows)), 1);
    }

    private static void run(World world, double seconds, Input input) {
        for (int i = 0; i < Math.round(seconds / World.TICK); i++) {
            world.step(input);
        }
    }

    private static boolean heard(World world, World.Sound sound) {
        return world.noises.stream().anyMatch(n -> n.sound() == sound);
    }

    static void nobodyEverEndsUpInAWallTest() {
        for (int seed = 0; seed < 120; seed++) {
            World world = new World(LevelGenerator.generate(seed, 1 + seed % 12), seed);
            Random random = new Random(seed);
            Input input = Input.NONE;
            for (int tick = 0; tick < 3000; tick++) {
                if (tick % 20 == 0) {
                    input = new Input(random.nextInt(4) > 0 ? 1 : -1, random.nextInt(3) - 1,
                            (random.nextDouble() - 0.5) * 0.2, random.nextInt(4) == 0);
                }
                world.player.health = 100;
                world.step(input);
                check(!world.blocked(world.player, world.player.x, world.player.y),
                        "player in a wall, seed " + seed + ", tick " + tick);
                for (World.Monster m : world.monsters) {
                    check(m.dead() || !world.blocked(m, m.x, m.y), "monster in a wall, seed " + seed);
                }
            }
        }
    }

    static void theBotFinishesEveryLevelTest() {
        int survived = 0, levels = 250;
        Campaign campaign = new Campaign();
        for (int n = 1; n <= levels; n++) {
            World world = n <= campaign.handmade() ? new World(campaign.level(n, 1), n)
                    : new World(LevelGenerator.generate(n, n % 14 + 1), n);
            Bot bot = new Bot(world);
            boolean died = false;
            int ticks = 0;
            while (!world.finished) {
                world.step(bot.next());
                if (world.player.dead()) { // carry on: this is about whether the level can be finished
                    died = true;
                    world.player.health = 100;
                }
                check(++ticks < 180 * 60, "stuck for three minutes in level\n" + world.level + "at "
                        + world.player.x + "," + world.player.y);
            }
            survived += died ? 0 : 1;
        }
        System.out.println("      the bot survived " + survived + " of " + levels + " levels");
        check(survived > levels / 2, "too hard");
    }

    static void theSameInputsGiveTheSameGameTest() {
        double[] ends = new double[3];
        for (int i = 0; i < 3; i++) {
            World world = new World(LevelGenerator.generate(4, 8), i == 2 ? 8 : 7);
            world.player.weapon = World.Weapon.SHOTGUN;
            world.player.shells = 1000;
            Bot bot = new Bot(world);
            for (int tick = 0; tick < 6000 && !world.finished; tick++) {
                world.player.health = 100;
                world.step(bot.next());
                ends[i] = ends[i] * 0.99 + world.player.x * 3 + world.player.y;
                for (World.Monster m : world.monsters) {
                    ends[i] += m.x * 3 + m.y + m.health;
                }
            }
        }
        equal(ends[0], ends[1], "same seed");
        check(ends[0] != ends[2], "another seed spreads the shot differently");
    }

    static void walkingDiagonallyIsNotFasterTest() {
        for (Input input : new Input[] {AHEAD, new Input(1, 1, 0, false), new Input(0, -1, 0, false)}) {
            World world = world("##########", "#........#", "#........#", "#...P....#", "#........#", "#........#", "##########");
            double x = world.player.x, y = world.player.y;
            run(world, 0.5, input);
            near(1.5, Math.hypot(world.player.x - x, world.player.y - y), 1e-6, "distance in half a second");
        }
        World world = world("#####", "#P..#", "#####");
        run(world, 1, new Input(0.5, 0, 0, false));
        near(3, world.player.x, 1e-6, "half speed");
    }

    static void theDirectionsAreRightTest() {
        World world = world("#######", "#.....#", "#.....#", "#P....#", "#.....#", "#######");
        near(0, world.player.angle, 0, "faces the longest view");
        world.step(new Input(0, 1, 0, false));
        check(world.player.y > 3.5, "right of east is south");
        world.step(new Input(0, 0, 0.1, false));
        check(world.player.angle > 0, "turning right goes from east to south");
    }

    static void wallsStopYouAndLetYouSlideAlongTest() {
        World world = world("######", "#P...#", "#....#", "######");
        world.player.angle = -Math.PI / 4;
        run(world, 3, AHEAD);
        near(1.25, world.player.y, 0.001, "stopped by the wall ahead");
        near(4.75, world.player.x, 0.001, "slid along it into the corner");
    }

    static void doorsOpenWaitAndCloseTest() {
        World world = world("########", "#P.D...#", "########");
        World.Door door = world.doors.get(0);
        run(world, 0.7, AHEAD);
        check(door.opening && door.open < 1, "opens when walked against");
        near(2.75, world.player.x, 0.01, "waits until it is open");
        run(world, 0.7, AHEAD);
        check(world.player.x > 3 && world.player.x < 4.2, "in the doorway");
        run(world, 10, Input.NONE);
        equal(1.0, door.open, "never closes on somebody");
        run(world, 0.7, AHEAD);
        run(world, World.Door.STAY + 0.6, Input.NONE);
        equal(0.0, door.open, "closes behind you");
    }

    static void theExitSwitchEndsTheLevelTest() {
        World world = world("#####", "#P..X", "#####");
        run(world, 0.6, AHEAD);
        check(!world.finished, "not there yet");
        run(world, 0.4, AHEAD);
        check(world.finished, "touched the switch");
    }

    static void pushwallsMoveOnceAndOneAtATimeTest() {
        World world = world("##########", "#PW......#", "#........#", "##########");
        world.player.angle = 0;
        World.Pushwall wall = world.pushwalls.get(0);
        run(world, 0.2, AHEAD);
        check(!wall.moving(), "a short bump isn't a push");
        run(world, 0.4, AHEAD);
        check(wall.moving(), "gives way");
        run(world, 4, AHEAD);
        equal(4.0, wall.x, "two cells further");
        check(!wall.moving() && wall.used, "at rest");
        near(3.75, world.player.x, 0.01, "and solid");
        run(world, 4, AHEAD);
        equal(4.0, wall.x, "only once");

        World two = world("########", "#P.....#", "#WW....#", "#......#", "#......#", "#......#", "########");
        two.player.angle = Math.PI / 2;
        run(two, 0.6, AHEAD);
        two.player.x = 2.5;
        two.player.y = 1.75;
        run(two, 0.8, AHEAD);
        check(two.pushwalls.get(0).moving() && !two.pushwalls.get(1).used, "the second waits for the first");
        run(two, 4, AHEAD);
        check(two.pushwalls.get(1).used, "then moves");
    }

    static void movingWallsShoveAndCrushTest() {
        World world = world("##########", "#PWM.....#", "##########");
        run(world, 5, AHEAD);
        World.Monster m = world.monsters.get(0);
        check(!m.dead() && m.x > 5.29, "shoved along to " + m.x);
        World tight = world("######", "#PWM.#", "######"); // room for the wall to move one cell, and none beyond
        run(tight, 5, AHEAD);
        check(tight.monsters.get(0).dead(), "crushed");
    }

    static void shotsHitTheNearestAndNothingBehindWallsTest() {
        World world = world("##########", "#P..M..M.#", "##########");
        run(world, 0.1, FIRE);
        near(40, world.monsters.get(0).health, 0, "the near one");
        near(50, world.monsters.get(1).health, 0, "the far one");
        World shut = world("##########", "#P..D..M.#", "##########");
        run(shut, 0.1, FIRE);
        near(50, shut.monsters.get(0).health, 0, "behind a door");
        World turned = world("########", "#P....M#", "########");
        turned.player.angle = Math.PI;
        run(turned, 0.1, FIRE);
        near(50, turned.monsters.get(0).health, 0, "behind the player");
        World aside = world("########", "#P....M#", "#......#", "########");
        aside.player.angle = 0.3 / 5 + 0.01;
        equal("null", String.valueOf(aside.target(aside.player.angle)), "just past the shoulder");
        check(aside.target(0.05) != null, "on the shoulder");
    }

    static void weaponsKeepTheirRhythmTest() {
        World world = world("#####", "#P..#", "#####");
        int shots = 0;
        for (int i = 0; i < 600; i++) {
            world.step(FIRE);
            shots += heard(world, World.Sound.PISTOL) ? 1 : 0;
        }
        check(shots >= 34 && shots <= 36, shots + " pistol shots in ten seconds");
        world.player.weapon = World.Weapon.SHOTGUN;
        world.player.shells = 2;
        run(world, 1.6, FIRE);
        equal(0, world.player.shells, "shells");
        equal(World.Weapon.PISTOL, world.player.weapon, "back to the pistol");
    }

    static void shotsAreHeardAlongCorridorsTest() {
        String[] rows = {"##########", "#P....##M#", "####.#####", "####....M#", "##########"};
        World world = world(rows);
        run(world, 1, Input.NONE);
        equal(World.Mood.IDLE, world.monsters.get(1).mood, "quiet so far");
        world.step(FIRE);
        equal(World.Mood.IDLE, world.monsters.get(0).mood, "near, but behind solid wall");
        equal(World.Mood.CHASE, world.monsters.get(1).mood, "round the corner");
    }

    static void monstersComeBiteAndCanBeDodgedTest() {
        World world = world("##########", "#P......M#", "##########");
        run(world, 0.05, Input.NONE);
        equal(World.Mood.CHASE, world.monsters.get(0).mood, "sees the player");
        double before = world.monsters.get(0).x;
        run(world, 1, Input.NONE);
        near(World.Monster.SPEED, before - world.monsters.get(0).x, 0.05, "walking speed");
        for (int i = 0; world.monsters.get(0).mood != World.Mood.ATTACK; i++) {
            check(i < 600, "never attacks");
            world.step(Input.NONE);
        }
        near(100, world.player.health, 0, "raising its arms doesn't hurt");
        World.Monster m = world.monsters.get(0);
        run(world, World.Monster.WINDUP + 0.05, Input.NONE);
        near(90, world.player.health, 0, "one blow");
        run(world, World.Monster.SWING - World.Monster.WINDUP - 0.1, Input.NONE);
        near(90, world.player.health, 0, "and only one");
        while (m.mood != World.Mood.ATTACK || m.time > 0.1) { // the next swing, not the rest of this one
            world.step(Input.NONE);
        }
        m.x += 0.4; // the player steps back
        run(world, World.Monster.WINDUP + 0.05, Input.NONE);
        near(90, world.player.health, 0, "dodged");
        run(world, 20, Input.NONE);
        check(world.player.dead(), "standing still is deadly");
        near(0, world.player.health, 0, "health doesn't go below zero");
    }

    static void nobodyWalksThroughAMonsterButOverlappingOnesPartTest() {
        World world = world("########", "#P..M..#", "########");
        world.monsters.get(0).health = 1e9;
        run(world, 2, AHEAD);
        check(world.player.x + 0.54 < world.monsters.get(0).x, "stopped by the monster");
        world.player.x = world.monsters.get(0).x - 0.2; // as after being shoved by a wall
        double x = world.player.x;
        run(world, 0.1, new Input(-1, 0, 0, false));
        near(0.3, x - world.player.x, 1e-6, "free to walk away");
    }

    static void monstersOpenDoorsAndComeAfterYouTest() {
        World world = world("##########", "#P..#....#", "#...#....#", "#...D...M#", "##########");
        world.monsters.get(0).enter(World.Mood.CHASE);
        run(world, 12, Input.NONE);
        check(world.player.health < 100, "the monster got here");
    }

    static void pickupsTest() {
        World world = world("########", "#P+.S..#", "########");
        run(world, 1.2, AHEAD);
        equal(1, world.pickups.size(), "a medkit is left alone in full health");
        equal(World.Weapon.SHOTGUN, world.player.weapon, "shotgun");
        equal(10, world.player.shells, "shells");
        world.hurtPlayer(10);
        run(world, 1.2, new Input(-1, 0, 0, false));
        equal(0, world.pickups.size(), "taken now");
        near(100, world.player.health, 0, "never above 100");
    }
}
