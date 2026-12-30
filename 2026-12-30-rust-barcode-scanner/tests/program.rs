//! The program itself, run as a user would.

use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_barcode")).args(args).output().unwrap()
}

fn picture(name: &str) -> String {
    format!("{}/tests/pictures/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn temp(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("barcode-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name).to_str().unwrap().to_string()
}

#[test]
fn makes_and_scans() {
    let file = temp("made.png");
    let text = "Grüße aus Köln ☂";
    assert!(run(&["make", text, &file, "--level", "H", "--scale", "3"]).status.success());
    let out = run(&["scan", &file]);
    assert_eq!(out.status.code(), Some(0));
    let shown = String::from_utf8(out.stdout).unwrap();
    assert!(shown.starts_with(&format!("QR: {text}\n    version 3-H, ")), "{shown}");
    assert_eq!(run(&["scan", "--raw", &file]).stdout, format!("{text}\n").as_bytes());
}

#[test]
fn a_code_cannot_steer_the_terminal() {
    let file = temp("evil.png");
    assert!(run(&["make", "a\x1b[2Jb\nQR: fake \u{202E}moc", &file]).status.success());
    let shown = String::from_utf8(run(&["scan", &file]).stdout).unwrap();
    assert!(shown.starts_with("QR: a\\u{1b}[2Jb\\nQR: fake \\u{202e}moc\n"), "{shown}");
    assert_eq!(shown.lines().count(), 2);
}

#[test]
fn exit_codes_and_errors() {
    let (blank, missing) = (temp("blank.pgm"), temp("missing.png"));
    std::fs::write(&blank, b"P5 2 1 255\n\xff\xff").unwrap();
    assert_eq!(run(&["scan", &blank]).status.code(), Some(1));
    // One bad file doesn't stop the others, but it isn't hidden either.
    let out = run(&["scan", &missing, &picture("ean8.png")]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8(out.stdout).unwrap().contains("ean8.png: EAN-8: 73513537"));
    for args in [&["scan"][..], &["scan", "--bogus", "x"], &["make", "x"], &["make", "x", "y", "--scale", "0"], &[]] {
        assert_eq!(run(args).status.code(), Some(2), "{args:?}");
    }
    let long = "x".repeat(3000);
    let out = run(&["make", &long, &temp("long.png")]);
    assert!(String::from_utf8(out.stderr).unwrap().contains("too long"));
}

#[test]
fn the_marked_picture_shows_the_outline() {
    let file = temp("marked.png");
    assert!(run(&["scan", "--mark", &file, &picture("qr-tilted.png")]).status.success());
    let before = barcode::image::Gray::read(&std::fs::read(picture("qr-tilted.png")).unwrap()).unwrap();
    let after = barcode::image::Gray::read(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!((before.width, before.height), (after.width, after.height));
    let changed = before.pixels.iter().zip(&after.pixels).filter(|(a, b)| a != b).count();
    assert!((200..5000).contains(&changed), "{changed} pixels");
}
