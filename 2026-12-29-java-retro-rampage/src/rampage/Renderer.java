package rampage;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;

/** Turns the game into a picture. Reads the game and never changes it. */
final class Renderer {
    /** Half the width of the view at distance 1: about 67 degrees across. */
    static final double HALF_VIEW = 0.66;
    private static final double NEAR = 0.1;

    final Image image;
    private final Art art;
    private final double focal;
    /** Distance to the wall in every column, so that sprites can hide behind walls. */
    private final double[] depth;
    private boolean[] fizzled;
    private Fizzle fizzle;

    Renderer(int width, int height, Art art) {
        this.image = new Image(width, height);
        this.art = art;
        this.depth = new double[width];
        this.focal = width / (2 * HALF_VIEW);
    }

    void draw(Game game) {
        World world = game.world;
        drawWorld(world);
        if (game.screen == Game.Screen.TITLE) {
            tint(0x000000, 0.55);
            Font.centred(image, "RETRO RAMPAGE", image.height / 4, 0xFF5038, image.width / 64);
            Font.centred(image, "PRESS FIRE", image.height * 6 / 10, 0xFFE24A, 2);
            Font.centred(image, "WASD MOVE   ARROWS TURN   SPACE FIRE", image.height * 8 / 10, 0xC0C0C0, 1);
            return;
        }
        if (!world.player.dead()) {
            drawWeapon(world.player);
            image.rect(image.width / 2 - 2, image.height / 2, 5, 1, 0xE0E0E0);
            image.rect(image.width / 2, image.height / 2 - 2, 1, 5, 0xE0E0E0);
        }
        tint(0xFF0000, 0.6 * (1 - world.sinceHurt / 0.3));
        tint(0x60FF80, 0.35 * (1 - world.sincePickup / 0.3));
        drawStatus(game);
        if (game.screen == Game.Screen.DYING) {
            fizzle(game.time / Game.DYING);
            if (game.time >= Game.DYING) {
                Font.centred(image, "YOU DIED", image.height / 3, 0xFFFFFF, 4);
                Font.centred(image, "PRESS FIRE", image.height * 6 / 10, 0xFFE24A, 2);
            }
        } else {
            fizzle = null;
        }
        if (game.screen == Game.Screen.LEAVING) {
            tint(0x000000, game.time / Game.LEAVING);
            Font.centred(image, "LEVEL " + game.levelNumber + " CLEAR", image.height / 3, 0xFFFFFF, 3);
        } else if (game.screen == Game.Screen.PLAYING) {
            tint(0x000000, 1 - game.time / Game.ARRIVING);
        }
    }

    // ---- the maze

    void drawWorld(World world) {
        World.Player eye = world.player;
        double dirX = Math.cos(eye.angle), dirY = Math.sin(eye.angle);
        drawFloor(eye, dirX, dirY);
        for (int x = 0; x < image.width; x++) {
            double camera = ((x + 0.5) / image.width * 2 - 1) * HALF_VIEW;
            // This direction has length 1 measured straight ahead, not along the ray. So the distance that
            // comes back is measured straight ahead too, which is what keeps flat walls flat.
            RayCaster.Hit hit = world.caster.cast(eye.x, eye.y, dirX - dirY * camera, dirY + dirX * camera);
            depth[x] = hit.distance();
            drawWall(x, hit);
        }
        drawSprites(world, dirX, dirY);
    }

    private void drawWall(int x, RayCaster.Hit hit) {
        Image texture = switch (hit.surface()) {
            case WALL -> art.wall(hit.material());
            case DOOR -> art.door;
            case JAMB -> art.jamb;
            case PUSHWALL -> art.secret;
        };
        double tall = focal / Math.max(hit.distance(), 1e-6), top = (image.height - tall) / 2;
        int column = (int) (hit.u() * texture.width);
        int light = light(hit.distance(), hit.side() ? 0.72 : 1);
        int from = Math.max(0, (int) Math.ceil(top - 0.5));
        int to = Math.min(image.height, (int) Math.ceil(top + tall - 0.5));
        double step = texture.height / tall, v = (from + 0.5 - top) * step;
        for (int y = from; y < to; y++, v += step) {
            int row = Math.min((int) v, texture.height - 1);
            image.pixels[y * image.width + x] = shade(texture.pixels[row * texture.width + column], light);
        }
    }

    /** Each row of floor is at one distance, so a row is a straight, even walk across the texture. */
    private void drawFloor(World.Player eye, double dirX, double dirY) {
        int w = image.width, h = image.height, size = Art.SIZE;
        for (int y = h / 2; y < h; y++) {
            double distance = focal * 0.5 / (y + 0.5 - h / 2.0);
            double pixel = distance / focal;
            double start = (0.5 - w / 2.0) * pixel;
            double fx = eye.x + dirX * distance - dirY * start, fy = eye.y + dirY * distance + dirX * start;
            int light = light(distance, 0.9);
            for (int x = 0; x < w; x++) {
                int tx = (int) Math.floor(fx * size) & size - 1, ty = (int) Math.floor(fy * size) & size - 1;
                image.pixels[y * w + x] = shade(art.floor.pixels[ty * size + tx], light);
                image.pixels[(h - 1 - y) * w + x] = shade(art.ceiling.pixels[ty * size + tx], light);
                fx -= dirY * pixel;
                fy += dirX * pixel;
            }
        }
    }

    private record Sprite(double ahead, double aside, Image picture) {}

