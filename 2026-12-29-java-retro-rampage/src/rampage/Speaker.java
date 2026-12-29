package rampage;

import javax.sound.sampled.AudioFormat;
import javax.sound.sampled.AudioSystem;
import javax.sound.sampled.LineUnavailableException;
import javax.sound.sampled.SourceDataLine;

/** Keeps the sound card fed from its own thread. Without a sound card the game is silent. */
final class Speaker {
    static boolean start(Mixer mixer) {
        AudioFormat format = new AudioFormat(Mixer.RATE, 16, 2, true, false);
        SourceDataLine line;
        try {
            line = AudioSystem.getSourceDataLine(format);
            line.open(format, Mixer.RATE / 20 * 4); // 50 ms: more and shots sound late
        } catch (LineUnavailableException | IllegalArgumentException e) {
            return false;
        }
        line.start();
        Thread thread = new Thread(() -> {
            byte[] buffer = new byte[Mixer.RATE / 100 * 4];
            while (true) {
                mixer.mix(buffer);
                line.write(buffer, 0, buffer.length); // waits until there is room
            }
        }, "speaker");
        thread.setDaemon(true);
        thread.start();
        return true;
    }
}
