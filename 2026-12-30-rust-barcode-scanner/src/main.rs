use barcode::geometry::Point;
use barcode::image::Gray;
use barcode::{encode, png, qr, scan};
use std::io::Write;
use std::process::ExitCode;

const HELP: &str = "\
Finds and reads barcodes in pictures: QR, EAN-13, UPC-A, EAN-8 and Code 128.

  barcode scan [--raw] [--mark OUT.png] PICTURE...
  barcode make TEXT OUT.png [--level L|M|Q|H] [--scale PIXELS]

scan   opens PNG, baseline JPEG, PGM and PPM; - reads standard input
       --raw   only the content of the codes, byte for byte
       --mark  also save the picture with every code outlined (one picture only)
make   writes a QR code; higher levels survive more damage (default M)

Exit code: 0 something found, 1 nothing found, 2 something went wrong.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let result = match args.first().map(String::as_str) {
        Some("scan") => scan_files(&args[1..]),
        Some("make") => make(&args[1..]).map(|_| true),
        Some("help" | "--help" | "-h") => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        _ => Err(HELP.to_string()),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}

/// Splits off options that take a value, and flags. The rest are plain arguments; so is all after `--`.
fn options(args: &[String], names: &[&str], flags: &[&str]) -> Result<(Vec<Option<String>>, Vec<bool>, Vec<String>), String> {
    let (mut values, mut set, mut rest) = (vec![None; names.len()], vec![false; flags.len()], vec![]);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--" {
            rest.extend(it.by_ref().cloned());
        } else if let Some(i) = names.iter().position(|n| n == a) {
            values[i] = Some(it.next().ok_or(format!("{a} needs a value"))?.clone());
        } else if let Some(i) = flags.iter().position(|n| n == a) {
            set[i] = true;
        } else if a.starts_with("--") {
            return Err(format!("unknown option {a} (put -- before a text that starts with --)"));
        } else {
            rest.push(a.clone());
        }
    }
    Ok((values, set, rest))
}

fn scan_files(args: &[String]) -> Result<bool, String> {
    let (values, flags, files) = options(args, &["--mark"], &["--raw"])?;
    if files.is_empty() {
        return Err("which picture?".into());
    }
    if values[0].is_some() && files.len() > 1 {
        return Err("--mark works with one picture only".into());
    }
    let (mut found, mut failed) = (false, false);
    let mut out = std::io::stdout().lock();
    for file in &files {
        let codes = match open(file) {
            Ok(picture) => {
                let codes = scan::scan(&picture);
                if let Some(target) = &values[0] {
                    let bytes = png::write(picture.width, picture.height, &marked(&picture, &codes));
                    std::fs::write(target, bytes).map_err(|e| format!("{target}: {e}"))?;
                }
                codes
            }
            Err(e) => {
                eprintln!("{file}: {e}");
                failed = true;
                continue;
            }
        };
        found |= !codes.is_empty();
        for c in &codes {
            let result = if flags[0] {
                out.write_all(&c.bytes).and_then(|_| out.write_all(b"\n"))
            } else {
                let name = if files.len() > 1 { format!("{}: ", printable(file)) } else { String::new() };
                let notes: String = c.notes.iter().map(|n| format!("; {n}")).collect();
                writeln!(out, "{name}{}: {}\n    {}{notes}", c.kind, printable(&c.text), c.detail)
            };
            if result.is_err() {
                return Ok(found); // nobody is reading any more, as with "| head"
            }
        }
        if codes.is_empty() {
            eprintln!("{file}: no code found");
        }
    }
    if failed {
        return Err("not every picture could be read".into());
    }
    Ok(found)
}

fn open(file: &str) -> Result<Gray, String> {
    let bytes = if file == "-" {
        let mut all = vec![];
        std::io::Read::read_to_end(&mut std::io::stdin().lock(), &mut all).map(|_| all)
    } else {
        std::fs::read(file)
    };
    Gray::read(&bytes.map_err(|e| e.to_string())?)
}

/// Anybody can print a barcode, so its text must not be able to steer the terminal or to disguise itself:
/// control characters and the marks that reverse the writing direction are spelled out.
fn printable(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let hidden = matches!(c, '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}');
        if c.is_control() || hidden || c == '\\' {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

fn marked(picture: &Gray, codes: &[scan::Code]) -> Vec<u8> {
    let mut rgb: Vec<u8> = picture.pixels.iter().flat_map(|&p| [p; 3]).collect();
    let thick = (picture.width.max(picture.height) as f64 / 300.0).max(1.0);
    let mut line = |a: Point, b: Point| {
        let steps = b.minus(a).length().ceil() as usize * 2 + 1;
        for i in 0..=steps {
            let p = a.plus(b.minus(a), i as f64 / steps as f64);
            let from = |v: f64, max: usize| (v - thick).clamp(0.0, max as f64) as usize;
            let to = |v: f64, max: usize| (v + thick).clamp(0.0, max as f64) as usize;
            for y in from(p.y, picture.height)..to(p.y, picture.height) {
                for x in from(p.x, picture.width)..to(p.x, picture.width) {
                    rgb[(y * picture.width + x) * 3..][..3].copy_from_slice(&[230, 30, 30]);
                }
            }
        }
    };
    for c in codes {
        for i in 0..4 {
            line(c.corners[i], c.corners[(i + 1) % 4]);
        }
    }
    rgb
}

fn make(args: &[String]) -> Result<(), String> {
    let (values, _, rest) = options(args, &["--level", "--scale"], &[])?;
    let [text, target] = &rest[..] else {
        return Err("make needs a text and a file to write".into());
    };
    let level = match values[0].as_deref() {
        Some("L") => qr::Level::L,
        None | Some("M") => qr::Level::M,
        Some("Q") => qr::Level::Q,
        Some("H") => qr::Level::H,
        _ => return Err("--level must be L, M, Q or H".into()),
    };
    let scale = values[1].as_deref().unwrap_or("8").parse().unwrap_or(0);
    if !(1..=50).contains(&scale) {
        return Err("--scale must be a number from 1 to 50".into());
    }
    let grid = encode::make(text.as_bytes(), level).ok_or("the text is too long for a QR code")?;
    let (width, rgb) = encode::draw(&grid, scale);
    std::fs::write(target, png::write(width, width, &rgb)).map_err(|e| format!("{target}: {e}"))
}
