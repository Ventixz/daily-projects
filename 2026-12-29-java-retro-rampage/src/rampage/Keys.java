package rampage;

import java.util.HashMap;
import java.util.Map;
import java.util.Set;

/**
 * Which keys are down. On Linux a held key repeats as release-press-release-press, with both halves carrying the
 * same time, so a release counts only once no press has followed for a moment.
 */
final class Keys {
    static final long GRACE = 12;

    /** Key code to the time it was let go, or Long.MAX_VALUE while it is down. */
    private final Map<Integer, Long> keys = new HashMap<>();
    /** Pressed since the last look, so that a quick tap between two ticks isn't lost. */
    private final Set<Integer> tapped = new java.util.HashSet<>();

    void press(int key) {
        keys.put(key, Long.MAX_VALUE);
        tapped.add(key);
    }

    void release(int key, long now) {
        keys.replace(key, now);
    }

    void clear() {
        keys.clear();
        tapped.clear();
    }

    boolean down(int key, long now) {
        Long released = keys.get(key);
        return tapped.contains(key)
                || released != null && (released == Long.MAX_VALUE || now - released < GRACE);
    }

    void looked() {
        tapped.clear();
    }

    boolean any(long now, int... wanted) {
        for (int key : wanted) {
            if (down(key, now)) {
                return true;
            }
        }
        return false;
    }
}
