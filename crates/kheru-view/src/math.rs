//! Formulas: lays the boxes of Office's notation for mathematics into each
//! other. Letters come from the one font there is, so a formula looks
//! plainer than in PowerPoint but has the same parts in the same places.

use std::rc::Rc;

use iteru::font::Fonts;
use kheru_ooxml::Element;
use kheru_ooxml::xml::Node;

use crate::canvas::{Matrix, Outline, Rgba, Step};
use crate::text::{self, Span};

/// The most signs and the deepest nesting of one formula.
const MAX_SIGNS: usize = 5000;
/// The most cells of a line.
const MAX_CELLS: usize = 100;
const MAX_DEPTH: usize = 40;

/// The height above the baseline at which fractions and operators stand.
const AXIS: f64 = 0.28;

/// Something laid out: its size and what is drawn, from its baseline on.
#[derive(Debug, Clone, Default)]
pub struct Formula {
    pub width: f64,
    pub ascent: f64,
    pub descent: f64,
    pub marks: Vec<(Outline, Rgba)>,
    /// Whether a sign was missing in the font.
    pub missing: bool,
}

impl Formula {
    fn space(width: f64) -> Self {
        Self {
            width,
            ..Self::default()
        }
    }

    /// Puts another one into this, at a place.
    fn put(&mut self, other: Self, x: f64, y: f64) {
        self.width = self.width.max(x + other.width);
        self.ascent = self.ascent.max(other.ascent - y);
        self.descent = self.descent.max(other.descent + y);
        self.missing |= other.missing;
        let m = Matrix::shift(x, y);
        self.marks
            .extend(other.marks.into_iter().map(|(o, c)| (o.moved(&m), c)));
    }

    /// Puts another one behind this.
    fn add(&mut self, other: Self) {
        self.put(other, self.width, 0.0);
    }
}

/// How signs look where they are read.
#[derive(Clone)]
struct Style {
    span: Span,
    /// Fractions and sums take as much room as they like.
    display: bool,
    /// Raised or lowered signs stand close together.
    script: bool,
}

impl Style {
    fn scaled(&self, by: f64) -> Self {
        let mut s = self.clone();
        s.span.size = (s.span.size * by).max(1.0);
        s
    }

    fn scripted(&self) -> Self {
        let mut s = self.scaled(if self.script { 0.82 } else { 0.7 });
        s.display = false;
        s.script = true;
        s
    }
}

/// A sign the font lacks, made of another one: turned by half or by a
/// quarter, or mirrored. Each is a map of places around its middle.
fn made_of(c: char) -> Option<(char, [f64; 4])> {
    const HALF: [f64; 4] = [-1.0, 0.0, 0.0, -1.0];
    const MIRROR: [f64; 4] = [-1.0, 0.0, 0.0, 1.0];
    const LEFT: [f64; 4] = [0.0, -0.8, 0.8, 0.0];
    const RIGHT: [f64; 4] = [0.0, 0.8, -0.8, 0.0];
    const SAME: [f64; 4] = [1.0, 0.0, 0.0, 1.0];
    Some(match c {
        '∇' => ('∆', HALF),
        '∀' => ('A', HALF),
        '∃' => ('E', MIRROR),
        '∪' => ('∩', HALF),
        '⊂' => ('∩', LEFT),
        '⊃' => ('∩', RIGHT),
        '∈' => ('є', SAME),
        '∋' => ('є', MIRROR),
        '∧' => ('v', HALF),
        '∨' => ('v', SAME),
        '∅' | '⌀' => ('Ø', SAME),
        '∼' => ('~', SAME),
        '⊥' => ('T', HALF),
        '∘' => ('°', SAME),
        '∝' => ('α', SAME),
        '≪' => ('«', SAME),
        '≫' => ('»', SAME),
        '∥' => ('‖', SAME),
        'ℓ' => ('l', SAME),
        '⋯' => ('…', SAME),
        _ => return None,
    })
}

/// Double arrows, which few fonts have.
fn arrow(c: char, size: f64) -> Option<Outline> {
    let (left, right) = match c {
        '⇒' | '⟹' => (false, true),
        '⇐' | '⟸' => (true, false),
        '⇔' | '⟺' => (true, true),
        _ => return None,
    };
    let (w, t, y) = (size * 0.8, size * 0.05, -size * AXIS);
    let (h, b) = (size * 0.2, size * 0.09);
    let from = if left { b } else { 0.0 };
    let to = if right { w - b } else { w };
    let mut o = Outline::rect(from, y - b - t / 2.0, to - from, t);
    o.0.extend(Outline::rect(from, y + b - t / 2.0, to - from, t).0);
    let mut head = |tip: f64, d: f64| {
        o.figure(&[
            (tip + d * h, y - h),
            (tip, y),
            (tip + d * h, y + h),
            (tip + d * (h + t), y + h - t),
            (tip + d * t * 1.8, y),
            (tip + d * (h + t), y - h + t),
        ]);
    };
    if right {
        head(w, -1.0);
    }
    if left {
        head(0.0, 1.0);
    }
    Some(o)
}

/// The room before a run that begins with a sign between two things.
fn before(el: &Element, before: &Formula, style: &Style) -> Formula {
    let first = part(el, "t").and_then(|t| t.text().chars().next());
    let room = match first {
        Some(c) if el.local() == "r" && before.width > 0.0 && !style.script => air(plain(c).0),
        _ => 0.0,
    };
    Formula::space(style.span.size * room)
}

struct Reader<'f> {
    /// Changes a style by the properties of a run.
    run: &'f dyn Fn(&Element, &Span) -> Span,
    left: usize,
}

