use starfall::autopilot::autopilot;
use starfall::game::{Event, Game, Input, Phase, HEIGHT, WIDTH};
use starfall::render::{new_frame, render};
use starfall::{ppm, term};
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const USAGE: &str = "\
starfall - an invader-style arcade shooter

USAGE:
    starfall [play] [--seed N] [--scale 1-4]
    starfall demo [--seed N] [--frames N] [--out FILE.ppm] [--ppm-scale N]

CONTROLS (play):
    left/right or a/d   move        space or w   fire
    p                   pause       r            restart after game over
    q or Ctrl-C         quit

`demo` runs the built-in autopilot headlessly at full speed, prints a summary
and (with --out) saves the final frame as a PPM image.";

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);

struct Opts {
    mode: String,
    seed: u64,
    frames: u64,
    out: Option<PathBuf>,
    scale: Option<usize>,
    ppm_scale: usize,
}

fn parse_args() -> Result<Opts, String> {
    let mut o = Opts { mode: "play".into(), seed: 0, frames: 3600, out: None, scale: None, ppm_scale: 2 };
    let mut seed_given = false;
    let mut args = std::env::args().skip(1);
    let num = |name: &str, v: Option<String>| -> Result<u64, String> {
        v.ok_or(format!("{name} needs a value"))?.parse().map_err(|_| format!("{name} needs a number"))
    };
    while let Some(a) = args.next() {
        match a.as_str() {
            "play" | "demo" => o.mode = a,
            "--seed" => {
                o.seed = num("--seed", args.next())?;
                seed_given = true;
            }
            "--frames" => o.frames = num("--frames", args.next())?,
            "--out" => o.out = Some(args.next().ok_or("--out needs a path")?.into()),
            "--scale" => o.scale = Some(num("--scale", args.next())?.clamp(1, 4) as usize),
            "--ppm-scale" => o.ppm_scale = num("--ppm-scale", args.next())?.clamp(1, 8) as usize,
            "-h" | "--help" => return Err(String::new()),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if !seed_given && o.mode == "play" {
        o.seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
    }
    Ok(o)
}

fn demo(o: &Opts) -> std::io::Result<()> {
    let mut g = Game::new(o.seed);
    let (mut kills, mut hits, mut waves) = (0u32, 0u32, 0u32);
    let mut ticks = 0;
    while ticks < o.frames {
        for e in g.step(autopilot(&g)) {
            match e {
                Event::AlienKilled { .. } => kills += 1,
                Event::PlayerHit { .. } => hits += 1,
                Event::WaveCleared { .. } => waves += 1,
                _ => {}
            }
        }
        ticks += 1;
        if g.phase == Phase::GameOver {
            break;
        }
    }
    let phase = match g.phase {
        Phase::GameOver => "game over",
        _ => "playing",
    };
    println!(
        "seed {} | {} ticks ({:.1} s of play) | score {} | wave {} | lives {} | kills {} | hits taken {} | waves cleared {} | {}",
        o.seed,
        ticks,
        ticks as f64 / 60.0,
        g.score,
        g.wave,
        g.lives,
        kills,
        hits,
        waves,
        phase
    );
    if let Some(path) = &o.out {
        let mut buf = new_frame();
        render(&g, &mut buf, false);
        ppm::write(&buf, o.ppm_scale, path)?;
        println!("wrote {} ({}x{})", path.display(), WIDTH * o.ppm_scale, HEIGHT * o.ppm_scale);
    }
    Ok(())
}

fn play(o: &Opts) -> Result<(), String> {
    let scale = match o.scale {
        Some(s) => s,
        None => {
            let (rows, cols) = term::size().ok_or("could not read the terminal size; is this an interactive terminal?")?;
            term::fit_scale(WIDTH, HEIGHT, rows, cols).ok_or(format!(
                "terminal is {cols}x{rows}; Starfall needs at least {}x{} (try a smaller font)",
                WIDTH.div_ceil(4),
                HEIGHT.div_ceil(8) + 1
            ))?
        }
    };
    let guard = term::RawTerminal::enter().map_err(|e| format!("could not set up the terminal: {e}"))?;
    let keys = term::spawn_key_reader();
    let start = Instant::now();
    let mut held = term::Held::default();
    let mut seed = o.seed;
    let mut g = Game::new(seed);
    let mut buf = new_frame();
    let mut paused = false;
    let mut out = std::io::stdout().lock();
    let mut next = Instant::now();
    'game: loop {
        let now_ms = start.elapsed().as_millis() as u64;
        while let Ok(k) = keys.try_recv() {
            match k {
                term::Key::Quit => break 'game,
                term::Key::Pause => paused = !paused,
                term::Key::Restart if g.phase == Phase::GameOver => {
                    seed = seed.wrapping_add(1);
                    g = Game::new(seed);
                }
                other => held.press(other, now_ms),
            }
        }
        let input = Input {
            left: held.is_held(term::Key::Left, now_ms),
            right: held.is_held(term::Key::Right, now_ms),
            fire: held.is_held(term::Key::Fire, now_ms),
        };
        if !paused {
            g.step(input);
        }
        // Simulate at 60 Hz, draw at 30 Hz: terminals struggle with more.
        if g.tick.is_multiple_of(2) || paused {
            render(&g, &mut buf, paused);
            let frame = term::frame_to_ansi(&buf, scale);
            if out.write_all(frame.as_bytes()).and_then(|_| out.flush()).is_err() {
                break;
            }
        }
        next += TICK;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            next = now; // fell behind (slow terminal): don't try to catch up in a burst
        }
    }
    drop(guard);
    println!("Final score: {} (wave {})", g.score, g.wave);
    Ok(())
}

fn main() {
    let o = match parse_args() {
        Ok(o) => o,
        Err(msg) => {
            if msg.is_empty() {
                println!("{USAGE}");
                return;
            }
            eprintln!("error: {msg}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    let result = if o.mode == "demo" { demo(&o).map_err(|e| e.to_string()) } else { play(&o) };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
