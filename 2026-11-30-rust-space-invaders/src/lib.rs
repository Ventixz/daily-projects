//! Starfall: an invader-style arcade shooter built from scratch.
//!
//! The game draws into a 224x256 software framebuffer (`buffer`), the same
//! resolution as the 1978 arcade cabinet the tutorial targets. That buffer can
//! then be shown in a terminal (`term`) or written to a PPM image (`ppm`).

pub mod autopilot;
pub mod buffer;
pub mod font;
pub mod game;
pub mod ppm;
pub mod render;
pub mod rng;
pub mod sprites;
pub mod term;
