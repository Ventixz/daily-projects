package rampage;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.List;

/** Runs every method whose name ends in "Test", in every test class or only in those named as arguments. */
final class Tests {
    private static final Class<?>[] ALL = {
        LevelTests.class, RayTests.class, WorldTests.class, ScreenTests.class, WindowTests.class};

    static final class Skipped extends RuntimeException {
        private static final long serialVersionUID = 1;

        Skipped(String why) {
            super(why);
        }
    }

    public static void main(String[] args) throws ReflectiveOperationException {
        int passed = 0, skipped = 0;
        List<String> failed = new ArrayList<>();
        for (Class<?> type : ALL) {
            if (args.length > 0 && !Arrays.asList(args).contains(type.getSimpleName())) {
                continue;
            }
            Method[] methods = type.getDeclaredMethods();
            Arrays.sort(methods, Comparator.comparing(Method::getName));
            for (Method method : methods) {
                if (!method.getName().endsWith("Test")) {
                    continue;
                }
                String name = type.getSimpleName() + "." + method.getName();
                long start = System.nanoTime();
                try {
                    method.invoke(null);
                    passed++;
                    System.out.printf("ok    %5d ms  %s%n", (System.nanoTime() - start) / 1_000_000, name);
                } catch (InvocationTargetException e) {
                    if (e.getCause() instanceof Skipped) {
                        skipped++;
                        System.out.println("SKIP            " + name + ": " + e.getCause().getMessage());
                    } else {
                        failed.add(name);
                        System.out.println("FAIL            " + name);
                        e.getCause().printStackTrace(System.out);
                    }
                }
            }
        }
        System.out.printf("%d passed, %d failed, %d skipped%n", passed, failed.size(), skipped);
        System.exit(failed.isEmpty() && passed > 0 ? 0 : 1);
    }

    static void check(boolean ok, String message) {
        if (!ok) {
            throw new AssertionError(message);
        }
    }

    static void equal(Object expected, Object actual, String what) {
        check(expected.equals(actual), what + ": expected " + expected + ", got " + actual);
    }

    static void near(double expected, double actual, double tolerance, String what) {
        check(Math.abs(expected - actual) <= tolerance, what + ": expected " + expected + ", got " + actual);
    }

    static void rejects(String part, Runnable code) {
        try {
            code.run();
        } catch (IllegalArgumentException e) {
            check(e.getMessage().contains(part), "expected '" + part + "' in: " + e.getMessage());
            return;
        }
        throw new AssertionError("should have been refused: " + part);
    }
}
