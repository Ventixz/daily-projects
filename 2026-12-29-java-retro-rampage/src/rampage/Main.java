package rampage;

import java.awt.Color;
import java.awt.Dimension;
import java.awt.Graphics;
import java.awt.Toolkit;
import java.awt.event.FocusAdapter;
import java.awt.event.FocusEvent;
import java.awt.event.KeyAdapter;
import java.awt.event.KeyEvent;
import java.awt.image.BufferedImage;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import javax.imageio.ImageIO;
import javax.swing.JFrame;
import javax.swing.JPanel;
import javax.swing.SwingUtilities;
import javax.swing.Timer;

/** The window: keys in, pictures and sound out. Everything here runs on Swing's event thread. */
final class Main extends JPanel {
    static final int WIDTH = 320, HEIGHT = 200;
    private static final double TURN_SPEED = 2.6;

    final Game game;
    private final Keys keys = new Keys();
    private final Renderer renderer = new Renderer(WIDTH, HEIGHT, new Art());
    private final BufferedImage picture = new BufferedImage(WIDTH, HEIGHT, BufferedImage.TYPE_INT_RGB);
    private final Mixer mixer = new Mixer();
    private double turning, owed;
    private long last = System.nanoTime();
    private boolean paused;

    Main(Game game) {
        this.game = game;
        setPreferredSize(new Dimension(WIDTH * 3, HEIGHT * 3));
        setBackground(Color.BLACK);
        setFocusable(true);
        setFocusTraversalKeysEnabled(false);
        addKeyListener(new KeyAdapter() {
            @Override public void keyPressed(KeyEvent e) {
                if (e.getKeyCode() == KeyEvent.VK_ESCAPE) {
                    paused = !paused;
                } else {
                    paused = false;
                    keys.press(e.getKeyCode());
                }
            }

            @Override public void keyReleased(KeyEvent e) {
                keys.release(e.getKeyCode(), now());
            }
        });
        addFocusListener(new FocusAdapter() {
            @Override public void focusLost(FocusEvent e) { // we won't hear about keys let go elsewhere
                keys.clear();
                paused = game.screen == Game.Screen.PLAYING && !game.demo();
            }
        });
    }

    private static long now() {
        return System.nanoTime() / 1_000_000;
    }

    void start() {
        if (!Speaker.start(mixer)) {
            System.err.println("No sound device, playing without sound.");
        }
        new Timer(8, e -> frame()).start();
    }

    private void frame() {
        long time = System.nanoTime();
        owed += Math.min((time - last) / 1e9, 0.1); // after a hiccup go on, don't race to catch up
        last = time;
        if (paused) {
            owed = 0;
        }
        boolean moved = false;
        while (owed >= World.TICK) {
            owed -= World.TICK;
            game.step(input());
            keys.looked();
            for (World.Noise noise : game.world.noises) {
                mixer.play(noise, game.world.player);
            }
            moved = true;
        }
        if (moved || paused) {
            renderer.draw(game);
            if (paused) {
                renderer.tint(0, 0.5);
                Font.centred(renderer.image, "PAUSED", HEIGHT / 3, 0xFFFFFF, 4);
            }
            picture.setRGB(0, 0, WIDTH, HEIGHT, renderer.image.pixels, 0, WIDTH);
            repaint();
            Toolkit.getDefaultToolkit().sync();
        }
    }

    private Input input() {
        long now = now();
        double forward = axis(now, KeyEvent.VK_W, KeyEvent.VK_UP, KeyEvent.VK_S, KeyEvent.VK_DOWN);
        double strafe = axis(now, KeyEvent.VK_D, KeyEvent.VK_D, KeyEvent.VK_A, KeyEvent.VK_A);
        double turn = axis(now, KeyEvent.VK_RIGHT, KeyEvent.VK_E, KeyEvent.VK_LEFT, KeyEvent.VK_Q);
        // Turning starts gently, so a tap is enough to aim.
        turning = turn == 0 ? 0 : turning + (turn - turning) * 0.12;
        boolean fire = keys.any(now, KeyEvent.VK_SPACE, KeyEvent.VK_CONTROL);
        return new Input(forward, strafe, turning * TURN_SPEED * World.TICK, fire);
    }

    private double axis(long now, int plus, int plusToo, int minus, int minusToo) {
        return (keys.any(now, plus, plusToo) ? 1 : 0) - (keys.any(now, minus, minusToo) ? 1 : 0);
    }

    @Override protected void paintComponent(Graphics g) {
        super.paintComponent(g);
        double scale = Math.min((double) getWidth() / WIDTH, (double) getHeight() / HEIGHT);
        int w = (int) (WIDTH * scale), h = (int) (HEIGHT * scale);
        g.drawImage(picture, (getWidth() - w) / 2, (getHeight() - h) / 2, w, h, null);
    }

    /** Runs the bot for some seconds without a window and saves what it sees. */
    private static void screenshot(Game game, double seconds, String file) throws IOException {
        for (int i = 0; i < seconds / World.TICK; i++) {
            game.step(Input.NONE);
        }
        Renderer renderer = new Renderer(WIDTH, HEIGHT, new Art());
        renderer.draw(game);
        BufferedImage out = new BufferedImage(WIDTH * 3, HEIGHT * 3, BufferedImage.TYPE_INT_RGB);
        for (int y = 0; y < out.getHeight(); y++) {
            for (int x = 0; x < out.getWidth(); x++) {
                out.setRGB(x, y, renderer.image.pixels[y / 3 * WIDTH + x / 3]);
            }
        }
        ImageIO.write(out, "png", new File(file));
    }

    public static void main(String[] args) throws IOException {
        long seed = System.nanoTime();
        int level = 1;
        boolean demo = false;
        String shot = null;
        double seconds = 0;
        try {
            for (int i = 0; i < args.length; i++) {
                switch (args[i]) {
                    case "--level" -> level = Math.max(1, Integer.parseInt(args[++i]));
                    case "--seed" -> seed = Long.parseLong(args[++i]);
                    case "--demo" -> demo = true;
                    case "--shot" -> {
                        seconds = Double.parseDouble(args[++i]);
                        shot = args[++i];
                    }
                    case "--check" -> {
                        System.out.print(Campaign.read(Files.readString(Path.of(args[++i]))));
                        System.out.println("This level can always be finished.");
                        return;
                    }
                    default -> throw new IllegalArgumentException("unknown option " + args[i]);
                }
            }
        } catch (IllegalArgumentException | ArrayIndexOutOfBoundsException e) {
            System.err.println(e.getMessage());
            System.err.println("options: --level N  --seed N  --demo  --check FILE  --shot SECONDS FILE.png");
            System.exit(2);
        }
        Game game = new Game(new Campaign(), seed, level);
        if (demo || shot != null) {
            game.startDemo();
        }
        if (shot != null) {
            screenshot(game, seconds, shot);
            return;
        }
        SwingUtilities.invokeLater(() -> open(game));
    }

    static Main open(Game game) {
        Main main = new Main(game);
        JFrame frame = new JFrame("Retro Rampage");
        frame.setDefaultCloseOperation(JFrame.EXIT_ON_CLOSE);
        frame.add(main);
        frame.pack();
        frame.setLocationRelativeTo(null);
        frame.setVisible(true);
        main.requestFocusInWindow();
        main.start();
        return main;
    }
}