/// Lays out a formula. `run` says what the properties of a run make of a
/// style.
pub fn lay(
    el: &Element,
    span: &Span,
    display: bool,
    run: &dyn Fn(&Element, &Span) -> Span,
) -> Rc<Formula> {
    let mut span = span.clone();
    (span.underline, span.strike, span.highlight) = (false, false, None);
    (span.raise, span.tracking) = (0.0, 0.0);
    let style = Style {
        span,
        display,
        script: false,
    };
    let mut reader = Reader {
        run,
        left: MAX_SIGNS,
    };
    Rc::new(reader.row(el, &style, 0))
}

fn part<'e>(el: &'e Element, name: &str) -> Option<&'e Element> {
    el.elements().find(|e| e.local() == name)
}

fn value<'e>(props: Option<&'e Element>, name: &str) -> Option<&'e str> {
    let e = part(props?, name)?;
    e.attrs
        .iter()
        .find(|a| a.name.rsplit(':').next() == Some("val"))
        .map(|a| a.value.as_str())
}

fn on(props: Option<&Element>, name: &str) -> bool {
    props.and_then(|p| part(p, name)).is_some()
        && !matches!(value(props, name), Some("0" | "false" | "off"))
}

/// A letter of the mathematical alphabets as a plain one, whether it is
/// bold and whether it is slanted.
fn plain(c: char) -> (char, bool, bool) {
    let cp = u32::from(c);
    let letter = |n: u32| {
        let base = if n < 26 {
            u32::from('A') + n
        } else {
            u32::from('a') + n - 26
        };
        char::from_u32(base).unwrap_or(c)
    };
    match cp {
        0x1D400..=0x1D6A3 => {
            let (kind, n) = ((cp - 0x1D400) / 52, (cp - 0x1D400) % 52);
            let bold = matches!(kind, 0 | 2 | 4 | 6 | 7 | 9 | 11);
            let slanted = matches!(kind, 1..=4 | 10 | 11);
            (letter(n), bold, slanted)
        }
        0x1D6A4 => ('ı', false, true),
        0x1D6A5 => ('j', false, true),
        0x1D6A8..=0x1D7C9 => {
            let (kind, n) = ((cp - 0x1D6A8) / 58, (cp - 0x1D6A8) % 58);
            let c = match n {
                0..=16 => char::from_u32(0x391 + n),
                17 => Some('Θ'),
                18..=24 => char::from_u32(0x3A3 + n - 18),
                25 => Some('∇'),
                26..=50 => char::from_u32(0x3B1 + n - 26),
                51 => Some('∂'),
                52 => Some('ε'),
                53 => Some('θ'),
                54 => Some('κ'),
                55 => Some('φ'),
                56 => Some('ρ'),
                _ => Some('π'),
            };
            (
                c.unwrap_or('?'),
                matches!(kind, 0 | 2 | 3 | 4),
                matches!(kind, 1 | 2 | 4),
            )
        }
        0x1D7CE..=0x1D7FF => {
            let (kind, n) = ((cp - 0x1D7CE) / 10, (cp - 0x1D7CE) % 10);
            (
                char::from_u32(u32::from('0') + n).unwrap_or(c),
                matches!(kind, 0 | 1 | 3),
                false,
            )
        }
        0x210E => ('h', false, true),
        0x2102 => ('C', true, false),
        0x2115 => ('N', true, false),
        0x2119 => ('P', true, false),
        0x211A => ('Q', true, false),
        0x211D => ('R', true, false),
        0x2124 => ('Z', true, false),
        0x2212 => ('−', false, false),
        0x2223 => ('|', false, false),
        0x27E8 | 0x2329 => ('‹', false, false),
        0x27E9 | 0x232A => ('›', false, false),
        0x22C5 => ('·', false, false),
        0x2217 => ('*', false, false),
        _ => (c, false, false),
    }
}

/// How much room a sign has on both sides, in em.
fn air(c: char) -> f64 {
    match c {
        '=' | '<' | '>' | '≤' | '≥' | '≠' | '≈' | '≡' | '∼' | '≅' | '∝' | '∈' | '∉' | '⊂' | '⊆'
        | '⊃' | '⊇' | '→' | '←' | '↔' | '⇒' | '⇐' | '⇔' | '↦' | '≪' | '≫' => {
            0.28
        }
        '+' | '−' | '±' | '∓' | '×' | '÷' | '·' | '∪' | '∩' | '∧' | '∨' | '⊕' | '⊗' | '∘' => {
            0.22
        }
        _ => 0.0,
    }
}

/// The extent of an outline: left, top, right, bottom.
fn extent(o: &Outline) -> Option<(f64, f64, f64, f64)> {
    let mut b: Option<(f64, f64, f64, f64)> = None;
    for s in &o.0 {
        let (x, y) = match *s {
            Step::Move(x, y) | Step::Line(x, y) | Step::Quad(.., x, y) | Step::Cubic(.., x, y) => {
                (x, y)
            }
            Step::Close => continue,
        };
        let (l, t, r, d) = b.unwrap_or((x, y, x, y));
        b = Some((l.min(x), t.min(y), r.max(x), d.max(y)));
    }
    b
}

