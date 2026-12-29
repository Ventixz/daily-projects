package rampage;

import static rampage.Tests.*;

import java.util.Random;

final class LevelTests {
    static void aLevelSurvivesPrintingAndParsingTest() {
        for (int n = 1; n < 40; n++) {
            String text = new Campaign().level(n, 9).toString();
            equal(text, Level.parse(text).toString(), "level " + n);
        }
    }

    static void brokenLevelsAreRefusedTest() {
        rejects("row 2 has 4 cells", () -> Level.parse("#####\n#P.#\n#####"));
        rejects("unknown character '?' at column 3, row 2", () -> Level.parse("#####\n#P?.#\n#####"));
        rejects("outer edge", () -> Level.parse("#####\n#P...\n#####"));
        rejects("outer edge", () -> Level.parse("####D\n#P..#\n#####"));
        rejects("exactly one player", () -> Level.parse("#####\n#PP.#\n#####"));
        rejects("exactly one player", () -> Level.parse("#####\n#...#\n#####"));
        rejects("a door needs", () -> Level.parse("#####\n#PD.#\n#...#\n#####"));
        rejects("a door needs", () -> Level.parse("#####\n#PD##\n#####"));
        rejects("at most 4 pushwalls", () -> Level.parse("########\n#PWWWWW#\n########"));
        rejects("3 to 64", () -> Level.parse("#".repeat(65) + "\n#P" + ".".repeat(62) + "#\n" + "#".repeat(65)));
    }

    static void theSolverFindsLevelsThatCanBeSpoiledTest() {
        rejects("the exit can't be reached", () -> Campaign.read("######\n#P.#.X\n######"));
        // The pushwall slides along the only corridor and stays there.
        rejects("the exit can't be reached", () -> Campaign.read("#######\n#PW...X\n#######"));
        rejects("nobody can get to the MEDKIT", () -> Campaign.read("#######\n#P.X#+#\n#######"));
        // Harmless when pushed sideways, fatal when pushed down in front of the switch.
        rejects("can seal off the exit", () -> Campaign.read("""
                #######
                #..P..#
                #..W..#
                #.....#
                ###.###
                ###X###
                #######"""));
        Campaign.read("""
                #######
                #P....#
                #..W..#
                #.....#
                #.....#
                #.....#
                ###X###
                #######""");
    }

    static void theSolverKnowsYouCanRunAheadOfTheWallTest() {
        // The wall comes to rest in front of the niche on the right, where the player may have run in the meantime.
        String niche = """
                #########
                #....####
                #PW...###
                #....####
                #X#######""";
        rejects("can seal off the exit", () -> Campaign.read(niche));
        Campaign.read(niche.replace("...###", "..####"));

        // Here the way to the niche opens only while the wall is moving.
        rejects("can seal off the exit", () -> Campaign.read("""
                ########
                ###...##
                #P.W...#
                #X######"""));

        World world = new World(Level.parse(niche), 1); // and it can really be done
        world.player.angle = 0;
        while (!world.pushwalls.get(0).used) {
            world.step(new Input(1, 0, 0, false));
        }
        world.player.x = 1.5;
        double[][] way = {{1.5, 1.5}, {4.6, 1.5}, {4.6, 2.5}, {5.5, 2.5}};
        for (double[] p : way) {
            for (int i = 0; i < 90 && Math.hypot(p[0] - world.player.x, p[1] - world.player.y) > 0.06; i++) {
                double angle = Math.atan2(p[1] - world.player.y, p[0] - world.player.x);
                world.step(new Input(Math.cos(angle), Math.sin(angle), 0, false));
            }
        }
        for (int i = 0; i < 200; i++) {
            world.step(Input.NONE);
        }
        check(!world.player.dead() && world.player.x > 5, "alive in the niche");
        equal(4.0, world.pushwalls.get(0).x, "with the wall in front");
    }

    static void theSolverTriesPushesInEveryOrderTest() {
        // Each wall alone leaves a way round. Only both together close the corridor.
        String two = """
                #########
                #..P....#
                #..WW...#
                #.......#
                ###..####
                ###..####
                ####X####
                #########""";
        rejects("can seal off the exit", () -> Campaign.read(two));
        Campaign.read(two.replace("WW", "W."));
        Campaign.read(two.replace("WW", ".."));
    }

