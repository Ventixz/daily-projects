# Learning: a retro first-person shooter in Java

**Source:** "Retro first-person shooter from scratch"
([Retro Rampage](https://github.com/nicklockwood/RetroRampage)) by Nick Lockwood, 18 parts, listed under Swift in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).

A game in the style of Wolfenstein 3D: a maze on a grid, drawn by casting one ray per screen column. The tutorial
builds it in Swift for the iPhone. This is a desktop game in Java 21 without dependencies: no game engine, no
graphics library, no image or sound files. I read the tutorial for its plan and wrote the code from scratch.

![A monster in a corridor, seen over a pistol](screenshot.png)

> Written by the daily-project routine (Claude), not by the repo owner.

## Run it

Needs JDK 21 or newer.

```sh
make run                                   # W A S D to move, arrows to turn, space to shoot, Esc to pause
make run ARGS="--demo --level 4"           # watch the bot play
make run ARGS="--check levels/1.txt"       # prove that a level can be finished
make test                                  # add xvfb-run in front if there is no screen
```

Walk against things to use them: doors open, the red switch ends the level, and cracked stone walls slide away.
Three levels are drawn by hand (`levels/*.txt`, easy to edit). After those the game makes up new ones, without end.

## Layout

```
World.java            the rules: walking, shooting, monsters, doors, pushwalls. No screen, no keys, no clock
RayCaster.java        what a straight line runs into. Used for drawing, for aiming and for what monsters see
Renderer.java         the picture: walls, floor, sprites, weapon, effects
Flow.java             walking distances to the player, which steer all monsters at once
Level.java            a level as text; refuses malformed ones
Solver.java           proves that a level can't be spoiled
LevelGenerator.java   makes up levels
Bot.java              plays the game, for the demo and for the tests
Art.java, Mixer.java  textures, sprites and sounds, computed at start
Game.java, Main.java  title, dying, next level; the window
```

## What I learned

### 1. Fisheye goes away if you never create it

If you measure the distance along each ray, a flat wall bulges, because the rays at the edges are longer. The
tutorial measures that way and divides the error out again. It's simpler to leave the ray's direction
unnormalised: `forward + right * camera`, with a length of 1 measured *straight ahead*. The ray caster counts in
lengths of that direction, so the distance it returns is already the right one. The same number also decides
whether a sprite is in front of the wall. Mixing the two kinds of distance looks fine in the middle of the screen
and lets monsters shine through doors at the edges.

### 2. A level can be spoiled, and that can be proven

Pushwalls move once, up to two cells, and never return. Pushed the wrong way, one can seal the exit. `Solver`
tries every order and direction of pushes and checks the exit after each. With at most four pushwalls that is
quick enough to run on every generated level. It refused one of my own three hand-drawn levels on the first try:
the secret room was one cell wide, so the wall that opened it also blocked it.

The proof is only as good as its picture of the game, and it had two gaps:

- **Two walls moving at once** could stop in places that no sequence of single pushes leads to. Now the game moves
  one at a time.
- **The player isn't always behind the wall.** You can push it, run around it and stand in the niche where it
  stops. `theSolverKnowsYouCanRunAheadOfTheWallTest` really does this in the game: alive, and locked in. The
  solver now follows the player to every side of the wall.

Both use the same function for how far a wall slides, so the proof can't drift away from the rule.

### 3. One search can steer every monster

The tutorial looks for a path from each monster to the player, using A*. It marks a cell as visited when it is
*queued*. That is safe only if every step costs the same, and closed doors cost more there. The first way found to
a cell is then kept even if a cheaper one turns up later.

Here one Dijkstra search runs backwards from the player and fills in the distance for every cell. Each monster
steps to the neighbour with the smallest total. The search is repeated only when the player or a wall changes
cells or a door changes. The same numbers tell who hears a shot: sound travels along corridors, not through walls.

### 4. Fizzlefade without a list

When the player dies, Wolfenstein turns the pixels red one by one, in a random-looking order. The tutorial uses a
shuffled list and admits that the original trick is hard to follow. It fits in one line:

    register = (register >> 1) ^ (-(register & 1) & 0x12000)

This is a shift register. With those two feedback bits, 17 and 14, it runs through every number from 1 to 131071
exactly once before it repeats. Read each number as a pixel, skip those outside the picture, and every pixel turns
red exactly once, with nothing to remember but one number. The test simply counts. One wrong feedback bit and it
repeats early.

### 5. Keep the rules away from the clock

`World.step(input)` is always one sixtieth of a second, and randomness comes from a seed. So the same inputs give
the same game, and a test can play ten minutes in under a second. That paid off in the bot: it finishes 250
levels in the tests, through the same inputs a person has.

It also got stuck once, in a doorway between two monsters. It always turned to the nearest one, and while it was
turning, the other one became the nearest. It now stays with one enemy until that is dead or out of sight.

### 6. Small things that would have annoyed a player

- **Held keys on Linux** repeat as release, press, release, press. Taken literally, you stutter. A release now
  counts only if no press follows within 12 ms.
- **A quick tap** can start and end between two ticks, so presses are remembered until somebody has looked.
- **Walking diagonally** is faster than straight if you just add forward and sideways.
- **The key that starts the game** shouldn't also fire a shot.
- **A door** never closes on somebody, and a **medkit** stays where it is while you're in full health.
- **A pistol that stuns** for as long as it takes to reload makes every monster harmless. The flinch is now shorter.

### 7. A failed build that looked finished

My first Makefile used the output directory as its target. When the compiler failed, the directory was already
there and new, so the next `make` said "up to date" and ran nothing. The target is now a small file that is
written last.

## How it was tested

38 tests, in groups:

- **Rays:** compared with a slow one that creeps forward in steps of 0.0005, on 1,500 random views with half-open
  doors and displaced pushwalls.
- **Levels:** 3,000 generated ones, each checked by the solver; distances compared with Bellman-Ford on 500 grids.
- **Rules:** 120 games of random key mashing in which nobody may ever be inside a wall, 250 levels finished by the
  bot, and one test for each rule above.
- **Picture:** wall heights, the seam between floor and wall, sprites behind doors, no pixel left undrawn.
- **Window:** the real program on a virtual screen, with real key presses.

I also broke the code on purpose in 51 places, one at a time. The tests missed 7 at first, and 6 of those are caught
after new or repaired tests. (One test of dodging had been watching the end of the previous blow.) One is still
missed: the generator's own check that a secret room is large enough. The solver throws those levels out anyway,
so the check only saves time.

A frame takes about 0.25 ms to draw at 320x200, on one core.

## Limits

- **No person has played it.** The difficulty is a guess: the bot aims perfectly and rarely gets hurt. The sounds
  were checked as numbers, for side, loudness and silence at the end, but nobody has heard them.
- Tested on Linux with a virtual screen. Not on Windows or macOS.
- One kind of monster and two weapons. Keyboard only, no mouse.
- Once a monster has noticed you, it always knows where you are.
- No saved games. `--level N --seed S` gets you back to a level.

## Try next

1. Mouse look: hide the pointer and put it back in the middle each frame with `java.awt.Robot`.
2. Keys and locked doors. The solver's state then needs the keys you hold.
3. A monster that shoots, so that corners matter more.
4. Monsters that lose track of you and go to where they last saw you.

## License

Licensed under the MIT License; see the LICENSE file at the repository root.
Follows the tutorial "Retro Rampage" by Nick Lockwood (https://github.com/nicklockwood/RetroRampage, MIT); its code,
pictures and sounds aren't used here.