impl Reader<'_> {
    /// One sign or word in a style.
    fn word(&mut self, text: &str, span: &Span) -> Formula {
        self.left = self.left.saturating_sub(text.chars().count());
        // Signs the font has not got.
        let mut signs = text.chars();
        if let (Some(c), None) = (signs.next(), signs.next())
            && !Fonts::get().has(c)
        {
            let mut plain = Formula {
                ascent: span.size * 0.74,
                descent: span.size * 0.21,
                ..Formula::default()
            };
            if let Some(o) = arrow(c, span.size) {
                plain.width = span.size * 0.8;
                plain.marks = vec![(o, span.color)];
                return plain;
            }
            if let Some((other, [a, b, c, d])) = made_of(c) {
                let other = other.to_string();
                let (o, whole) = text::outline(span, &other, 0.0, 0.0, 0.0);
                if let Some((l, t, r, e)) = extent(&o).filter(|_| whole) {
                    let (x, y) = ((l + r) / 2.0, (t + e) / 2.0);
                    let turn = Matrix([a, b, c, d, x - a * x - c * y, y - b * x - d * y]);
                    plain.width = text::width(span, &other);
                    plain.marks = vec![(o.moved(&turn), span.color)];
                    return plain;
                }
            }
        }
        let (outline, whole) = text::outline(span, text, 0.0, 0.0, 0.0);
        Formula {
            width: text::width(span, text) + if span.italic { span.size * 0.04 } else { 0.0 },
            ascent: span.size * 0.74,
            descent: span.size * 0.21,
            marks: vec![(outline, span.color)],
            missing: !whole,
        }
    }

    /// What stands in an element, side by side.
    fn row(&mut self, el: &Element, style: &Style, depth: usize) -> Formula {
        let mut out = Formula::default();
        for e in el.elements() {
            out.add(before(e, &out, style));
            let next = self.one(e, style, depth, out.width == 0.0);
            if next.width > 0.0 || !next.marks.is_empty() {
                out.add(next);
            }
        }
        if out.ascent == 0.0 {
            out.ascent = style.span.size * 0.74;
            out.descent = style.span.size * 0.21;
        }
        out
    }

    fn inner(&mut self, el: &Element, name: &str, style: &Style, depth: usize) -> Formula {
        part(el, name).map_or_else(Formula::default, |e| self.row(e, style, depth + 1))
    }

    fn one(&mut self, el: &Element, style: &Style, depth: usize, lone: bool) -> Formula {
        if depth > MAX_DEPTH || self.left == 0 {
            return Formula::default();
        }
        let size = style.span.size;
        let color = style.span.color;
        match el.local() {
            "r" => self.signs(el, style, lone),
            "oMath" | "e" => self.row(el, style, depth + 1),
            "f" => self.fraction(el, style, depth),
            "sSup" | "sSub" | "sSubSup" | "sPre" => {
                let script = style.scripted();
                let base = self.inner(el, "e", style, depth);
                let has = |n: &str| el.local() != n;
                let sup = has("sSub").then(|| self.inner(el, "sup", &script, depth));
                let sub = has("sSup").then(|| self.inner(el, "sub", &script, depth));
                scripts(base, sup, sub, size, el.local() == "sPre")
            }
            "rad" => {
                let inner = self.inner(el, "e", style, depth);
                let deg = (!on(part(el, "radPr"), "degHide"))
                    .then(|| self.inner(el, "deg", &style.scripted(), depth))
                    .filter(|d| d.width > 0.0);
                root(inner, deg, size, color)
            }
            "nary" => self.sum(el, style, depth),
            "d" => self.fenced(el, style, depth),
            "acc" | "bar" | "groupChr" => {
                let props = part(el, &format!("{}Pr", el.local()));
                let mut inner = self.inner(el, "e", style, depth);
                let below = value(props, "pos") == Some("bot")
                    || el.local() == "groupChr" && value(props, "pos").is_none();
                let sign = value(props, "chr").and_then(|c| c.chars().next());
                let sign = match el.local() {
                    "bar" => '\u{305}',
                    "acc" => sign.unwrap_or('\u{302}'),
                    _ => sign.unwrap_or('⏟'),
                };
                let mark = over(sign, inner.width, size);
                let gap = size * 0.08;
                let (top, bottom) = mark
                    .as_ref()
                    .and_then(extent)
                    .map_or((0.0, 0.0), |e| (e.1, e.3));
                if let Some(o) = mark {
                    let y = if below {
                        inner.descent + gap - top
                    } else {
                        // Small letters have their mark close above them.
                        let high = inner
                            .marks
                            .iter()
                            .filter_map(|m| extent(&m.0))
                            .map(|e| -e.1)
                            .fold(0.0, f64::max);
                        -(high + gap) - bottom
                    };
                    inner.marks.push((o.moved(&Matrix::shift(0.0, y)), color));
                    inner.ascent = inner.ascent.max(-(y + top));
                    inner.descent = inner.descent.max(y + bottom);
                }
                inner
            }
            "limLow" | "limUpp" => {
                let base = self.inner(el, "e", style, depth);
                let lim = self.inner(el, "lim", &style.scripted(), depth);
                let gap = size * 0.1;
                let wide = base.width.max(lim.width);
                let (bx, lx) = ((wide - base.width) / 2.0, (wide - lim.width) / 2.0);
                let y = if el.local() == "limLow" {
                    base.descent + gap + lim.ascent
                } else {
                    -(base.ascent + gap + lim.descent)
                };
                let mut out = Formula::default();
                out.put(base, bx, 0.0);
                out.put(lim, lx, y);
                out
            }
            "func" => {
                let mut name = self.inner(el, "fName", style, depth);
                let arg = self.inner(el, "e", style, depth);
                name.width += size * 0.16;
                name.add(arg);
                name
            }
            "m" => self.matrix(el, style, depth),
            "eqArr" => self.lines(el, style, depth),
            "borderBox" => {
                let inner = self.inner(el, "e", style, depth);
                let pad = size * 0.15;
                let (w, a, d) = (
                    inner.width + 2.0 * pad,
                    inner.ascent + pad,
                    inner.descent + pad,
                );
                let t = (size * 0.045).max(0.5);
                let mut o = Outline::rect(0.0, -a, w, a + d);
                o.figure(&[(t, t - a), (t, d - t), (w - t, d - t), (w - t, t - a)]);
                let mut out = Formula {
                    width: w,
                    ascent: a,
                    descent: d,
                    marks: vec![(o, color)],
                    missing: false,
                };
                out.put(inner, pad, 0.0);
                out
            }
            "phant" => {
                let mut inner = self.inner(el, "e", style, depth);
                let props = part(el, "phantPr");
                if value(props, "show") == Some("0") || value(props, "show").is_none() {
                    inner.marks.clear();
                }
                if on(props, "zeroWid") {
                    inner.width = 0.0;
                }
                if on(props, "zeroAsc") {
                    inner.ascent = 0.0;
                }
                if on(props, "zeroDesc") {
                    inner.descent = 0.0;
                }
                inner
            }
            "box" => self.inner(el, "e", style, depth),
            _ => Formula::default(),
        }
    }

    /// The signs of a run, operators with room around them. `lone` says
    /// that nothing is before them.
    fn signs(&mut self, el: &Element, style: &Style, lone: bool) -> Formula {
        let props = part(el, "rPr");
        let own = el
            .elements()
            .find(|e| e.local() == "rPr" && e.ns.contains("drawingml"));
        let props = props.filter(|p| !p.ns.contains("drawingml"));
        let mut span = own.map_or_else(|| style.span.clone(), |o| (self.run)(o, &style.span));
        // The size comes from the place in the formula.
        span.size = style.span.size;
        let text = part(el, "t").map(Element::text).unwrap_or_default();
        let mut out = Formula::default();
        if on(props, "nor") {
            (span.italic, span.bold) = (false, style.span.bold);
            let text: String = text.chars().filter(|c| *c != '&').take(self.left).collect();
            out.add(self.word(&text, &span));
            return out;
        }
        let upright = matches!(value(props, "sty"), Some("p" | "b"));
        let bold = matches!(value(props, "sty"), Some("b" | "bi"));
        let mut word = String::new();
        let mut look = (false, false);
        let flush = |this: &mut Self, word: &mut String, look: (bool, bool), out: &mut Formula| {
            if !word.is_empty() {
                let mut s = span.clone();
                (s.bold, s.italic) = look;
                out.add(this.word(word, &s));
                word.clear();
            }
        };
        for c in text.chars().filter(|c| *c != '&').take(self.left) {
            let (p, heavy, slanted) = plain(c);
            let changed = p != c;
            let italic = if changed {
                slanted
            } else {
                p.is_alphabetic() && !upright
            };
            let now = (heavy || bold, italic);
            let room = if style.script { 0.0 } else { air(p) };
            let alone = room > 0.0 || !Fonts::get().has(p);
            if now != look || alone {
                flush(self, &mut word, look, &mut out);
                look = now;
            }
            if room > 0.0 {
                let side = style.span.size * room;
                // A sign at the beginning belongs to what follows it.
                let first = out.width == 0.0;
                if !first {
                    out.add(Formula::space(side));
                }
                word.push(p);
                flush(self, &mut word, look, &mut out);
                if !(first && lone && "+−±∓".contains(p)) {
                    out.add(Formula::space(side));
                }
            } else if alone {
                word.push(p);
                flush(self, &mut word, look, &mut out);
            } else {
                word.push(p);
            }
        }
        flush(self, &mut word, look, &mut out);
        out
    }

    fn fraction(&mut self, el: &Element, style: &Style, depth: usize) -> Formula {
        let kind = value(part(el, "fPr"), "type").unwrap_or("bar").to_owned();
        let mut inner = if style.display {
            style.clone()
        } else {
            style.scaled(0.76)
        };
        inner.display = false;
        let size = style.span.size;
        if matches!(kind.as_str(), "lin" | "skw") {
            let mut out = self.inner(el, "num", style, depth);
            out.add(self.word("/", &style.span));
            out.add(self.inner(el, "den", style, depth));
            return out;
        }
        let num = self.inner(el, "num", &inner, depth);
        let den = self.inner(el, "den", &inner, depth);
        let pad = size * 0.08;
        let wide = num.width.max(den.width) + 2.0 * pad;
        let thick = (size * 0.05).max(0.4);
        let gap = size * 0.1;
        let axis = size * AXIS;
        let mut out = Formula::space(wide + size * 0.12);
        let left = size * 0.06;
        let (nx, dx) = (
            left + (wide - num.width) / 2.0,
            left + (wide - den.width) / 2.0,
        );
        let (ny, dy) = (
            -(axis + thick / 2.0 + gap + num.descent),
            -axis + thick / 2.0 + gap + den.ascent,
        );
        out.put(num, nx, ny);
        out.put(den, dx, dy);
        if kind != "noBar" {
            out.marks.push((
                Outline::rect(left, -axis - thick / 2.0, wide, thick),
                style.span.color,
            ));
        }
        out
    }

    /// A sum, a product, an integral with what it runs over.
    fn sum(&mut self, el: &Element, style: &Style, depth: usize) -> Formula {
        let props = part(el, "naryPr");
        let sign = value(props, "chr")
            .and_then(|c| c.chars().next())
            .unwrap_or('∫');
        let integral = matches!(sign, '∫' | '∬' | '∭' | '∮');
        let size = style.span.size;
        let mut big = style.span.clone();
        (big.italic, big.bold) = (false, false);
        big.size = size
            * match (style.display, integral) {
                (true, true) => 2.1,
                (true, false) => 1.6,
                (false, true) => 1.3,
                (false, false) => 1.1,
            };
        let text = match sign {
            '∬' => "∫∫".to_owned(),
            '∭' => "∫∫∫".to_owned(),
            c => c.to_string(),
        };
        let mut op = self.word(&text, &big);
        // Its middle stands where fraction bars do.
        if let Some(b) = extent(&op.marks[0].0) {
            let y = -(size * AXIS) - (b.1 + b.3) / 2.0;
            let moved = op.marks[0].0.moved(&Matrix::shift(0.0, y));
            op.marks[0].0 = moved;
            (op.ascent, op.descent) = (-(b.1 + y), b.3 + y);
        }
        let script = style.scripted();
        let mut limit = |name: &str, hide: &str| {
            (!on(props, hide))
                .then(|| self.inner(el, name, &script, depth))
                .filter(|l| l.width > 0.0)
        };
        let (sub, sup) = (limit("sub", "subHide"), limit("sup", "supHide"));
        let stacked = match value(props, "limLoc") {
            Some("undOvr") => true,
            Some(_) => false,
            None => !integral,
        } && style.display;
        let mut out = if stacked {
            let gap = size * 0.1;
            let wide = op
                .width
                .max(sub.as_ref().map_or(0.0, |s| s.width))
                .max(sup.as_ref().map_or(0.0, |s| s.width));
            let (a, d) = (op.ascent, op.descent);
            let mut out = Formula::default();
            let x = (wide - op.width) / 2.0;
            out.put(op, x, 0.0);
            if let Some(s) = sup {
                let (x, y) = ((wide - s.width) / 2.0, -(a + gap + s.descent));
                out.put(s, x, y);
            }
            if let Some(s) = sub {
                let (x, y) = ((wide - s.width) / 2.0, d + gap + s.ascent);
                out.put(s, x, y);
            }
            out
        } else {
            scripts(op, sup, sub, size, false)
        };
        out.width += size * 0.12;
        out.add(self.inner(el, "e", style, depth));
        out
    }

    /// Something between brackets that are as tall as it is.
    fn fenced(&mut self, el: &Element, style: &Style, depth: usize) -> Formula {
        let props = part(el, "dPr");
        let sign = |n: &str, usual: &str| value(props, n).unwrap_or(usual).to_owned();
        let (begin, between, end) = (
            sign("begChr", "("),
            sign("sepChr", "|"),
            sign("endChr", ")"),
        );
        let mut inner = Formula::default();
        for (i, e) in el
            .elements()
            .filter(|e| e.local() == "e")
            .take(100)
            .enumerate()
        {
            if i > 0 && !between.is_empty() {
                let s = self.word(&between, &style.span);
                inner.add(s);
            }
            inner.add(self.row(e, style, depth + 1));
        }
        let size = style.span.size;
        let axis = size * AXIS;
        let reach = (inner.ascent - axis)
            .max(inner.descent + axis)
            .max(size * 0.45);
        let mut out = Formula::default();
        for (text, put_inner) in [(begin, true), (end, false)] {
            if let Some(c) = text.chars().next() {
                let o = bracket(c, reach, size);
                let wide = extent(&o).map_or(0.0, |b| b.2) + size * 0.08;
                out.add(Formula {
                    width: wide,
                    ascent: reach + axis,
                    descent: reach - axis,
                    marks: vec![(o.moved(&Matrix::shift(0.0, -axis)), style.span.color)],
                    missing: false,
                });
            }
            if put_inner {
                out.add(std::mem::take(&mut inner));
            }
        }
        out
    }

    fn matrix(&mut self, el: &Element, style: &Style, depth: usize) -> Formula {
        let mut style = style.clone();
        style.display = false;
        let rows: Vec<Vec<Formula>> = el
            .elements()
            .filter(|e| e.local() == "mr")
            .take(100)
            .map(|r| {
                r.elements()
                    .filter(|e| e.local() == "e")
                    .take(100)
                    .map(|e| self.row(e, &style, depth + 1))
                    .collect()
            })
            .collect();
        // How each column is set.
        let mut sides = Vec::new();
        el.walk(&mut |e| {
            if e.local() == "mcPr" && sides.len() < 100 {
                let count = value(Some(e), "count")
                    .and_then(|c| c.parse::<usize>().ok())
                    .unwrap_or(1);
                let side = match value(Some(e), "mcJc") {
                    Some("left") => 0.0,
                    Some("right") => 1.0,
                    _ => 0.5,
                };
                sides.extend(std::iter::repeat_n(side, count.min(100)));
            }
        });
        let size = style.span.size;
        stack(
            rows,
            |c| sides.get(c).copied().unwrap_or(0.5),
            |_| size * 0.8,
            size,
        )
    }

    /// Lines below each other, aligned at the signs the author marked.
    fn lines(&mut self, el: &Element, style: &Style, depth: usize) -> Formula {
        let mut rows = Vec::new();
        for e in el.elements().filter(|e| e.local() == "e").take(200) {
            let mut cells = vec![Formula::default()];
            for item in e.elements() {
                if self.left == 0 {
                    break;
                }
                let text = part(item, "t").map(Element::text).unwrap_or_default();
                if item.local() == "r" && text.contains('&') {
                    // The run without its text, which comes piece by piece.
                    let bare = |e: &Element, children: Vec<Node>| Element {
                        name: e.name.clone(),
                        ns: e.ns.clone(),
                        attrs: e.attrs.clone(),
                        children,
                    };
                    let rest = item
                        .children
                        .iter()
                        .filter(|c| !matches!(c, Node::Element(e) if e.local() == "t"))
                        .cloned()
                        .collect();
                    let mut run = bare(item, rest);
                    let holder = part(item, "t").map(|t| bare(t, Vec::new()));
                    for (i, piece) in text
                        .split('&')
                        .take(MAX_CELLS.saturating_sub(cells.len()) + 1)
                        .enumerate()
                    {
                        if i > 0 {
                            cells.push(Formula::default());
                        }
                        run.children.extend(holder.clone().map(|mut t| {
                            t.children = vec![Node::Text(piece.to_owned())];
                            Node::Element(t)
                        }));
                        let next = self.signs(&run, style, i == 0 && cells.len() == 1);
                        if let Some(cell) = cells.last_mut() {
                            cell.add(before(&run, cell, style));
                            cell.add(next);
                        }
                        run.children.pop();
                    }
                    continue;
                }
                let next = self.one(item, style, depth + 1, false);
                if let Some(cell) = cells.last_mut() {
                    cell.add(before(item, cell, style));
                    cell.add(next);
                }
            }
            rows.push(cells);
        }
        let size = style.span.size;
        let marked = rows.iter().any(|r| r.len() > 1);
        stack(
            rows,
            |c| {
                if !marked {
                    0.0
                } else if c % 2 == 0 {
                    1.0
                } else {
                    0.0
                }
            },
            |c| if c % 2 == 0 { size } else { 0.0 },
            size,
        )
    }
}

