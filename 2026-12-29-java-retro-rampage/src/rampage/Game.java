package rampage;

/** Everything around the levels: title, dying, moving on, and trying again. */
final class Game {
    enum Screen { TITLE, PLAYING, DYING, LEAVING }

    static final double DYING = 2, LEAVING = 1, ARRIVING = 0.5;

    private final Campaign campaign;
    private final long seed;
    private Bot bot;
    Screen screen = Screen.TITLE;
    World world;
    int levelNumber;
    int totalKills;
    /** Seconds on this screen. */
    double time;
    private boolean fireHeld = true;

    Game(Campaign campaign, long seed, int firstLevel) {
        this.campaign = campaign;
        this.seed = seed;
        this.levelNumber = firstLevel;
        load(null);
    }

    void startDemo() {
        bot = new Bot(world);
        show(Screen.PLAYING);
    }

    boolean demo() {
        return bot != null;
    }

    void step(Input input) {
        time += World.TICK;
        world.noises.clear();
        // The key that started the game, or that was held while dying, isn't a shot.
        boolean pressed = input.fire() && !fireHeld;
        fireHeld = input.fire() && (fireHeld || screen != Screen.PLAYING);
        switch (screen) {
            case TITLE -> {
                if (pressed) {
                    fireHeld = true;
                    show(Screen.PLAYING);
                }
            }
            case PLAYING -> {
                Input now = bot != null ? bot.next()
                        : new Input(input.forward(), input.strafe(), input.turn(), input.fire() && !fireHeld);
                world.step(now);
                if (world.finished) {
                    show(Screen.LEAVING);
                } else if (world.player.dead()) {
                    show(Screen.DYING);
                }
            }
            case DYING -> {
                world.step(Input.NONE);
                if (time >= DYING && (pressed || bot != null)) {
                    fireHeld = true;
                    load(null);
                    show(Screen.PLAYING);
                }
            }
            case LEAVING -> {
                if (time >= LEAVING) {
                    totalKills += world.kills();
                    levelNumber++;
                    load(world.player);
                    show(Screen.PLAYING);
                }
            }
        }
    }

    private void load(World.Player before) {
        world = new World(campaign.level(levelNumber, seed), seed + levelNumber);
        if (before != null) {
            world.inherit(before);
        }
        if (bot != null) {
            bot = new Bot(world);
        }
    }

    private void show(Screen next) {
        screen = next;
        time = 0;
    }
}
