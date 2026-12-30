//! Looks at a picture in several ways and collects what turns up.

use crate::finder;
use crate::geometry::{inside, pt, Point};
use crate::image::Gray;
use crate::linear::{self, Kind};
use crate::view::{Threshold, View};

#[derive(Clone, Debug)]
pub struct Code {
    pub kind: &'static str,
    pub text: String,
    /// Exactly what the code holds, before any reading as text.
    pub bytes: Vec<u8>,
    pub corners: [Point; 4],
    pub detail: String,
    pub notes: Vec<String>,
}

/// Codes from top to bottom.
pub fn scan(picture: &Gray) -> Vec<Code> {
    let mut out: Vec<Code> = vec![];
    let large = picture.width.max(picture.height);
    // Photos have more pixels than a code needs, and averaging them away removes noise as well. The
    // full picture comes second, for small codes.
    let shrink = large.div_ceil(1200);
    let mut sizes = vec![shrink];
    if shrink > 1 {
        sizes.push(1);
    }
    for n in sizes {
        let small;
        let gray = if n == 1 {
            picture
        } else if picture.width / n == 0 || picture.height / n == 0 {
            continue;
        } else {
            small = picture.shrunk(n);
            &small
        };
        look(gray, n, false, &mut out);
        look(&gray.inverted(), n, true, &mut out);
    }
    out.sort_by(|a, b| (a.corners[0].y + a.corners[2].y).total_cmp(&(b.corners[0].y + b.corners[2].y)));
    out
}

fn look(gray: &Gray, scale: usize, inverted: bool, out: &mut Vec<Code>) {
    let large = gray.width.max(gray.height);
    for (reach, kind) in [(large / 8, Threshold::Sauvola), (large / 30, Threshold::Mean)] {
        let view = View::new(gray, reach.max(10), kind);
        for f in finder::find_codes(&view) {
            let m = f.message;
            let mut notes = m.notes;
            if inverted {
                notes.push("light on dark".into());
            }
            add(out, scale, Code {
                kind: "QR",
                text: m.text,
                bytes: m.bytes,
                corners: f.corners,
                detail: format!("version {}-{:?}, repaired {} of at most {} bytes", m.version, m.level, m.repaired, m.repairable),
                notes,
            });
        }
        if !inverted {
            for f in linear::find(&view) {
                add(out, scale, Code {
                    kind: match f.kind {
                        Kind::Ean13 => "EAN-13",
                        Kind::UpcA => "UPC-A",
                        Kind::Ean8 => "EAN-8",
                        Kind::Code128 => "Code 128",
                    },
                    bytes: f.text.chars().map(|c| c as u8).collect(),
                    text: f.text,
                    corners: f.corners,
                    detail: format!("{} lines agree", f.lines),
                    notes: vec![],
                });
            }
        }
    }
}

/// Adds a code unless an earlier look has already found it. The same text elsewhere is another code.
fn add(out: &mut Vec<Code>, scale: usize, mut code: Code) {
    code.corners = code.corners.map(|c| pt(c.x * scale as f64, c.y * scale as f64));
    let middle = |c: &Code| {
        let [a, b, p, q] = c.corners;
        a.plus(b, 1.0).plus(p, 1.0).plus(q, 1.0)
    };
    let quarter = |p: Point| pt(p.x / 4.0, p.y / 4.0);
    let known = out.iter().any(|o| {
        let near = quarter(middle(o)).minus(quarter(middle(&code))).length()
            < o.corners[1].minus(o.corners[0]).length() / 2.0;
        o.kind == code.kind && o.bytes == code.bytes && (near || inside(&o.corners, quarter(middle(&code))))
    });
    if !known {
        out.push(code);
    }
}