/// Cells in rows and columns. `side` says how a column is set, `gap` how
/// much room is before it.
fn stack(
    rows: Vec<Vec<Formula>>,
    side: impl Fn(usize) -> f64,
    gap: impl Fn(usize) -> f64,
    size: f64,
) -> Formula {
    let count = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<f64> = (0..count)
        .map(|c| {
            rows.iter()
                .filter_map(|r| r.get(c))
                .map(|f| f.width)
                .fold(0.0, f64::max)
        })
        .collect();
    let mut out = Formula::default();
    let between = size * 0.3;
    let mut y = 0.0;
    let mut first = true;
    for row in rows {
        let up = row.iter().map(|f| f.ascent).fold(size * 0.74, f64::max);
        let down = row.iter().map(|f| f.descent).fold(size * 0.21, f64::max);
        if !first {
            y += between + up;
        } else {
            y += up;
            first = false;
        }
        let mut x = 0.0;
        for (c, cell) in row.into_iter().enumerate() {
            if c > 0 {
                x += gap(c);
            }
            let at = x + (widths[c] - cell.width) * side(c);
            out.put(cell, at, y);
            x += widths[c];
        }
        y += down;
    }
    // The middle of it all stands where fraction bars do.
    let shift = -(y / 2.0) - size * AXIS;
    let mut middle = Formula::default();
    out.ascent = 0.0;
    out.descent = y;
    middle.put(out, 0.0, shift);
    middle.ascent = -shift;
    middle.descent = y + shift;
    middle
}

