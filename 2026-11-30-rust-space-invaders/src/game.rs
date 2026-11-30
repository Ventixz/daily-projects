//! Game state and the fixed-timestep update (tutorial Parts 3 and 4).
//!
//! `Game::step` advances the world by exactly one tick (1/60 s) given the
//! buttons held during that tick. It never looks at the clock or the terminal,
//! which is what makes the game testable and replayable from a seed.

use crate::buffer::{overlap, Sprite};
use crate::rng::Rng;
use crate::sprites::sprites;

pub const WIDTH: usize = 224;
pub const HEIGHT: usize = 256;

pub const COLS: usize = 11;
pub const ROWS: usize = 5;
pub const CELL_W: i32 = 16;
pub const CELL_H: i32 = 16;

/// Top edge of the play field; everything above belongs to the score bar.
pub const FIELD_TOP: i32 = 24;
pub const PLAYER_Y: i32 = 216;
pub const GROUND_Y: i32 = 232;
/// Closest any sprite may get to the left or right edge.
pub const EDGE: i32 = 6;

pub const PLAYER_SPEED: i32 = 1;
pub const PLAYER_SHOT_SPEED: i32 = 4;
pub const ALIEN_SHOT_SPEED: i32 = 2;
pub const MARCH_STEP: i32 = 2;
pub const MARCH_DROP: i32 = 8;
/// Ticks between formation steps when all 55 aliens are alive.
pub const SLOWEST_MARCH: u32 = 24;
pub const BURST_TICKS: u8 = 12;
pub const PLAYER_WRECK_TICKS: u32 = 90;
pub const WAVE_PAUSE_TICKS: u32 = 90;
pub const START_LIVES: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlienKind {
    Jelly,
    Beetle,
    Pod,
}

impl AlienKind {
    pub fn for_row(row: usize) -> AlienKind {
        match row {
            0 => AlienKind::Jelly,
            1 | 2 => AlienKind::Beetle,
            _ => AlienKind::Pod,
        }
    }
    pub fn points(self) -> u32 {
        match self {
            AlienKind::Jelly => 30,
            AlienKind::Beetle => 20,
            AlienKind::Pod => 10,
        }
    }
    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlienState {
    Alive,
    /// Showing the burst sprite for this many more ticks.
    Dying(u8),
    Dead,
}

#[derive(Clone, Debug)]
pub struct Alien {
    pub kind: AlienKind,
    pub state: AlienState,
    pub col: usize,
    pub row: usize,
}

/// The whole block of aliens moves as one: an origin, a direction and a step timer.
#[derive(Clone, Debug)]
pub struct Formation {
    pub x: i32,
    pub y: i32,
    pub dir: i32,
    pub timer: u32,
    pub frame: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Playing,
    /// The player was hit; the wreck shows for this many more ticks.
    PlayerWrecked(u32),
    /// Every alien is gone; the next wave starts after this many ticks.
    WaveCleared(u32),
    GameOver,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input {
    pub left: bool,
    pub right: bool,
    pub fire: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Fired,
    AlienKilled { kind: AlienKind, points: u32 },
    ShotsCollided,
    PlayerHit { lives_left: u32 },
    Invaded,
    WaveCleared { wave: u32 },
    WaveStarted { wave: u32 },
    GameOver { score: u32 },
}

#[derive(Clone, Debug)]
pub struct Game {
    pub aliens: Vec<Alien>,
    pub formation: Formation,
    pub player_x: i32,
    pub player_shot: Option<Shot>,
    pub alien_shots: Vec<Shot>,
    pub score: u32,
    pub lives: u32,
    pub wave: u32,
    pub phase: Phase,
    pub tick: u64,
    rng: Rng,
}

pub fn alien_sprite(kind: AlienKind, frame: usize) -> &'static Sprite {
    &sprites().aliens[kind.index()][frame & 1]
}

impl Game {
    pub fn new(seed: u64) -> Game {
        let mut g = Game {
            aliens: Vec::new(),
            formation: Formation { x: 0, y: 0, dir: 1, timer: 0, frame: 0 },
            player_x: (WIDTH as i32 - sprites().player.w as i32) / 2,
            player_shot: None,
            alien_shots: Vec::new(),
            score: 0,
            lives: START_LIVES,
            wave: 0,
            phase: Phase::Playing,
            tick: 0,
            rng: Rng::new(seed),
        };
        g.start_wave(1);
        g
    }

