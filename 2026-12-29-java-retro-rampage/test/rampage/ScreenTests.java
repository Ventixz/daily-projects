package rampage;

import static rampage.Tests.*;

import java.util.Arrays;

final class ScreenTests {
    private static final Art ART = new Art();
    private static final Input FIRE = new Input(0, 0, 0, true);

    private static World world(String... rows) {
        return new World(Level.parse(String.join("\n", rows)), 1);
    }

    /** The usual pictures, but with white walls between a black floor and a black ceiling. */
    private static Art whiteWalls() {
        Art art = new Art();
        art.brick.fill(0xFFFFFF);
        art.floor.fill(0);
        art.ceiling.fill(0);
        return art;
    }

    static void aFlatWallLooksFlatTest() {
        String[] rows = new String[22];
        Arrays.fill(rows, "#" + ".".repeat(20) + "#");
        rows[0] = rows[21] = "#".repeat(22);
        rows[10] = "#..............P.....#";
        World world = world(rows);
        world.player.angle = 0;
        world.player.x = 19;
        Renderer renderer = new Renderer(320, 200, whiteWalls());
        renderer.drawWorld(world);
        for (int x = 0; x < 320; x++) {
            int bright = 0;
            for (int y = 0; y < 200; y++) {
                bright += (renderer.image.pixels[y * 320 + x] & 255) > 0 ? 1 : 0;
            }
            // two cells away: half as tall as at a distance of one, in every column
            near(320 / (2 * Renderer.HALF_VIEW) / 2, bright, 1, "height of column " + x);
        }
    }

    static void everyPixelIsDrawnTest() {
        for (int seed = 0; seed < 30; seed++) {
            for (int[] size : new int[][] {{320, 200}, {97, 61}, {64, 300}}) {
                World world = new World(LevelGenerator.generate(seed, 4), seed);
                world.player.angle = seed;
                Renderer renderer = new Renderer(size[0], size[1], ART);
                renderer.image.fill(0xFF00FF);
                renderer.drawWorld(world);
                for (int p : renderer.image.pixels) {
                    check(p != 0xFFFF00FF, "a hole in the picture, seed " + seed);
                }
            }
        }
    }

    static void theFloorMeetsTheGridTest() {
        // Tiles are white from their edge to their middle. Looking east from 1.5, one starts at 4: 2.5 cells ahead.
        World world = world("############", "#P.........#", "############");
        Art art = whiteWalls();
        art.floor.rect(0, 0, 32, 64, 0xFFFFFF);
        Renderer renderer = new Renderer(320, 200, art);
        renderer.drawWorld(world);
        int seam = 155;
        while ((renderer.image.pixels[seam * 320 + 160] & 255) == 0) {
            seam--;
        }
        double wallEnds = 100 + 320 / (2 * Renderer.HALF_VIEW) * 0.5 / 2.5;
        near(wallEnds, seam + 1, 1, "the tile starts where a wall at the same place would end");
    }

    static void spritesHideBehindWallsAndEachOtherTest() {
        Renderer renderer = new Renderer(320, 200, ART);
        String[] rows = {"##########", "#P.D..M..#", "##########"};
        World world = world(rows);
        renderer.drawWorld(world);
        int[] shut = renderer.image.pixels.clone();
        world.monsters.clear();
        renderer.drawWorld(world);
        check(Arrays.equals(shut, renderer.image.pixels), "a monster shines through a door");
        world = world(rows);
        world.doors.get(0).open = 1;
        renderer.drawWorld(world);
        int[] open = renderer.image.pixels.clone();
        world.monsters.clear();
        renderer.drawWorld(world);
        check(!Arrays.equals(open, renderer.image.pixels), "nothing to see through the open door");

        World pair = world("##########", "#P..M..M.#", "##########");
        pair.monsters.get(1).mood = World.Mood.HURT; // another colour
        renderer.drawWorld(pair);
        int[] first = renderer.image.pixels.clone();
        java.util.Collections.reverse(pair.monsters);
        renderer.drawWorld(pair);
        check(Arrays.equals(first, renderer.image.pixels), "the order in the list shows");
        pair.monsters.removeIf(m -> m.x > 6);
        renderer.drawWorld(pair);
        equal(first[90 * 320 + 160], renderer.image.pixels[90 * 320 + 160], "the near one is in front");

        // A monster just behind a door at the edge of the view, where distance along the ray and straight ahead differ.
        World edge = world("#######", "#P.D..#", "#######");
        edge.player.angle = 0.5;
        renderer.drawWorld(edge);
        int[] empty = renderer.image.pixels.clone();
        edge.monsters.add(new World.Monster(3.7, 1.5));
        renderer.drawWorld(edge);
        check(Arrays.equals(empty, renderer.image.pixels), "a monster shines through at the edge");
    }

    static void spritesStandWhereTheyAreTest() {
        World world = world("#######", "#.....#", "#.....#", "#P....#", "#...+.#", "#.....#", "#######");
        Renderer renderer = new Renderer(320, 200, ART);
        renderer.drawWorld(world);
        int[] with = renderer.image.pixels.clone();
        world.pickups.clear();
        renderer.drawWorld(world);
        long sum = 0, count = 0;
        for (int i = 0; i < with.length; i++) {
            if (with[i] != renderer.image.pixels[i]) {
                sum += i % 320;
                count++;
            }
        }
        // 3 ahead and 1 to the right
        near(160 + 320 / (2 * Renderer.HALF_VIEW) / 3, (double) sum / count, 2, "middle of the medkit");
    }