/// Puts signs above and below the end of something, or before it.
fn scripts(
    base: Formula,
    sup: Option<Formula>,
    sub: Option<Formula>,
    size: f64,
    before: bool,
) -> Formula {
    let (a, d) = (base.ascent, base.descent);
    let wide = [&sup, &sub]
        .into_iter()
        .flatten()
        .map(|s| s.width)
        .fold(0.0, f64::max);
    let mut out = Formula::default();
    let x = if before {
        out.put(base, wide + size * 0.04, 0.0);
        0.0
    } else {
        let x = base.width + size * 0.05;
        out.put(base, 0.0, 0.0);
        x
    };
    let both = sup.is_some() && sub.is_some();
    let mut low = (size * 0.2).max(d - size * 0.05);
    if let Some(s) = sup {
        let y = (size * 0.36).max(a - size * 0.42);
        if both {
            // They do not touch.
            let free = y - s.descent + low;
            if let Some(b) = &sub
                && free < b.ascent + size * 0.05
            {
                low += b.ascent + size * 0.05 - free;
            }
        }
        out.put(s, x, -y);
    }
    if let Some(s) = sub {
        out.put(s, x, low);
    }
    out
}

/// A root sign around something.
fn root(inner: Formula, degree: Option<Formula>, size: f64, color: Rgba) -> Formula {
    let thick = (size * 0.05).max(0.4);
    let gap = size * 0.1;
    let (a, d) = (inner.ascent + gap + thick, inner.descent);
    let hook = size * 0.5;
    let start = degree
        .as_ref()
        .map_or(0.0, |g| (g.width - hook * 0.55).max(0.0));
    let x = start + hook;
    let wide = inner.width + size * 0.08;
    let full = a + d;
    let (top, low) = (-a, d);
    let knee = low - (full * 0.45).min(size * 0.55);
    let t = thick;
    let sign = Outline::polygon(&[
        (start, knee + t * 1.2),
        (start + hook * 0.26, knee - t),
        (start + hook * 0.58, low - t * 3.0),
        (x - t * 0.8, top),
        (x + wide, top),
        (x + wide, top + t),
        (x, top + t),
        (start + hook * 0.62, low),
        (start + hook * 0.5, low),
        (start + hook * 0.18, knee + t * 0.9),
        (start + t * 0.4, knee + t * 2.0),
    ]);
    let mut out = Formula {
        width: x + wide,
        ascent: a,
        descent: d,
        marks: vec![(sign, color)],
        missing: inner.missing,
    };
    out.put(inner, x + size * 0.04, 0.0);
    if let Some(g) = degree {
        let y = knee - g.descent - size * 0.05;
        out.put(g, 0.0, y);
    }
    out
}