    private void drawSprites(World world, double dirX, double dirY) {
        List<Sprite> sprites = new ArrayList<>();
        World.Player eye = world.player;
        for (World.Pickup p : world.pickups) {
            Image picture = p.kind() == Level.Kind.MEDKIT ? art.medkit : art.shotgunPickup;
            addSprite(sprites, p.x() - eye.x, p.y() - eye.y, dirX, dirY, picture);
        }
        for (World.Monster m : world.monsters) {
            addSprite(sprites, m.x - eye.x, m.y - eye.y, dirX, dirY, picture(m));
        }
        sprites.sort(Comparator.comparingDouble(Sprite::ahead).reversed());
        for (Sprite s : sprites) {
            double size = focal / s.ahead, left = image.width / 2.0 + s.aside * size - size / 2;
            double top = (image.height - size) / 2;
            int light = light(s.ahead, 1);
            int fromX = Math.max(0, (int) Math.ceil(left - 0.5));
            int toX = Math.min(image.width, (int) Math.ceil(left + size - 0.5));
            int fromY = Math.max(0, (int) Math.ceil(top - 0.5));
            int toY = Math.min(image.height, (int) Math.ceil(top + size - 0.5));
            for (int x = fromX; x < toX; x++) {
                if (s.ahead >= depth[x]) {
                    continue;
                }
                int u = Math.min((int) ((x + 0.5 - left) / size * s.picture.width), s.picture.width - 1);
                for (int y = fromY; y < toY; y++) {
                    int v = Math.min((int) ((y + 0.5 - top) / size * s.picture.height), s.picture.height - 1);
                    int color = s.picture.pixels[v * s.picture.width + u];
                    if (color != 0) {
                        image.pixels[y * image.width + x] = shade(color, light);
                    }
                }
            }
        }
    }

    private static void addSprite(
            List<Sprite> sprites, double dx, double dy, double dirX, double dirY, Image picture) {
        double ahead = dx * dirX + dy * dirY;
        if (ahead > NEAR) {
            sprites.add(new Sprite(ahead, dy * dirX - dx * dirY, picture));
        }
    }

    private Image picture(World.Monster m) {
        return switch (m.mood) {
            case IDLE -> art.walk[1];
            case CHASE -> art.walk[(int) (m.time * 8) % 4];
            case ATTACK -> m.time < World.Monster.WINDUP ? art.windup
                    : m.time < World.Monster.WINDUP + 0.2 ? art.strike : art.walk[1];
            case HURT -> art.hurt;
            case DEAD -> art.dying[Math.min(2, (int) (m.time * 6))];
        };
    }

    /** Brightness from 0 to 256. */
    private static int light(double distance, double strength) {
        return (int) (256 * strength / (1 + distance * 0.11));
    }

    private static int shade(int color, int light) {
        // red and blue at once: they are far enough apart not to run into each other
        return 0xFF000000 | ((color & 0xFF00FF) * light >>> 8 & 0xFF00FF) | ((color & 0xFF00) * light >>> 8 & 0xFF00);
    }

    // ---- on top

    private void drawWeapon(World.Player player) {
        Image[] frames = player.weapon == World.Weapon.PISTOL ? art.pistol : art.shotgun;
        double t = player.sinceShot;
        Image frame = frames[t < 0.07 ? 1 : t < player.weapon.cooldown * 0.7 ? 2 : 0];
        double size = image.height * 0.9;
        double left = (image.width - size) / 2 + Math.sin(player.walked * 3) * size * 0.02;
        double top = image.height - size + Math.abs(Math.cos(player.walked * 3)) * size * 0.02;
        for (int y = Math.max(0, (int) top); y < image.height; y++) {
            for (int x = Math.max(0, (int) left); x < Math.min(image.width, left + size); x++) {
                int u = (int) ((x + 0.5 - left) / size * Art.SIZE), v = (int) ((y + 0.5 - top) / size * Art.SIZE);
                if (u >= 0 && v >= 0 && u < Art.SIZE && v < Art.SIZE && frame.pixels[v * Art.SIZE + u] != 0) {
                    image.pixels[y * image.width + x] = frame.pixels[v * Art.SIZE + u];
                }
            }
        }
    }

    private void drawStatus(Game game) {
        World.Player player = game.world.player;
        int scale = Math.max(1, image.height / 100), y = image.height - 7 * scale;
        int health = (int) Math.ceil(player.health);
        label("+" + health, 3 * scale, y, health > 50 ? 0x7CFF8A : health > 25 ? 0xFFE24A : 0xFF5038, scale);
        String ammo = player.weapon == World.Weapon.SHOTGUN ? "SHELLS " + player.shells : "PISTOL";
        label(ammo, image.width - Font.width(ammo, scale) - 3 * scale, y, 0xE0E0E0, scale);
        label("LEVEL " + game.levelNumber, 3 * scale, 3 * scale, 0xE0E0E0, scale);
        String kills = "KILLS " + game.world.kills() + "/" + game.world.monsters.size();
        label(kills, image.width - Font.width(kills, scale) - 3 * scale, 3 * scale, 0xE0E0E0, scale);
        if (game.demo()) {
            Font.centred(image, "DEMO", 3 * scale, 0xFFE24A, scale);
        }
    }

    private void label(String text, int x, int y, int color, int scale) {
        Font.draw(image, text, x + scale, y + scale, 0x101010, scale);
        Font.draw(image, text, x, y, color, scale);
    }

    void tint(int color, double amount) {
        if (amount > 0) {
            double a = Math.min(1, amount);
            for (int i = 0; i < image.pixels.length; i++) {
                image.pixels[i] = Image.mix(image.pixels[i], color, a);
            }
        }
    }

    private void fizzle(double progress) {
        if (fizzle == null) {
            fizzle = new Fizzle(image.width, image.height);
            fizzled = new boolean[image.pixels.length];
        }
        fizzle.advance(fizzled, progress);
        for (int i = 0; i < fizzled.length; i++) {
            if (fizzled[i]) {
                image.pixels[i] = 0xFF9A0A0A;
            }
        }
    }
}