    fn start_wave(&mut self, wave: u32) {
        self.wave = wave;
        self.aliens = (0..ROWS)
            .flat_map(|row| (0..COLS).map(move |col| (row, col)))
            .map(|(row, col)| Alien { kind: AlienKind::for_row(row), state: AlienState::Alive, col, row })
            .collect();
        let formation_w = COLS as i32 * CELL_W;
        // Each new wave starts a little lower, as in the arcade game; capped so it stays winnable.
        let drop = (wave.saturating_sub(1)).min(4) as i32 * MARCH_DROP;
        self.formation = Formation { x: (WIDTH as i32 - formation_w) / 2, y: FIELD_TOP + 24 + drop, dir: 1, timer: 0, frame: 0 };
        self.player_shot = None;
        self.alien_shots.clear();
        self.phase = Phase::Playing;
    }

    /// Top-left corner of an alien on screen. Narrow sprites are centred in their cell.
    pub fn alien_pos(&self, a: &Alien) -> (i32, i32) {
        let s = alien_sprite(a.kind, 0);
        let x = self.formation.x + a.col as i32 * CELL_W + (CELL_W - s.w as i32) / 2;
        let y = self.formation.y + a.row as i32 * CELL_H;
        (x, y)
    }

    pub fn alive_count(&self) -> usize {
        self.aliens.iter().filter(|a| a.state == AlienState::Alive).count()
    }

    /// Ticks between formation steps: the fewer aliens remain, the faster they march.
    pub fn march_interval(&self) -> u32 {
        let alive = self.alive_count() as u32;
        let total = (ROWS * COLS) as u32;
        1 + alive * (SLOWEST_MARCH - 1) / total
    }

    /// At most this many alien shots may be in flight; grows with the wave number.
    pub fn max_alien_shots(&self) -> usize {
        (2 + self.wave as usize).min(6)
    }

    pub fn step(&mut self, input: Input) -> Vec<Event> {
        self.tick += 1;
        let mut ev = Vec::new();
        match self.phase {
            Phase::GameOver => {}
            Phase::PlayerWrecked(t) => {
                self.update_dying_aliens();
                if t > 1 {
                    self.phase = Phase::PlayerWrecked(t - 1);
                } else if self.lives == 0 {
                    self.phase = Phase::GameOver;
                    ev.push(Event::GameOver { score: self.score });
                } else {
                    self.player_x = (WIDTH as i32 - sprites().player.w as i32) / 2;
                    self.phase = Phase::Playing;
                }
            }
            Phase::WaveCleared(t) => {
                if t > 1 {
                    self.phase = Phase::WaveCleared(t - 1);
                } else {
                    self.start_wave(self.wave + 1);
                    ev.push(Event::WaveStarted { wave: self.wave });
                }
            }
            Phase::Playing => self.step_playing(input, &mut ev),
        }
        ev
    }

    fn step_playing(&mut self, input: Input, ev: &mut Vec<Event>) {
        let s = sprites();

        // Player movement, clamped to the field.
        let dx = (input.right as i32 - input.left as i32) * PLAYER_SPEED;
        let max_x = WIDTH as i32 - EDGE - s.player.w as i32;
        self.player_x = (self.player_x + dx).clamp(EDGE, max_x);

        // One player shot on screen at a time; holding fire re-fires once it is gone.
        if input.fire && self.player_shot.is_none() {
            self.player_shot = Some(Shot { x: self.player_x + s.player.w as i32 / 2, y: PLAYER_Y - s.player_shot.h as i32 });
            ev.push(Event::Fired);
        }

        self.update_player_shot(ev);
        self.update_dying_aliens();
        self.march(ev);
        if self.phase == Phase::GameOver {
            return;
        }
        self.alien_fire();
        self.update_alien_shots(ev);

        if self.phase == Phase::Playing && self.aliens.iter().all(|a| a.state == AlienState::Dead) {
            self.phase = Phase::WaveCleared(WAVE_PAUSE_TICKS);
            ev.push(Event::WaveCleared { wave: self.wave });
        }
    }

