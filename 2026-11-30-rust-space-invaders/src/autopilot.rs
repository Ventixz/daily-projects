//! A simple bot that plays the game, used by `starfall demo` and the end-to-end tests.

use crate::game::{alien_sprite, AlienState, Game, Input, Phase, PLAYER_Y};
use crate::sprites::sprites;

pub fn autopilot(g: &Game) -> Input {
    if g.phase != Phase::Playing {
        return Input::default();
    }
    let pw = sprites().player.w as i32;
    let center = g.player_x + pw / 2;

    // Dodge first: an incoming shot that will land on the ship within ~40 px.
    if let Some(threat) = g.alien_shots.iter().find(|s| s.y > PLAYER_Y - 48 && (s.x + 1 - center).abs() <= pw / 2 + 3) {
        let go_left = threat.x + 1 >= center;
        // Running into the wall is worse than running through the shot's path.
        let at_left_wall = g.player_x <= crate::game::EDGE + 1;
        let at_right_wall = g.player_x + pw >= crate::game::WIDTH as i32 - crate::game::EDGE - 1;
        let left = (go_left && !at_left_wall) || at_right_wall;
        return Input { left, right: !left, fire: false };
    }

    // Otherwise chase the lowest alien (the most dangerous one), nearest first.
    let target = g
        .aliens
        .iter()
        .filter(|a| a.state == AlienState::Alive)
        .map(|a| {
            let (x, y) = g.alien_pos(a);
            (x + alien_sprite(a.kind, 0).w as i32 / 2, y)
        })
        .max_by_key(|&(x, y)| (y, -(x - center).abs()));
    let Some((tx, _)) = target else { return Input::default() };
    let dx = tx - center;
    Input { left: dx < -1, right: dx > 1, fire: dx.abs() <= 3 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Shot;

    #[test]
    fn dodges_an_incoming_shot() {
        let mut g = Game::new(1);
        let center = g.player_x + 6;
        g.alien_shots.push(Shot { x: center + 1, y: PLAYER_Y - 20 });
        let i = autopilot(&g);
        assert!(i.left && !i.right && !i.fire);
    }

    #[test]
    fn clears_a_wave_and_scores() {
        let mut g = Game::new(5);
        let mut best_wave = 1;
        for _ in 0..60 * 120 {
            g.step(autopilot(&g));
            best_wave = best_wave.max(g.wave);
            if g.phase == Phase::GameOver {
                break;
            }
        }
        assert!(best_wave >= 2, "bot should clear wave 1 (reached wave {best_wave}, score {})", g.score);
    }
}
