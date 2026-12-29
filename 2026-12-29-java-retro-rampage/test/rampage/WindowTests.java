package rampage;

import static rampage.Tests.*;

import java.awt.AWTException;
import java.awt.GraphicsEnvironment;
import java.awt.Robot;
import java.awt.event.KeyEvent;
import java.util.concurrent.atomic.AtomicReference;
import javax.swing.SwingUtilities;

/** The real window, with real key presses sent through the window system. */
final class WindowTests {
    static void theWindowPlaysTest() throws Exception {
        if (GraphicsEnvironment.isHeadless()) {
            throw new Skipped("needs a screen; try xvfb-run make test");
        }
        Robot robot;
        try {
            robot = new Robot();
        } catch (AWTException e) {
            throw new Skipped("can't press keys here: " + e.getMessage());
        }
        AtomicReference<Main> window = new AtomicReference<>();
        SwingUtilities.invokeAndWait(() -> window.set(Main.open(new Game(new Campaign(), 1, 1))));
        Main main = window.get();
        robot.delay(800);
        equal(Game.Screen.TITLE, on(() -> main.game.screen), "title");
        press(robot, KeyEvent.VK_SPACE, 80);
        equal(Game.Screen.PLAYING, on(() -> main.game.screen), "started");
        double x = on(() -> main.game.world.player.x);
        press(robot, KeyEvent.VK_W, 700);
        double walked = on(() -> main.game.world.player.x) - x;
        near(2.1, walked, 0.5, "0.7 seconds of walking");
        double angle = on(() -> main.game.world.player.angle);
        press(robot, KeyEvent.VK_RIGHT, 400);
        check(on(() -> main.game.world.player.angle) > angle + 0.4, "turned right");
        press(robot, KeyEvent.VK_ESCAPE, 60);
        x = on(() -> main.game.world.player.angle);
        double waited = on(() -> main.game.time);
        robot.delay(300);
        near(waited, on(() -> main.game.time), 0, "paused");
        java.awt.Point p = main.getLocationOnScreen();
        java.awt.Color corner = robot.getPixelColor(p.x + main.getWidth() / 2, p.y + main.getHeight() / 2 + 40);
        check(corner.getRed() + corner.getGreen() + corner.getBlue() > 0, "something is on the screen");
    }

    private static void press(Robot robot, int key, int millis) {
        robot.keyPress(key);
        robot.delay(millis);
        robot.keyRelease(key);
        robot.delay(60);
    }

    private static <T> T on(java.util.function.Supplier<T> question) throws Exception {
        AtomicReference<T> answer = new AtomicReference<>();
        SwingUtilities.invokeAndWait(() -> answer.set(question.get()));
        return answer.get();
    }
}