/// A bracket that reaches so far up and down from its middle.
fn bracket(c: char, reach: f64, size: f64) -> Outline {
    let t = size * 0.06;
    let h = reach;
    let w = (size * 0.2 + h * 0.06).min(size * 0.5);
    let left = size * 0.06;
    let mirror = |o: Outline| o.moved(&Matrix([-1.0, 0.0, 0.0, 1.0, 2.0 * left + w, 0.0]));
    let bars = |xs: &[f64]| {
        let mut o = Outline::default();
        for x in xs {
            o.figure(&[(*x, -h), (x + t, -h), (x + t, h), (*x, h)]);
        }
        o
    };
    let round = || {
        let (l, r) = (left, left + w);
        Outline(vec![
            Step::Move(r, -h),
            Step::Cubic(l - w * 0.1, -h * 0.55, l - w * 0.1, h * 0.55, r, h),
            Step::Cubic(
                l + t * 1.4 + w * 0.05,
                h * 0.5,
                l + t * 1.4 + w * 0.05,
                -h * 0.5,
                r,
                -h,
            ),
            Step::Close,
        ])
    };
    let square = |top: bool, bottom: bool| {
        let (l, r) = (left, left + w * 0.9);
        let mut p = Vec::new();
        if top {
            p.extend([(l, -h), (r, -h), (r, t - h), (l + t, t - h)]);
        } else {
            p.extend([(l, -h), (l + t, -h)]);
        }
        if bottom {
            p.extend([(l + t, h - t), (r, h - t), (r, h), (l, h)]);
        } else {
            p.extend([(l + t, h), (l, h)]);
        }
        Outline::polygon(&p)
    };
    let curly = || {
        let (l, m, r) = (left, left + w * 0.45, left + w);
        let e = t * 0.6;
        Outline(vec![
            Step::Move(r, -h),
            Step::Cubic(m - e, -h, m - e, -h, m - e, -h * 0.6),
            Step::Line(m - e, -h * 0.25),
            Step::Cubic(m - e, -h * 0.06, l, 0.0, l, 0.0),
            Step::Cubic(l, 0.0, m - e, h * 0.06, m - e, h * 0.25),
            Step::Line(m - e, h * 0.6),
            Step::Cubic(m - e, h, m - e, h, r, h),
            Step::Line(r, h - t * 0.5),
            Step::Cubic(m + e, h - t, m + e, h - t, m + e, h * 0.6),
            Step::Line(m + e, h * 0.25),
            Step::Cubic(m + e, h * 0.08, l + t * 1.5, 0.0, l + t * 1.5, 0.0),
            Step::Cubic(l + t * 1.5, 0.0, m + e, -h * 0.08, m + e, -h * 0.25),
            Step::Line(m + e, -h * 0.6),
            Step::Cubic(m + e, t - h, m + e, t - h, r, t * 0.5 - h),
            Step::Close,
        ])
    };
    let angle = || {
        let (l, r) = (left, left + w);
        Outline::polygon(&[
            (r - t, -h),
            (r, -h),
            (l + t, 0.0),
            (r, h),
            (r - t, h),
            (l, 0.0),
        ])
    };
    match c {
        '(' => round(),
        ')' => mirror(round()),
        '[' | '⟦' => square(true, true),
        ']' | '⟧' => mirror(square(true, true)),
        '⌈' => square(true, false),
        '⌉' => mirror(square(true, false)),
        '⌊' => square(false, true),
        '⌋' => mirror(square(false, true)),
        '{' => curly(),
        '}' => mirror(curly()),
        '⟨' | '〈' | '<' => angle(),
        '⟩' | '〉' | '>' => mirror(angle()),
        '‖' | '∥' => bars(&[left, left + t * 2.8]),
        '/' => Outline::polygon(&[(left + w, -h), (left + w + t, -h), (left + t, h), (left, h)]),
        _ => bars(&[left]),
    }
}

