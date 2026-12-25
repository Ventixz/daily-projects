//! Original pixel art for Starfall. All sprites are 1-bit; colour comes from the renderer.

use crate::buffer::Sprite;
use std::sync::OnceLock;

pub struct Sprites {
    pub player: Sprite,
    pub player_wreck: [Sprite; 2],
    /// Indexed by `AlienKind::index()`, then by animation frame.
    pub aliens: [[Sprite; 2]; 3],
    pub burst: Sprite,
    pub player_shot: Sprite,
    pub alien_shot: [Sprite; 2],
}

#[rustfmt::skip]
fn build() -> Sprites {
    Sprites {
        player: Sprite::from_rows(&[
            "......#......",
            ".....###.....",
            ".....#.#.....",
            "..#.#####.#..",
            ".###########.",
            "#############",
            "##.##...##.##",
            "#...........#",
        ]),
        player_wreck: [
            Sprite::from_rows(&[
                ".....#.......",
                "..#.......#..",
                "....#.#.#....",
                ".#..###.#..#.",
                "...#####.#...",
                "#.#########.#",
                ".##.#...##.#.",
                "#....#.#....#",
            ]),
            Sprite::from_rows(&[
                ".#.......#...",
                "......#.....#",
                "..#.#...#.#..",
                "....##.##....",
                "#.##.###.#..#",
                ".##########..",
                "##.#.#.#.#.##",
                ".#...#...#.#.",
            ]),
        ],
        aliens: [
            // Jelly: top row, 30 points.
            [
                Sprite::from_rows(&[
                    "..#####..",
                    ".#######.",
                    "##.###.##",
                    "#########",
                    "#.#.#.#.#",
                    "#.#.#.#.#",
                    ".#.#.#.#.",
                    ".........",
                ]),
                Sprite::from_rows(&[
                    "..#####..",
                    ".#######.",
                    "##.###.##",
                    "#########",
                    ".#.#.#.#.",
                    ".#.#.#.#.",
                    "#.#.#.#.#",
                    ".........",
                ]),
            ],
            // Beetle: middle rows, 20 points.
            [
                Sprite::from_rows(&[
                    "....###....",
                    ".#.#####.#.",
                    "#.###.###.#",
                    ".####.####.",
                    "..###.###..",
                    ".#.#...#.#.",
                    "#..#...#..#",
                    "...........",
                ]),
                Sprite::from_rows(&[
                    "....###....",
                    ".#.#####.#.",
                    "#.###.###.#",
                    ".####.####.",
                    "..###.###..",
                    ".#.#...#.#.",
                    ".#..#.#..#.",
                    "...........",
                ]),
            ],
            // Pod: bottom rows, 10 points.
            [
                Sprite::from_rows(&[
                    ".....##.....",
                    "....####....",
                    "..########..",
                    ".###.##.###.",
                    "############",
                    "...#....#...",
                    "..#.#..#.#..",
                    ".#........#.",
                ]),
                Sprite::from_rows(&[
                    ".....##.....",
                    "....####....",
                    "..########..",
                    ".###.##.###.",
                    "############",
                    "...#....#...",
                    "...#....#...",
                    "..##....##..",
                ]),
            ],
        ],
        burst: Sprite::from_rows(&[
            "..#...#...#..",
            "...#..#..#...",
            "#...#...#...#",
            ".#.........#.",
            "#...#...#...#",
            "...#..#..#...",
            "..#...#...#..",
        ]),
        player_shot: Sprite::from_rows(&["#", "#", "#", "#"]),
        alien_shot: [
            Sprite::from_rows(&["#..", ".#.", "..#", ".#.", "#..", ".#."]),
            Sprite::from_rows(&["..#", ".#.", "#..", ".#.", "..#", ".#."]),
        ],
    }
}

pub fn sprites() -> &'static Sprites {
    static S: OnceLock<Sprites> = OnceLock::new();
    S.get_or_init(build)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animation_frames_share_dimensions() {
        let s = sprites();
        for (i, frames) in s.aliens.iter().enumerate() {
            assert_eq!((frames[0].w, frames[0].h), (frames[1].w, frames[1].h), "alien {i}");
            assert_ne!(frames[0], frames[1], "alien {i} frames should differ");
            assert!(frames[0].w <= 16, "alien {i} must fit its 16px formation cell");
        }
        assert_eq!((s.player_wreck[0].w, s.player_wreck[0].h), (s.player.w, s.player.h));
        assert_eq!((s.player_wreck[1].w, s.player_wreck[1].h), (s.player.w, s.player.h));
    }
}
