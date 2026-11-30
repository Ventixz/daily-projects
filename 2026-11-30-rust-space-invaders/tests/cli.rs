//! End-to-end tests against the real `starfall` binary.

use std::process::Command;

fn starfall(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_starfall")).args(args).output().expect("run starfall")
}

fn tmp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("starfall-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn demo_writes_a_valid_ppm_and_is_deterministic() {
    let (a, b) = (tmp("a.ppm"), tmp("b.ppm"));
    let out_a = starfall(&["demo", "--seed", "4", "--frames", "900", "--out", a.to_str().unwrap()]);
    let out_b = starfall(&["demo", "--seed", "4", "--frames", "900", "--out", b.to_str().unwrap(), "--ppm-scale", "2"]);
    assert!(out_a.status.success(), "{}", String::from_utf8_lossy(&out_a.stderr));
    let summary = String::from_utf8(out_a.stdout).unwrap();
    assert!(summary.contains("seed 4 | 900 ticks"), "{summary}");
    assert!(summary.contains("wrote"), "{summary}");
    let first_line = |s: &str| s.lines().next().unwrap().to_string();
    assert_eq!(first_line(&String::from_utf8(out_b.stdout).unwrap()), first_line(&summary));

    let img = std::fs::read(&a).unwrap();
    let header = b"P6\n448 512\n255\n";
    assert_eq!(&img[..header.len()], header);
    assert_eq!(img.len(), header.len() + 448 * 512 * 3);
    assert_eq!(img, std::fs::read(&b).unwrap(), "same seed, same frame");
    // The frame isn't blank: plenty of non-black pixels.
    let lit = img[header.len()..].chunks(3).filter(|p| p != &[0, 0, 0]).count();
    assert!(lit > 2000, "only {lit} lit pixels");
}

#[test]
fn autopilot_makes_progress_over_a_long_run() {
    let out = starfall(&["demo", "--seed", "1", "--frames", "6000"]);
    let s = String::from_utf8(out.stdout).unwrap();
    let score: u32 = s.split("score ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    assert!(score >= 990, "a full wave is worth 990 points; got {s}");
}

#[test]
fn bad_arguments_exit_with_usage() {
    let out = starfall(&["--frames"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--frames needs a value"));
    let out = starfall(&["--help"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("CONTROLS"));
}
