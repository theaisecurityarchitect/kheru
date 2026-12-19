//! About how much room a formula takes. PowerPoint draws it, so this is an
//! estimate, good enough to choose a size and to place what stands around.

use super::{Class, Limits, Math, items};

/// How large exponents and indices are.
const SMALL: f64 = 0.72;
/// How high the middle of a sign such as a plus lies.
const AXIS: f64 = 0.28;

/// A part with its width, and how far it reaches above and below the line,
/// all as multiples of the font size.
#[derive(Debug, Clone, Copy, Default)]
struct Room {
    w: f64,
    up: f64,
    down: f64,
}

const LETTER: Room = Room {
    w: 0.56,
    up: 0.75,
    down: 0.22,
};

impl Room {
    fn high(self) -> f64 {
        self.up + self.down
    }

    fn times(self, f: f64) -> Self {
        Self {
            w: self.w * f,
            up: self.up * f,
            down: self.down * f,
        }
    }

    fn beside(self, other: Self) -> Self {
        Self {
            w: self.w + other.w,
            up: self.up.max(other.up),
            down: self.down.max(other.down),
        }
    }

    /// Something this high, around the axis.
    fn centered(w: f64, high: f64) -> Self {
        Self {
            w,
            up: high / 2.0 + AXIS,
            down: (high / 2.0 - AXIS).max(0.0),
        }
    }
}

/// The reach of a formula above and below its line, and the width of the
/// pieces between which it may go on in the next line.
pub fn measure(body: &Math, display: bool) -> ((f64, f64), Vec<f64>) {
    let mut whole = Room::default();
    let mut pieces = Vec::new();
    let mut open = 0.0;
    let mut depth = 0usize;
    for m in items(body) {
        let room = of(m, display);
        whole = whole.beside(room);
        open += room.w;
        match super::class_of_part(m) {
            Class::Opening => depth += 1,
            Class::Closing => depth = depth.saturating_sub(1),
            Class::Binary | Class::Relation if depth == 0 => {
                pieces.push(std::mem::take(&mut open));
            }
            _ => {}
        }
    }
    if open > 0.0 || pieces.is_empty() {
        pieces.push(open);
    }
    let whole = whole.beside(Room { w: 0.0, ..LETTER });
    ((whole.up, whole.down), pieces)
}

fn text(s: &str, bold: bool) -> f64 {
    s.chars()
        .map(|c| crate::text::char_width("cambria", bold, c))
        .sum()
}

/// Something with small parts above and below it.
fn stacked(base: Room, above: Option<&Math>, below: Option<&Math>) -> Room {
    let mut out = base;
    if let Some(m) = above {
        let r = of(m, false).times(SMALL);
        out.up += r.high() + 0.08;
        out.w = out.w.max(r.w);
    }
    if let Some(m) = below {
        let r = of(m, false).times(SMALL);
        out.down += r.high() + 0.08;
        out.w = out.w.max(r.w);
    }
    out
}