    fn update_player_shot(&mut self, ev: &mut Vec<Event>) {
        let s = sprites();
        let Some(mut shot) = self.player_shot.take() else { return };
        shot.y -= PLAYER_SHOT_SPEED;
        if shot.y + (s.player_shot.h as i32) < FIELD_TOP {
            return; // flew off the top
        }
        // Shots can meet head-on; both are destroyed.
        let frame = (self.tick / 4) as usize & 1;
        if let Some(i) =
            self.alien_shots.iter().position(|a| overlap(&s.player_shot, shot.x, shot.y, &s.alien_shot[frame], a.x, a.y))
        {
            self.alien_shots.remove(i);
            ev.push(Event::ShotsCollided);
            return;
        }
        let hit = self.aliens.iter().position(|a| {
            if a.state != AlienState::Alive {
                return false;
            }
            let (ax, ay) = self.alien_pos(a);
            overlap(&s.player_shot, shot.x, shot.y, alien_sprite(a.kind, self.formation.frame), ax, ay)
        });
        match hit {
            Some(i) => {
                let a = &mut self.aliens[i];
                a.state = AlienState::Dying(BURST_TICKS);
                let points = a.kind.points();
                self.score += points;
                ev.push(Event::AlienKilled { kind: a.kind, points });
            }
            None => self.player_shot = Some(shot),
        }
    }

    fn update_dying_aliens(&mut self) {
        for a in &mut self.aliens {
            if let AlienState::Dying(t) = a.state {
                a.state = if t > 1 { AlienState::Dying(t - 1) } else { AlienState::Dead };
            }
        }
    }

    fn march(&mut self, ev: &mut Vec<Event>) {
        self.formation.timer += 1;
        if self.formation.timer < self.march_interval() {
            return;
        }
        self.formation.timer = 0;
        let alive: Vec<(i32, i32, usize)> = self
            .aliens
            .iter()
            .filter(|a| a.state == AlienState::Alive)
            .map(|a| {
                let (x, _) = self.alien_pos(a);
                (x, x + alien_sprite(a.kind, 0).w as i32, a.row)
            })
            .collect();
        if alive.is_empty() {
            return;
        }
        self.formation.frame ^= 1;
        let min_x = alive.iter().map(|a| a.0).min().unwrap();
        let max_x = alive.iter().map(|a| a.1).max().unwrap();
        let next_min = min_x + self.formation.dir * MARCH_STEP;
        let next_max = max_x + self.formation.dir * MARCH_STEP;
        if next_min < EDGE || next_max > WIDTH as i32 - EDGE {
            // Hitting a wall: drop a row and turn around instead of stepping sideways.
            self.formation.y += MARCH_DROP;
            self.formation.dir = -self.formation.dir;
        } else {
            self.formation.x += self.formation.dir * MARCH_STEP;
        }
        // The lowest surviving row reaching the player's line ends the game outright.
        let lowest_row = alive.iter().map(|a| a.2).max().unwrap() as i32;
        let bottom = self.formation.y + lowest_row * CELL_H + alien_sprite(AlienKind::Pod, 0).h as i32;
        if bottom >= PLAYER_Y {
            self.lives = 0;
            self.phase = Phase::GameOver;
            ev.push(Event::Invaded);
            ev.push(Event::GameOver { score: self.score });
        }
    }

