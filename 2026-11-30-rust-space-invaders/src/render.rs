//! Turns a `Game` into pixels. Pure function of the game state: no I/O.

use crate::buffer::Buffer;
use crate::font::{draw_text, text_width};
use crate::game::{alien_sprite, AlienKind, AlienState, Game, Phase, GROUND_Y, HEIGHT, PLAYER_Y, WIDTH};
use crate::sprites::sprites;

pub const BLACK: u32 = 0x000000;
pub const WHITE: u32 = 0xF0F0F0;
pub const GREEN: u32 = 0x30E050;
pub const RED: u32 = 0xF04040;
pub const AMBER: u32 = 0xF0B030;

pub fn alien_color(kind: AlienKind) -> u32 {
    match kind {
        AlienKind::Jelly => 0xF060D0,
        AlienKind::Beetle => 0x50D0F0,
        AlienKind::Pod => 0xE0E060,
    }
}

pub fn new_frame() -> Buffer {
    Buffer::new(WIDTH, HEIGHT)
}

fn centered(buf: &mut Buffer, text: &str, y: i32, color: u32) {
    draw_text(buf, text, (WIDTH as i32 - text_width(text)) / 2, y, color);
}

pub fn render(game: &Game, buf: &mut Buffer, paused: bool) {
    let s = sprites();
    buf.clear(BLACK);

    // Score bar.
    draw_text(buf, &format!("SCORE {:05}", game.score), 8, 8, WHITE);
    let wave = format!("WAVE {}", game.wave);
    draw_text(buf, &wave, WIDTH as i32 - 8 - text_width(&wave), 8, WHITE);

    for a in &game.aliens {
        let (x, y) = game.alien_pos(a);
        match a.state {
            AlienState::Alive => buf.draw_sprite(alien_sprite(a.kind, game.formation.frame), x, y, alien_color(a.kind)),
            AlienState::Dying(_) => {
                let w = alien_sprite(a.kind, 0).w as i32;
                buf.draw_sprite(&s.burst, x + (w - s.burst.w as i32) / 2, y, WHITE)
            }
            AlienState::Dead => {}
        }
    }

    match game.phase {
        Phase::PlayerWrecked(t) => buf.draw_sprite(&s.player_wreck[(t / 6) as usize & 1], game.player_x, PLAYER_Y, RED),
        Phase::GameOver if game.lives == 0 => {}
        _ => buf.draw_sprite(&s.player, game.player_x, PLAYER_Y, GREEN),
    }

    if let Some(shot) = &game.player_shot {
        buf.draw_sprite(&s.player_shot, shot.x, shot.y, WHITE);
    }
    let frame = (game.tick / 4) as usize & 1;
    for shot in &game.alien_shots {
        buf.draw_sprite(&s.alien_shot[frame], shot.x, shot.y, AMBER);
    }

    // Ground line and remaining lives (the ship in play is not counted as a reserve).
    buf.fill_rect(0, GROUND_Y, WIDTH, 1, GREEN);
    let reserves = match game.phase {
        Phase::PlayerWrecked(_) | Phase::GameOver => game.lives,
        _ => game.lives.saturating_sub(1),
    };
    draw_text(buf, &game.lives.to_string(), 8, GROUND_Y + 6, WHITE);
    for i in 0..reserves {
        buf.draw_sprite(&s.player, 20 + i as i32 * 16, GROUND_Y + 5, GREEN);
    }

    match game.phase {
        Phase::GameOver => {
            centered(buf, "GAME OVER", 120, RED);
            centered(buf, "R RESTART  Q QUIT", 136, WHITE);
        }
        Phase::WaveCleared(_) => centered(buf, &format!("WAVE {} CLEAR", game.wave), 120, GREEN),
        _ if paused => centered(buf, "PAUSED", 120, WHITE),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Input;

    fn count(buf: &Buffer, color: u32) -> usize {
        buf.px.iter().filter(|&&c| c == color).count()
    }

    #[test]
    fn draws_every_alien_and_the_player() {
        let g = Game::new(1);
        let mut buf = new_frame();
        render(&g, &mut buf, false);
        let lit = |k| {
            g.aliens.iter().filter(|a| a.kind == k).count()
                * (0..alien_sprite(k, 0).h)
                    .flat_map(|y| (0..alien_sprite(k, 0).w).map(move |x| (x, y)))
                    .filter(|&(x, y)| alien_sprite(k, 0).get(x, y))
                    .count()
        };
        assert_eq!(count(&buf, alien_color(AlienKind::Jelly)), lit(AlienKind::Jelly));
        assert_eq!(count(&buf, alien_color(AlienKind::Pod)), lit(AlienKind::Pod));
        // Player pixel at the ship's nose.
        assert_eq!(buf.get(g.player_x as usize + 6, PLAYER_Y as usize), GREEN);
    }

    #[test]
    fn overlays_follow_phase() {
        let mut g = Game::new(1);
        let mut plain = new_frame();
        render(&g, &mut plain, false);
        let mut paused = new_frame();
        render(&g, &mut paused, true);
        assert!(count(&paused, WHITE) > count(&plain, WHITE), "PAUSED text drawn");

        g.lives = 1;
        g.alien_shots.push(crate::game::Shot { x: g.player_x + 5, y: PLAYER_Y - 6 });
        for _ in 0..200 {
            g.step(Input::default());
        }
        let mut over = new_frame();
        render(&g, &mut over, false);
        assert!(count(&over, RED) > 50, "GAME OVER text drawn in red");
        assert_eq!(over.get(g.player_x as usize + 6, PLAYER_Y as usize), BLACK, "no ship after game over");
    }
}