fn of(m: &Math, display: bool) -> Room {
    match m {
        Math::Row(parts) => parts
            .iter()
            .fold(Room::default(), |r, p| r.beside(of(p, display))),
        Math::Group(b) | Math::Color(b, _) | Math::Class(b, ..) => of(b, display),
        Math::Size(b, size) => of(b, *size == super::Size::Display),
        Math::Symbol(c, class, v, _) => match class {
            Class::Large if display => Room {
                w: 1.1,
                up: 1.1,
                down: 0.55,
            },
            Class::Large => Room {
                w: 0.8,
                up: 0.85,
                down: 0.3,
            },
            Class::Binary => Room { w: 1.1, ..LETTER },
            Class::Relation => Room { w: 1.3, ..LETTER },
            Class::Punctuation => Room { w: 0.45, ..LETTER },
            Class::Opening | Class::Closing | Class::Fence => Room { w: 0.38, ..LETTER },
            Class::Normal => Room {
                w: text(c.encode_utf8(&mut [0; 4]), v.bold).max(0.3),
                ..LETTER
            },
        },
        Math::Text(s, style) => Room {
            w: text(s, style.bold) * 1.08,
            ..LETTER
        },
        Math::Operator(s, ..) => Room {
            w: text(s, false) + 0.2,
            ..LETTER
        },
        Math::Space(w, points) => Room {
            // Points are reckoned with text of 20 points.
            w: if *points { w / 20.0 } else { *w }.max(0.0),
            ..Room::default()
        },
        Math::Sized(_, h, _) => Room::centered(0.5, *h),
        Math::Fraction {
            above,
            below,
            brackets,
            ..
        } => {
            let f = if display { 1.0 } else { SMALL };
            let (a, b) = (of(above, false).times(f), of(below, false).times(f));
            Room {
                w: a.w.max(b.w) + 0.15 + if *brackets { 0.8 } else { 0.0 },
                up: AXIS + 0.12 + a.high(),
                down: (b.high() + 0.12 - AXIS).max(0.0),
            }
        }
        Math::Root { body, index } => {
            let b = of(body, display);
            let index = index.as_ref().map_or(0.0, |i| of(i, false).w * 0.5);
            Room {
                w: b.w + 0.75 + (index - 0.3).max(0.0),
                up: b.up + 0.15,
                down: b.down,
            }
        }
        Math::Scripts { base, below, above } => {
            let b = of(base, display);
            if takes_limits(base, display) {
                return stacked(b, above.as_deref(), below.as_deref());
            }
            let mut out = b;
            if let Some(m) = above {
                let r = of(m, false).times(SMALL);
                out.w = out.w.max(b.w + r.w);
                out.up = out.up.max((b.up - 0.35).max(0.35) + r.high());
            }
            if let Some(m) = below {
                let r = of(m, false).times(SMALL);
                out.w = out.w.max(b.w + r.w);
                out.down = out.down.max(b.down.max(0.1) - 0.15 + r.high() * 0.75);
            }
            out
        }
        Math::Accent {
            base, below, brace, ..
        } => {
            let mut b = of(base, display);
            let more = if *brace { 0.4 } else { 0.2 };
            if *below {
                b.down += more;
            } else {
                b.up += more;
            }
            b
        }
        Math::Line(base, over) => {
            let mut b = of(base, display);
            if *over {
                b.up += 0.15;
            } else {
                b.down += 0.15;
            }
            b
        }
        Math::Fenced { parts, .. } => {
            let inner = parts
                .iter()
                .fold(Room::default(), |r, p| r.beside(of(p, display)));
            Room {
                w: inner.w + 0.4 * (parts.len() as f64 + 1.0),
                ..inner
            }
        }
        Math::Arrow { above, below, .. } => {
            let mut r = stacked(Room::centered(1.4, 0.4), Some(above), below.as_deref());
            r.w += 0.8;
            r
        }
        Math::Stack {
            base, above, below, ..
        } => stacked(of(base, display), above.as_deref(), below.as_deref()),
        Math::Table(t) => {
            let columns = t.rows.iter().map(Vec::len).max().unwrap_or(0);
            let mut widths = vec![0.0f64; columns];
            let mut high = 0.0;
            for row in &t.rows {
                let mut line = LETTER;
                for (cell, w) in row.iter().zip(&mut widths) {
                    let r = of(cell, t.lines && display);
                    *w = w.max(r.w);
                    line = line.beside(r);
                }
                high += line.high() + 0.25;
            }
            let gaps = if t.lines {
                // Every second gap parts two formulas.
                (columns.saturating_sub(1) / 2) as f64
            } else {
                columns.saturating_sub(1) as f64
            };
            let brackets = t.open.iter().chain(&t.close).count() as f64 * 0.5;
            Room::centered(widths.iter().sum::<f64>() + gaps + brackets, high)
        }
        Math::Cancel(b, ..) => of(b, display),
        Math::Boxed(b) => {
            let b = of(b, display);
            Room {
                w: b.w + 0.3,
                up: b.up + 0.15,
                down: b.down + 0.15,
            }
        }
        Math::Phantom(b, wide, high) => {
            let b = of(b, display);
            Room {
                w: if *wide { b.w } else { 0.0 },
                up: if *high { b.up } else { 0.0 },
                down: if *high { b.down } else { 0.0 },
            }
        }
        Math::Smash(b, top, bottom) => {
            let b = of(b, display);
            Room {
                w: b.w,
                up: if *top { 0.0 } else { b.up },
                down: if *bottom { 0.0 } else { b.down },
            }
        }
    }
}

/// Whether what belongs to a part stands above and below it.
pub(super) fn takes_limits(m: &Math, display: bool) -> bool {
    match m {
        Math::Symbol(_, _, _, l) | Math::Operator(_, l, _) | Math::Class(_, _, l) => match l {
            Limits::Never => false,
            Limits::Display => display,
            Limits::Always => true,
        },
        // A brace carries its label.
        Math::Accent { brace, .. } => *brace,
        Math::Group(b) => match b.as_ref() {
            Math::Accent { .. } => takes_limits(b, display),
            _ => false,
        },
        _ => false,
    }
}