/// A mark over or under something of this width, around the height 0.
fn over(c: char, width: f64, size: f64) -> Option<Outline> {
    let t = (size * 0.05).max(0.4);
    let mid = width / 2.0;
    let small = (size * 0.18).min(width.max(size * 0.2) / 2.0);
    let bar = |y: f64| Outline::rect(0.0, y, width, t);
    Some(match c {
        // Bars are as wide as what is below them.
        '\u{304}' | '¯' => Outline::rect(mid - small * 1.1, 0.0, small * 2.2, t),
        '\u{305}' | '‾' | '\u{332}' => bar(0.0),
        '\u{33F}' => {
            let mut o = bar(0.0);
            o.0.extend(bar(-2.2 * t).0);
            o
        }
        '\u{302}' | '^' | '\u{30C}' | 'ˇ' => {
            let h = size * 0.14;
            let (a, b) = if matches!(c, '\u{302}' | '^') {
                (h, 0.0)
            } else {
                (0.0, h)
            };
            Outline::polygon(&[
                (mid - small, a),
                (mid, b),
                (mid + small, a),
                (mid + small - t, a + t * 0.4),
                (mid, b + t * 1.6),
                (mid - small + t, a + t * 0.4),
            ])
        }
        '\u{303}' | '~' => {
            let w = small * 1.2;
            let h = size * 0.07;
            Outline(vec![
                Step::Move(mid - w, h),
                Step::Cubic(
                    mid - w * 0.4,
                    -h * 1.6,
                    mid + w * 0.3,
                    h * 2.2,
                    mid + w,
                    -h * 0.4,
                ),
                Step::Line(mid + w, t - h * 0.4),
                Step::Cubic(
                    mid + w * 0.3,
                    h * 2.2 + t,
                    mid - w * 0.4,
                    t - h * 1.6,
                    mid - w,
                    h + t,
                ),
                Step::Close,
            ])
        }
        '\u{307}' | '\u{308}' | '\u{20DB}' => {
            let r = size * 0.05;
            let dots: &[f64] = match c {
                '\u{307}' => &[0.0],
                '\u{308}' => &[-1.6, 1.6],
                _ => &[-3.0, 0.0, 3.0],
            };
            let mut o = Outline::default();
            for d in dots {
                o.add_ellipse(mid + d * r - r, 0.0, 2.0 * r, 2.0 * r);
            }
            o
        }
        '\u{20D7}' | '→' | '\u{20D6}' | '←' => {
            let right = matches!(c, '\u{20D7}' | '→');
            let w = width.max(size * 0.4);
            let (x0, h) = (mid - w / 2.0, size * 0.08);
            let o = Outline(
                Outline::rect(0.0, h - t / 2.0, w - h, t)
                    .0
                    .into_iter()
                    .chain(
                        Outline::polygon(&[(w - 2.0 * h, 0.0), (w, h), (w - 2.0 * h, 2.0 * h)]).0,
                    )
                    .collect(),
            );
            let m = if right {
                Matrix::shift(x0, 0.0)
            } else {
                Matrix([-1.0, 0.0, 0.0, 1.0, x0 + w, 0.0])
            };
            o.moved(&m)
        }
        '⏞' | '⏟' => {
            let (h, e) = (size * 0.22, size * 0.025);
            let up = if c == '⏞' { 1.0 } else { -1.0 };
            let y = |v: f64| if up > 0.0 { v } else { h - v };
            let (m, w) = (h * 0.5, width);
            let half = |s: f64, x: f64| if s < 0.0 { x } else { w - x };
            let mut steps = vec![Step::Move(0.0, y(h))];
            steps.push(Step::Quad(0.0, y(m - e), half(-1.0, size * 0.15), y(m - e)));
            steps.push(Step::Line((mid - size * 0.12).max(0.0), y(m - e)));
            steps.push(Step::Quad(mid, y(m - e), mid, y(0.0)));
            steps.push(Step::Quad(
                mid,
                y(m - e),
                (mid + size * 0.12).min(w),
                y(m - e),
            ));
            steps.push(Step::Line(half(1.0, size * 0.15), y(m - e)));
            steps.push(Step::Quad(w, y(m - e), w, y(h)));
            steps.push(Step::Quad(w, y(m + e), half(1.0, size * 0.15), y(m + e)));
            steps.push(Step::Line(half(-1.0, size * 0.15), y(m + e)));
            steps.push(Step::Quad(0.0, y(m + e), 0.0, y(h)));
            steps.push(Step::Close);
            Outline(steps)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str =
        r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">"#;

    fn make(xml: &str) -> Rc<Formula> {
        let xml = format!("{HEAD}{xml}</m:oMath>");
        let el = kheru_ooxml::xml::parse(xml.as_bytes(), &Default::default()).unwrap();
        let span = crate::text::tests::span("");
        lay(&el, &span, true, &|_, s| s.clone())
    }

    const X: &str = "<m:r><m:t>x</m:t></m:r>";

    #[test]
    fn letters_of_mathematics_are_known() {
        assert_eq!(plain('𝑥'), ('x', false, true));
        assert_eq!(plain('𝐀'), ('A', true, false));
        assert_eq!(plain('𝛼'), ('α', false, true));
        assert_eq!(plain('𝜔'), ('ω', false, true));
        assert_eq!(plain('𝛀'), ('Ω', true, false));
        assert_eq!(plain('𝟗'), ('9', true, false));
    }

    #[test]
    fn parts_stand_above_and_beside_each_other() {
        let x = make(X);
        let half = make(&format!("<m:f><m:num>{X}</m:num><m:den>{X}</m:den></m:f>"));
        assert!(half.ascent > x.ascent * 1.5 && half.descent > x.descent);
        let power = make(&format!(
            "<m:sSup><m:e>{X}</m:e><m:sup>{X}</m:sup></m:sSup>"
        ));
        assert!(power.width > x.width && power.ascent > x.ascent);
        let both = make(&format!("{X}{X}"));
        assert!((both.width - 2.0 * x.width).abs() < 1.0e-9);
    }

    #[test]
    fn deep_and_empty_formulas_do_no_harm() {
        let mut xml = X.to_owned();
        for _ in 0..80 {
            xml = format!("<m:rad><m:deg/><m:e>{xml}</m:e></m:rad>");
        }
        let _ = make(&xml);
        for name in [
            "f",
            "rad",
            "nary",
            "d",
            "acc",
            "bar",
            "m",
            "eqArr",
            "func",
            "sPre",
            "limLow",
            "groupChr",
            "borderBox",
            "phant",
            "r",
        ] {
            let f = make(&format!("<m:{name}/>"));
            assert!(f.width.is_finite() && f.ascent.is_finite(), "{name}");
        }
    }
}