    static void slidingStopsAtTheFirstObstacleTest() {
        Level level = Level.parse("##########\n#PW...#..#\n###D######\n###..#####\n##########");
        int[] walls = {12};
        equal(2, Solver.slide(level, walls, 2, 1, 1, 0), "open floor");
        equal(1, Solver.slide(level, walls, 4, 1, 1, 0), "before a wall");
        equal(0, Solver.slide(level, walls, 3, 1, 0, 1), "never into a doorway");
        equal(1, Solver.slide(level, new int[] {12, 14}, 2, 1, 1, 0), "before another pushwall");
    }

    static void generatedLevelsAreSoundTest() {
        int secrets = 0, doors = 0;
        for (int seed = 0; seed < 3000; seed++) {
            Level level = LevelGenerator.generate(seed, seed % 15 + 1); // constructing it validates it
            equal("none", String.valueOf(Solver.problem(level)).replace("null", "none"), "seed " + seed);
            check(!level.all(Level.Kind.MONSTER).isEmpty(), "no monsters with seed " + seed);
            equal(1, floorBesideTheExit(level), "ways to touch the exit, seed " + seed);
            secrets += level.all(Level.Kind.PUSHWALL).size();
            doors += level.all(Level.Kind.DOOR).size();
        }
        check(secrets > 300, "only " + secrets + " secret rooms in 3000 levels");
        check(doors > 9000, "only " + doors + " doors in 3000 levels");
        equal(LevelGenerator.generate(5, 3).toString(), LevelGenerator.generate(5, 3).toString(), "same seed");
        check(!LevelGenerator.generate(5, 3).toString().equals(LevelGenerator.generate(6, 3).toString()), "other seed");
    }

    /** One: not from a doorway, and not from the back in the next room. */
    private static int floorBesideTheExit(Level level) {
        int count = 0;
        for (int y = 0; y < level.height; y++) {
            for (int x = 0; x < level.width; x++) {
                for (int[] d : Solver.SIDES) {
                    count += level.wall(x, y) == Level.EXIT && !level.isWall(x + d[0], y + d[1]) ? 1 : 0;
                }
            }
        }
        return count;
    }

    static void flowFindsTheShortestWayTest() {
        Random random = new Random(1);
        for (int round = 0; round < 500; round++) {
            int w = 3 + random.nextInt(12), h = 3 + random.nextInt(12);
            int[] cost = new int[w * h];
            for (int i = 0; i < cost.length; i++) {
                cost[i] = random.nextInt(4) == 0 ? Flow.BLOCKED : 1 + random.nextInt(4);
            }
            int goal = random.nextInt(cost.length);
            cost[goal] = 2;
            Flow flow = new Flow(w, h, goal % w, goal / w, (x, y) -> cost[y * w + x]);
            // Bellman-Ford: slow, and too simple to get wrong.
            long[] slow = new long[cost.length];
            java.util.Arrays.fill(slow, Flow.FAR);
            slow[goal] = 0;
            for (int pass = 0; pass < cost.length; pass++) {
                for (int i = 0; i < cost.length; i++) {
                    for (int[] d : Solver.SIDES) {
                        int x = i % w + d[0], y = i / w + d[1], n = y * w + x;
                        if (cost[i] != Flow.BLOCKED && x >= 0 && y >= 0 && x < w && y < h
                                && cost[n] != Flow.BLOCKED && slow[n] != Flow.FAR) {
                            slow[i] = Math.min(slow[i], slow[n] + cost[n]);
                        }
                    }
                }
            }
            for (int i = 0; i < cost.length; i++) {
                int x = i % w, y = i / w;
                equal(slow[i], (long) flow.distance(x, y), "distance");
                int[] next = flow.next(x, y);
                equal(i != goal && slow[i] != Flow.FAR, next != null, "has a next step");
                if (next != null) {
                    int n = next[1] * w + next[0];
                    equal(slow[i], slow[n] + cost[n], "the next step is on a shortest way");
                }
            }
        }
    }
}