    static void fizzleTouchesEveryPixelOnceTest() {
        boolean[] seen = new boolean[Fizzle.LENGTH + 1];
        int register = 1;
        for (int i = 0; i < Fizzle.LENGTH; i++) {
            check(register > 0 && register <= Fizzle.LENGTH && !seen[register], "repeats after " + i);
            seen[register] = true;
            register = Fizzle.next(register);
        }
        equal(1, register, "back at the start");
        boolean[] mask = new boolean[320 * 200];
        Fizzle fizzle = new Fizzle(320, 200);
        fizzle.advance(mask, 0.5);
        int half = 0;
        for (boolean b : mask) {
            half += b ? 1 : 0;
        }
        near(32000, half, 1500, "half way");
        fizzle.advance(mask, 1.1);
        for (boolean b : mask) {
            check(b, "a pixel was left out");
        }
        rejects("too many pixels", () -> new Fizzle(640, 400));
    }

    static void theGameGoesFromScreenToScreenTest() {
        Game game = new Game(new Campaign(), 1, 1);
        Renderer renderer = new Renderer(320, 200, ART);
        game.step(FIRE); // held since before the start
        equal(Game.Screen.TITLE, game.screen, "a key that was already down");
        game.step(Input.NONE);
        game.step(FIRE);
        equal(Game.Screen.PLAYING, game.screen, "started");
        renderer.draw(game);
        for (int i = 0; i < 60; i++) {
            game.step(FIRE);
        }
        check(game.world.player.sinceShot > 5, "the key press that starts the game isn't a shot");
        game.step(Input.NONE);
        game.step(FIRE);
        check(game.world.player.sinceShot < 0.1, "the next one is");

        game.world.hurtPlayer(1000);
        World lost = game.world;
        for (int i = 0; i < 119; i++) {
            game.step(i % 2 == 0 ? FIRE : Input.NONE);
            renderer.draw(game);
            check(game.world == lost, "dying takes its time");
        }
        for (int i = 0; i < 4; i++) {
            game.step(i % 2 == 0 ? FIRE : Input.NONE);
        }
        check(game.world != lost && game.levelNumber == 1, "the same level again");
        near(100, game.world.player.health, 0, "in full health");

        game.world.hurtPlayer(30);
        game.world.player.weapon = World.Weapon.SHOTGUN;
        game.world.player.shells = 7;
        game.world.finished = true;
        for (int i = 0; i < 70; i++) {
            game.step(Input.NONE);
            renderer.draw(game);
        }
        equal(2, game.levelNumber, "next level");
        near(70, game.world.player.health, 0, "health comes along");
        equal(7, game.world.player.shells, "so do the shells");
    }

    static void theDemoPlaysOnThroughTheLevelsTest() {
        Game game = new Game(new Campaign(), 3, 1);
        game.startDemo();
        for (int i = 0; i < 60 * 600 && game.levelNumber < 6; i++) {
            game.step(Input.NONE);
        }
        check(game.levelNumber >= 6, "reached only level " + game.levelNumber);
    }

    static void heldKeysOutlastTheKeyboardsRepeatTest() {
        Keys keys = new Keys();
        keys.press(65);
        keys.looked();
        for (int t = 100; t < 1000; t += 30) {
            keys.release(65, t);
            check(keys.down(65, t + 1), "let go for a moment by the repeat");
            keys.press(65);
            keys.looked();
        }
        keys.release(65, 2000);
        check(!keys.down(65, 2000 + Keys.GRACE), "really let go");
        keys.press(66);
        keys.release(66, 3000);
        check(keys.down(66, 3500), "a tap between two looks counts");
        keys.looked();
        check(!keys.down(66, 3500), "once");
        keys.press(65);
        keys.clear();
        check(!keys.down(65, 4000), "cleared");
    }

    static void soundComesFromTheRightSideTest() {
        World world = world("#####", "#P..#", "#####"); // facing east
        double[] right = loudness(world, 1.5, 4.5), left = loudness(world, 1.5, -1.5), ahead = loudness(world, 4.5, 1.5);
        check(right[1] > right[0] * 5, "south is right: " + Arrays.toString(right));
        check(left[0] > left[1] * 5, "north is left: " + Arrays.toString(left));
        near(ahead[0], ahead[1], ahead[0] * 0.01, "ahead is in the middle");
        check(loudness(world, 9.5, 1.5)[0] < ahead[0] / 2, "far is quiet");
        Mixer mixer = new Mixer();
        for (World.Sound sound : World.Sound.values()) {
            for (int i = 0; i < 40; i++) {
                mixer.play(new World.Noise(sound, 1.5, 1.5), world.player);
            }
        }
        byte[] out = new byte[Mixer.RATE * 4 * 4];
        mixer.mix(out);
        mixer.mix(out);
        for (byte b : out) {
            equal((byte) 0, b, "silent in the end");
        }
    }

    private static double[] loudness(World world, double x, double y) {
        Mixer mixer = new Mixer();
        mixer.play(new World.Noise(World.Sound.PISTOL, x, y), world.player);
        byte[] out = new byte[Mixer.RATE * 4];
        mixer.mix(out);
        double[] sum = new double[2];
        for (int i = 0; i < out.length; i += 2) {
            double sample = (short) (out[i] & 255 | out[i + 1] << 8);
            sum[i / 2 % 2] += sample * sample;
        }
        return sum;
    }
}
