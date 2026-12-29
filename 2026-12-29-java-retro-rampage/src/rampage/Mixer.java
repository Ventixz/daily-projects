package rampage;

import java.util.ArrayList;
import java.util.EnumMap;
import java.util.List;
import java.util.Map;
import java.util.Random;

/** Makes the sounds out of noise and tones, and adds up those that are playing, in stereo. */
final class Mixer {
    static final int RATE = 22050;
    private static final int VOICES = 24;

    private static final class Voice {
        float[] samples;
        double left, right;
        int position;
    }

    private final Map<World.Sound, float[]> sounds = new EnumMap<>(World.Sound.class);
    private final List<Voice> voices = new ArrayList<>();

    Mixer() {
        for (World.Sound sound : World.Sound.values()) {
            sounds.put(sound, make(sound));
        }
    }

    /** Louder when near, and to the left or right as the listener is facing. */
    synchronized void play(World.Noise noise, World.Player listener) {
        double dx = noise.x() - listener.x, dy = noise.y() - listener.y, distance = Math.hypot(dx, dy);
        double pan = distance < 0.3 ? 0
                : (dy * Math.cos(listener.angle) - dx * Math.sin(listener.angle)) / distance;
        double volume = 0.6 / (1 + distance * distance * 0.06);
        Voice voice = new Voice();
        voice.samples = sounds.get(noise.sound());
        // Equal power: the two squares always add up to the same.
        voice.left = volume * Math.cos((pan + 1) * Math.PI / 4);
        voice.right = volume * Math.sin((pan + 1) * Math.PI / 4);
        if (voices.size() == VOICES) {
            voices.remove(0);
        }
        voices.add(voice);
    }

    /** Fills a buffer with 16-bit little-endian stereo. */
    synchronized void mix(byte[] out) {
        for (int i = 0; i + 3 < out.length; i += 4) {
            double left = 0, right = 0;
            for (Voice v : voices) {
                if (v.position < v.samples.length) {
                    float s = v.samples[v.position++];
                    left += s * v.left;
                    right += s * v.right;
                }
            }
            put(out, i, left);
            put(out, i + 2, right);
        }
        voices.removeIf(v -> v.position >= v.samples.length);
    }

    private static void put(byte[] out, int at, double value) {
        int sample = (int) (Math.tanh(value) * 32767); // many loud sounds bend instead of wrapping around
        out[at] = (byte) sample;
        out[at + 1] = (byte) (sample >> 8);
    }

    private static float[] make(World.Sound sound) {
        return switch (sound) { //      seconds, from Hz, to Hz, noise, muffled
            case PISTOL -> tone(0.22, 260, 60, 0.85, 0.5);
            case SHOTGUN -> tone(0.5, 150, 35, 0.9, 0.25);
            case HIT -> tone(0.12, 180, 90, 0.5, 0.2);
            case GROAN -> tone(0.7, 95, 60, 0.15, 0.15);
            case DEATH -> tone(0.8, 220, 40, 0.3, 0.2);
            case SWIPE -> tone(0.18, 500, 200, 0.95, 0.3);
            case HURT -> tone(0.25, 240, 130, 0.2, 0.3);
            case DOOR -> tone(0.45, 70, 110, 0.5, 0.1);
            case SLIDE -> tone(2.4, 45, 45, 0.8, 0.06);
            case THUD -> tone(0.3, 80, 30, 0.4, 0.1);
            case SQUELCH -> tone(0.4, 320, 50, 0.7, 0.15);
            case MEDKIT -> tone(0.3, 520, 1040, 0, 1);
            case PICKUP -> tone(0.3, 330, 660, 0.05, 1);
            case SWITCH -> tone(0.5, 440, 880, 0, 1);
            case DIE -> tone(1.5, 200, 30, 0.3, 0.2);
        };
    }

    /** A falling or rising tone mixed with noise, through a one-pole low-pass filter, fading out. */
    private static float[] tone(double seconds, double from, double to, double noise, double open) {
        float[] out = new float[(int) (seconds * RATE)];
        Random random = new Random(out.length);
        double phase = 0, filtered = 0, peak = 0;
        for (int i = 0; i < out.length; i++) {
            double t = (double) i / out.length;
            phase += from * Math.pow(to / from, t) / RATE;
            double wave = (1 - noise) * Math.sin(phase * 2 * Math.PI) + noise * (random.nextDouble() * 2 - 1);
            filtered += (wave - filtered) * open;
            double attack = Math.min(1, i / (0.004 * RATE));
            out[i] = (float) (filtered * attack * (1 - t) * (1 - t));
            peak = Math.max(peak, Math.abs(out[i]));
        }
        for (int i = 0; i < out.length; i++) {
            out[i] /= (float) peak;
        }
        return out;
    }
}