    fn alien_fire(&mut self) {
        if self.alien_shots.len() >= self.max_alien_shots() {
            return;
        }
        // Roughly one shot attempt every ~40 ticks on wave 1, getting more frequent.
        let odds = 40u32.saturating_sub(4 * (self.wave - 1)).max(12);
        if !self.rng.chance(1, odds) {
            return;
        }
        let mut columns: Vec<usize> = self.aliens.iter().filter(|a| a.state == AlienState::Alive).map(|a| a.col).collect();
        columns.sort_unstable();
        columns.dedup();
        if columns.is_empty() {
            return;
        }
        let col = columns[self.rng.below(columns.len() as u32) as usize];
        // Only the bottom-most alien in a column can shoot, so they never hit each other.
        let shooter = self.aliens.iter().filter(|a| a.col == col && a.state == AlienState::Alive).max_by_key(|a| a.row).unwrap();
        let (x, y) = self.alien_pos(shooter);
        let s = alien_sprite(shooter.kind, 0);
        self.alien_shots.push(Shot { x: x + s.w as i32 / 2 - 1, y: y + s.h as i32 });
    }

    fn update_alien_shots(&mut self, ev: &mut Vec<Event>) {
        let s = sprites();
        let frame = (self.tick / 4) as usize & 1;
        for shot in &mut self.alien_shots {
            shot.y += ALIEN_SHOT_SPEED;
        }
        self.alien_shots.retain(|a| a.y < GROUND_Y);
        let hit = self.alien_shots.iter().any(|a| overlap(&s.alien_shot[frame], a.x, a.y, &s.player, self.player_x, PLAYER_Y));
        if hit {
            self.lives -= 1;
            self.alien_shots.clear();
            self.player_shot = None;
            self.phase = Phase::PlayerWrecked(PLAYER_WRECK_TICKS);
            ev.push(Event::PlayerHit { lives_left: self.lives });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: Input = Input { left: false, right: false, fire: false };
    const FIRE: Input = Input { left: false, right: false, fire: true };

    /// A game where the aliens never shoot, so tests can isolate one mechanic.
    fn quiet(seed: u64) -> Game {
        let mut g = Game::new(seed);
        g.wave = 1;
        g
    }

    fn step_n(g: &mut Game, input: Input, n: usize) -> Vec<Event> {
        (0..n)
            .flat_map(|_| {
                g.alien_shots.clear();
                g.step(input)
            })
            .collect()
    }

    #[test]
    fn new_game_layout() {
        let g = Game::new(1);
        assert_eq!(g.aliens.len(), 55);
        assert_eq!(g.alive_count(), 55);
        assert_eq!((g.lives, g.wave, g.score, g.phase), (3, 1, 0, Phase::Playing));
        assert_eq!(g.aliens.iter().filter(|a| a.kind == AlienKind::Jelly).count(), 11);
        assert_eq!(g.aliens.iter().filter(|a| a.kind == AlienKind::Beetle).count(), 22);
        assert_eq!(g.march_interval(), SLOWEST_MARCH);
    }

    #[test]
    fn player_is_clamped_to_the_field() {
        let mut g = quiet(1);
        step_n(&mut g, Input { left: true, ..IDLE }, 300);
        assert_eq!(g.player_x, EDGE);
        step_n(&mut g, Input { right: true, ..IDLE }, 300);
        assert_eq!(g.player_x, WIDTH as i32 - EDGE - sprites().player.w as i32);
        let x = g.player_x;
        step_n(&mut g, Input { left: true, right: true, fire: false }, 10);
        assert_eq!(g.player_x, x, "both directions cancel");
    }

    #[test]
    fn only_one_player_shot_at_a_time() {
        let mut g = quiet(1);
        let ev = g.step(FIRE);
        assert_eq!(ev, vec![Event::Fired]);
        let first = g.player_shot.clone().unwrap();
        let ev = g.step(FIRE);
        assert!(!ev.contains(&Event::Fired));
        assert_eq!(g.player_shot.as_ref().unwrap().y, first.y - PLAYER_SHOT_SPEED);
    }

    #[test]
    fn shot_kills_the_bottom_alien_in_its_column_and_scores() {
        let mut g = quiet(1);
        // Put the player under column 5 (the middle). Formation moves 2px per 24 ticks, so it stays aligned.
        let target = g.aliens.iter().find(|a| a.col == 5 && a.row == 4).unwrap().clone();
        let (ax, _) = g.alien_pos(&target);
        g.player_x = ax + alien_sprite(AlienKind::Pod, 0).w as i32 / 2 - sprites().player.w as i32 / 2;
        let mut events = g.step(FIRE);
        events.extend(step_n(&mut g, IDLE, 60));
        let kills: Vec<_> = events.iter().filter(|e| matches!(e, Event::AlienKilled { .. })).collect();
        assert_eq!(kills, vec![&Event::AlienKilled { kind: AlienKind::Pod, points: 10 }]);
        assert_eq!(g.score, 10);
        let a = g.aliens.iter().find(|a| a.col == 5 && a.row == 4).unwrap();
        assert_eq!(a.state, AlienState::Dead, "burst finished after {BURST_TICKS} ticks");
        assert_eq!(g.alive_count(), 54);
        assert!(g.player_shot.is_none());
    }

    #[test]
    fn shot_through_the_gap_between_columns_misses() {
        let mut g = quiet(1);
        // Between column 0 and column 1 there's a gap wider than the shot. Aim at its right
        // side: the formation drifts right by 2 px while the shot climbs past it.
        let gap_x = g.formation.x + CELL_W + 1;
        g.player_x = gap_x - sprites().player.w as i32 / 2;
        g.step(FIRE);
        let events = step_n(&mut g, IDLE, 60);
        assert!(!events.iter().any(|e| matches!(e, Event::AlienKilled { .. })));
        assert!(g.player_shot.is_none(), "shot left the top of the field");
        assert_eq!(g.score, 0);
    }

    #[test]
    fn formation_marches_then_drops_and_reverses_at_the_wall() {
        let mut g = quiet(1);
        let (x0, y0) = (g.formation.x, g.formation.y);
        step_n(&mut g, IDLE, SLOWEST_MARCH as usize);
        assert_eq!((g.formation.x, g.formation.y, g.formation.frame), (x0 + MARCH_STEP, y0, 1));
        let mut steps = 0;
        while g.formation.dir == 1 {
            step_n(&mut g, IDLE, 1);
            steps += 1;
            assert!(steps < 10_000);
        }
        assert_eq!(g.formation.y, y0 + MARCH_DROP);
        let right_edge = g.aliens.iter().map(|a| g.alien_pos(a).0 + alien_sprite(a.kind, 0).w as i32).max().unwrap();
        assert!(right_edge <= WIDTH as i32 - EDGE && right_edge > WIDTH as i32 - EDGE - MARCH_STEP);
    }

    #[test]
    fn fewer_aliens_march_faster() {
        let mut g = quiet(1);
        for a in g.aliens.iter_mut().skip(1) {
            a.state = AlienState::Dead;
        }
        assert_eq!(g.march_interval(), 1);
        for a in g.aliens.iter_mut().take(28) {
            a.state = AlienState::Alive;
        }
        assert!(g.march_interval() > 1 && g.march_interval() < SLOWEST_MARCH);
    }

    #[test]
    fn wall_detection_uses_surviving_columns_only() {
        let mut g = quiet(1);
        // Kill the two right-most columns: the block can now travel further right.
        for a in g.aliens.iter_mut().filter(|a| a.col >= COLS - 2) {
            a.state = AlienState::Dead;
        }
        let x0 = g.formation.x;
        while g.formation.dir == 1 {
            step_n(&mut g, IDLE, 1);
        }
        assert!(g.formation.x - x0 > 2 * CELL_W - MARCH_STEP * 2, "travelled {} px", g.formation.x - x0);
    }

    #[test]
    fn invasion_ends_the_game() {
        let mut g = quiet(1);
        g.formation.y = PLAYER_Y - 4 * CELL_H - 8 - 1; // one step above the line
        g.formation.timer = SLOWEST_MARCH - 1;
        g.formation.dir = 1;
        g.formation.x = EDGE + 200; // force a drop at the next step
        let ev = g.step(IDLE);
        assert!(ev.contains(&Event::Invaded), "{ev:?}");
        assert_eq!((g.phase, g.lives), (Phase::GameOver, 0));
        let before = g.clone();
        g.step(Input { left: true, right: false, fire: true });
        assert_eq!(g.player_x, before.player_x, "game over freezes the world");
    }

    #[test]
    fn alien_shot_wrecks_player_who_respawns() {
        let mut g = quiet(1);
        g.alien_shots.push(Shot { x: g.player_x + 5, y: PLAYER_Y - 6 });
        let ev = g.step(IDLE);
        assert!(ev.contains(&Event::PlayerHit { lives_left: 2 }), "{ev:?}");
        assert_eq!(g.phase, Phase::PlayerWrecked(PLAYER_WRECK_TICKS));
        assert!(g.alien_shots.is_empty());
        let fx = g.formation.x;
        for _ in 0..PLAYER_WRECK_TICKS {
            g.step(Input { right: true, ..IDLE });
        }
        assert_eq!(g.phase, Phase::Playing);
        assert_eq!(g.formation.x, fx, "aliens pause while the wreck is shown");
        assert_eq!(g.player_x, (WIDTH as i32 - sprites().player.w as i32) / 2);
    }

    #[test]
    fn last_life_lost_is_game_over() {
        let mut g = quiet(1);
        g.lives = 1;
        g.alien_shots.push(Shot { x: g.player_x + 5, y: PLAYER_Y - 6 });
        g.step(IDLE);
        let mut over = vec![];
        for _ in 0..PLAYER_WRECK_TICKS {
            over.extend(g.step(IDLE));
        }
        assert_eq!(g.phase, Phase::GameOver);
        assert_eq!(over, vec![Event::GameOver { score: 0 }]);
    }

    #[test]
    fn shots_collide_head_on() {
        let mut g = quiet(1);
        g.player_shot = Some(Shot { x: 100, y: 150 });
        g.alien_shots.push(Shot { x: 99, y: 146 });
        let ev = g.step(IDLE);
        assert!(ev.contains(&Event::ShotsCollided), "{ev:?}");
        assert!(g.player_shot.is_none());
        assert!(g.alien_shots.is_empty());
    }

    #[test]
    fn clearing_a_wave_starts_the_next_one_lower() {
        let mut g = quiet(1);
        g.score = 500;
        for a in &mut g.aliens {
            a.state = AlienState::Dead;
        }
        let y1 = g.formation.y;
        let ev = g.step(IDLE);
        assert_eq!(ev, vec![Event::WaveCleared { wave: 1 }]);
        let mut ev = vec![];
        for _ in 0..WAVE_PAUSE_TICKS {
            ev.extend(g.step(IDLE));
        }
        assert_eq!(ev, vec![Event::WaveStarted { wave: 2 }]);
        assert_eq!((g.wave, g.alive_count(), g.score, g.phase), (2, 55, 500, Phase::Playing));
        assert_eq!(g.formation.y - y1, MARCH_DROP);
    }

    #[test]
    fn aliens_shoot_only_from_the_bottom_of_a_column() {
        let mut g = Game::new(3);
        let bottom_y = g.alien_pos(&g.aliens[54]).1 + 8;
        let mut fired = 0;
        for _ in 0..2000 {
            let before = g.alien_shots.len();
            g.step(IDLE);
            if g.alien_shots.len() > before {
                fired += 1;
                let s = g.alien_shots.last().unwrap();
                assert_eq!(s.y, bottom_y + (g.formation.y - Game::new(3).formation.y) + ALIEN_SHOT_SPEED);
            }
            if g.phase != Phase::Playing {
                break;
            }
            assert!(g.alien_shots.len() <= g.max_alien_shots());
        }
        assert!(fired > 0, "aliens should shoot at some point");
    }

    #[test]
    fn same_seed_same_game() {
        let script = |i: u64| Input { left: i % 90 < 30, right: i % 90 >= 60, fire: i.is_multiple_of(7) };
        let run = |seed| {
            let mut g = Game::new(seed);
            let mut all = vec![];
            for i in 0..3000 {
                all.extend(g.step(script(i)));
            }
            (g.score, g.lives, g.player_x, g.formation.x, g.formation.y, format!("{all:?}"))
        };
        assert_eq!(run(11), run(11));
        assert_ne!(run(11).5, run(12).5);
    }
}
