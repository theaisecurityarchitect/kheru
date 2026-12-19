//! Writes a formula as a formula of Office (Office Math Markup Language),
//! the way PowerPoint writes one typed in its editor.

use std::collections::BTreeSet;

use kheru_ooxml::color::Color;
use kheru_ooxml::drawing::Fill;
use kheru_ooxml::text::RunProps;
use kheru_ooxml::xml::XmlWriter;

use super::size::takes_limits;
use super::{
    Class, ColumnAlign, Formula, Math, Size, Table, TextStyle, Variant, class_of_part, items,
    styled,
};

/// The namespace of formulas.
const NS_M: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
/// The namespace that lets a formula stand in a text of a slide.
pub const NS_A14: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
/// The font of formulas, the only one that comes with Office.
const FONT: &str = "Cambria Math";
/// Something without width, where Office would show an empty box.
const NOTHING: &str = "\u{200B}";

/// How the letters of a run look.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Look {
    italic: bool,
    /// Ordinary text in the font around the formula.
    text: Option<TextStyle>,
    color: Option<Color>,
    /// Whether such text is in the font of formulas all the same.
    math_font: bool,
    /// A multiple of the size of the text.
    scale: Option<f64>,
    /// Which kind of characters these are, see [`kind_of`].
    kind: u8,
}

/// Characters of different alphabets have to stand in runs of their own.
/// PowerPoint for Mac cuts a run where the alphabet changes, and does so in
/// the middle of a character beyond the first 65 536: letters vanish, and
/// the presentation cannot be saved any more.
fn kind_of(c: char) -> u8 {
    let c = u32::from(c);
    let of = match c {
        0..=0xFFFF => 0,
        // Letters without and with accents, Greek, digits.
        0x1D400..=0x1D6A3 => 1 + (c - 0x1D400) / 52,
        0x1D6A4..=0x1D6A7 => 20,
        0x1D6A8..=0x1D7CB => 21 + (c - 0x1D6A8) / 58,
        0x1D7CC..=0x1D7CD => 30,
        0x1D7CE..=0x1D7FF => 31 + (c - 0x1D7CE) / 10,
        _ => 40,
    };
    of as u8
}

struct Writer {
    w: XmlWriter,
    props: RunProps,
    /// The size of the text in points.
    size: f64,
    color: Option<Color>,
    look: Look,
    /// Letters that are not written yet, as more with the same look may come.
    run: String,
    /// Whether this is an index, an exponent or the like.
    small: bool,
    /// How many operands this stands in.
    nested: usize,
    /// Whether this is what an integral works on.
    integral: bool,
}

/// What of a formula PowerPoint has no way to show.
pub fn lost(f: &Formula) -> BTreeSet<&'static str> {
    let mut out = BTreeSet::new();
    let mut todo = vec![&f.body];
    while let Some(m) = todo.pop() {
        if let Math::Space(w, points) = m
            && *w < if *points { -2.0 } else { -0.3 }
        {
            out.insert("space of less than nothing");
        }
        if let Math::Table(t) = m {
            if t.on_line.is_some() {
                out.insert("lines that stand on the first or last one");
            }
            if t.size == Some(Size::Script) {
                out.insert("small matrices; they are as large as others");
            }
            if !t.vertical.is_empty() || !t.horizontal.is_empty() {
                out.insert("lines between rows and columns");
            }
            if !t.extra.is_empty() {
                out.insert("more room below a row");
            }
        }
        super::inner(m, &mut todo);
    }
    out
}

/// Writes a formula for a paragraph of a slide. `props` are the properties
/// of the text around it, `size` is its size in points. `alone` says how a
/// formula is aligned that has the paragraph to itself: PowerPoint would
/// put it in the middle otherwise.
pub fn write(f: &Formula, props: RunProps, size: f64, alone: Option<&str>) -> String {
    let mut o = Writer {
        w: XmlWriter::new(),
        props,
        size,
        color: None,
        look: Look::default(),
        run: String::new(),
        small: false,
        nested: 0,
        integral: false,
    };
    o.open("a14:m");
    if let Some(align) = alone {
        o.open("m:oMathPara");
        o.w.attr("xmlns:m", NS_M);
        o.open("m:oMathParaPr");
        o.val("m:jc", align);
        o.close();
        o.open("m:oMath");
    } else {
        o.open("m:oMath");
        o.w.attr("xmlns:m", NS_M);
    }
    o.row(&items(&f.body), f.display);
    o.flush();
    o.w.finish()
}

/// What stands before the parts an [`operand`] is looked for in.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Before {
    /// A sum, a product and the like.
    Sum,
    /// An integral, which reaches as far as its "dx".
    Integral,
    /// A named function; `true` within an integral, whose "dx" it leaves.
    Function(bool),
}

/// Removes the index and the exponent of a part.
fn core_of(m: &Math) -> &Math {
    match m {
        Math::Scripts { base, .. } => bare(base),
        m => m,
    }
}

/// The class of a part, also of brackets that were given a size and no role.
fn role(m: &Math) -> Class {
    match core_of(m) {
        Math::Sized(c, _, Class::Normal) => super::class_of(*c),
        _ => class_of_part(m),
    }
}

fn is_letter(m: &Math) -> bool {
    match core_of(m) {
        Math::Symbol(c, Class::Normal, ..) => c.is_alphabetic(),
        Math::Accent { .. } => true,
        Math::Color(b, _) => is_letter(b),
        _ => false,
    }
}

/// How many parts from here on are a "dx", with the spaces within it.
fn differential(parts: &[&Math]) -> Option<usize> {
    let d = match parts.first()? {
        Math::Scripts {
            base, below: None, ..
        } => bare(base),
        m => bare(m),
    };
    if !matches!(d, Math::Symbol('d', Class::Normal, ..)) {
        return None;
    }
    let next = parts[1..]
        .iter()
        .position(|m| !matches!(m, Math::Space(..)))?;
    if !is_letter(parts[1 + next]) {
        return None;
    }
    let end = next + 2;
    // "dμ(x)"
    let mut depth = 0usize;
    for (i, m) in parts[end..].iter().enumerate() {
        match role(m) {
            Class::Opening => depth += 1,
            Class::Closing if depth > 0 => depth -= 1,
            _ if depth == 0 => break,
            _ => {}
        }
        if depth == 0 {
            return Some(end + i + 1);
        }
    }
    Some(end)
}

/// How many of these parts a sign before them works on: `\sum` on what is
/// added up, `\sin` on what it is taken of. `in_bars` says that a bar was
/// opened before the sign and waits for the one that closes it.
fn operand(parts: &[&Math], before: Before, in_bars: bool) -> usize {
    let name = matches!(before, Before::Function(_));
    // What is open: brackets, and bars by their sign.
    let mut open: Vec<Option<char>> = Vec::new();
    let mut end = 0;
    let begins = parts.iter().position(|m| !matches!(m, Math::Space(..)));
    // Whether something stands before that a bar could close.
    let mut full = false;
    // Where an integral has its "dx", a plus does not end it.
    let reach = if before == Before::Integral {
        reach_of(parts)
    } else {
        None
    };
    for (i, m) in parts.iter().enumerate() {
        if reach.is_some_and(|r| i >= r) {
            break;
        }
        let core = core_of(m);
        let first = Some(i) == begins;
        if let Math::Space(w, points) = m {
            let wide = if *points { 0.0 } else { *w };
            // A wide space divides; a thin one ends what a function is of.
            let least = if name { 0.1 } else { 0.9 };
            if wide >= least && open.is_empty() && end > 0 && reach.is_none() {
                break;
            }
            continue;
        }
        if before == Before::Function(true)
            && open.is_empty()
            && end > 0
            && differential(&parts[i..]).is_some()
        {
            break;
        }
        let mut closed = false;
        match role(m) {
            Class::Opening => open.push(None),
            Class::Fence => {
                let sign = match core {
                    Math::Symbol(c, ..) | Math::Sized(c, ..) => *c,
                    _ => '|',
                };
                if open.last() == Some(&Some(sign)) {
                    open.pop();
                    closed = true;
                } else if open.is_empty() && full && in_bars {
                    break;
                } else if parts[i + 1..]
                    .iter()
                    .any(|m| matches!(core_of(m), Math::Symbol(c, ..) | Math::Sized(c, ..) if *c == sign))
                {
                    open.push(Some(sign));
                } else if open.is_empty() {
                    break;
                }
            }
            // "n!" goes on.
            Class::Closing if !matches!(core, Math::Symbol('!' | '?', ..)) => {
                // Bars within the brackets that did not close are no pair.
                while open.last().is_some_and(Option::is_some) {
                    open.pop();
                }
                if open.pop().is_none() {
                    break;
                }
                closed = true;
            }
            Class::Relation | Class::Punctuation if open.is_empty() => break,
            // A sign at the start belongs to what follows.
            Class::Binary
                if open.is_empty()
                    && end > 0
                    && reach.is_none()
                    && (name || matches!(core, Math::Symbol('+' | '−' | '±' | '∓', ..))) =>
            {
                break;
            }
            Class::Large if open.is_empty() && name && end > 0 => break,
            _ => {}
        }
        full = !matches!(
            role(m),
            Class::Binary | Class::Relation | Class::Opening | Class::Punctuation | Class::Large
        );
        end = i + 1;
        // A function ends with the brackets right after it.
        if name && open.is_empty() {
            let whole = match core {
                Math::Fenced { .. } => first,
                _ => {
                    closed
                        && begins.is_some_and(|b| {
                            matches!(role(parts[b]), Class::Opening | Class::Fence)
                        })
                }
            };
            if whole {
                break;
            }
        }
    }
    end
}

/// Where the first "dx" of an integral ends, with all that follow it at
/// once. `None` if there is none before the end of the statement.
fn reach_of(parts: &[&Math]) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = 0;
    let mut started = false;
    while i < parts.len() {
        let m = parts[i];
        match role(m) {
            Class::Opening => depth += 1,
            Class::Closing if !matches!(core_of(m), Math::Symbol('!' | '?', ..)) => {
                depth = depth.checked_sub(1)?;
            }
            Class::Relation | Class::Punctuation if depth == 0 => return None,
            _ => {}
        }
        if depth == 0 && started {
            let in_fraction = match core_of(m) {
                Math::Fraction { above, .. } => {
                    let above = items(bare(above));
                    (0..above.len()).any(|i| differential(&above[i..]).is_some())
                }
                _ => false,
            };
            let mut end = if in_fraction {
                i + 1
            } else {
                match differential(&parts[i..]) {
                    Some(n) => i + n,
                    None => 0,
                }
            };
            if end > 0 {
                // "dx dy"
                loop {
                    let gap = parts[end..]
                        .iter()
                        .take_while(|m| matches!(m, Math::Space(..)))
                        .count();
                    match differential(&parts[end + gap..]) {
                        Some(n) => end += gap + n,
                        None => return Some(end),
                    }
                }
            }
        }
        // "\int dx f(x)" has it in front.
        started |= !matches!(m, Math::Space(..))
            && (started || differential(&parts[i..]).is_none() || {
                // The letter after the d is not the start of a term.
                i += differential(&parts[i..]).unwrap_or(1) - 1;
                false
            });
        i += 1;
    }
    None
}

/// Removes braces and the like that only hold something together.
fn bare(m: &Math) -> &Math {
    match m {
        Math::Group(b) => match b.as_ref() {
            Math::Row(parts) if parts.len() != 1 => m,
            b => bare(b),
        },
        _ => m,
    }
}

/// How deep structures may stand in each other that the notation writes one
/// after the other, such as a sum of a sum. Programs that read a file have
/// a limit for that.
const MAX_NESTED: usize = 8;

fn is_nothing(m: &Math) -> bool {
    match m {
        Math::Row(parts) => parts.iter().all(is_nothing),
        Math::Group(b) => is_nothing(b),
        _ => false,
    }
}

/// Whether a bar was opened in these parts that is not closed.
fn in_bars(parts: &[&Math]) -> bool {
    let mut open = false;
    for m in parts.iter().rev() {
        match role(m) {
            Class::Fence => open = !open,
            Class::Opening | Class::Relation => break,
            _ => {}
        }
    }
    open
}

/// Scripts of nothing that go on with others belong to the first real part
/// after them: how many parts that is.
fn after_scripts(rest: &[&Math]) -> Option<usize> {
    let at = rest
        .iter()
        .position(|m| !matches!(m, Math::Scripts { base, .. } if is_nothing(base)))?;
    let m = rest[at];
    let takes = !matches!(m, Math::Space(..))
        && !is_nothing(m)
        && matches!(role(m), Class::Normal | Class::Large);
    takes.then_some(at + 1)
}

impl Writer {
    fn open(&mut self, tag: &str) {
        self.flush();
        self.w.start(tag);
    }

    fn close(&mut self) {
        self.flush();
        self.w.end();
    }

    fn val(&mut self, tag: &str, value: &str) {
        self.w.start(tag).attr("m:val", value).end();
    }

    /// The properties of a structure end with those of its own signs, such
    /// as the line of a fraction.
    fn pr(&mut self, tag: &str, values: &[(&str, &str)]) {
        self.open(tag);
        for (name, value) in values {
            self.val(name, value);
        }
        self.control();
        self.close();
    }

    fn control(&mut self) {
        self.w.start("m:ctrlPr");
        let look = Look {
            italic: true,
            color: self.color,
            ..Look::default()
        };
        self.letters(look);
        self.w.end();
    }

    /// The properties of letters.
    fn letters(&mut self, look: Look) {
        let mut p = self.props.clone();
        p.bold = Some(look.text.is_some_and(|t| t.bold));
        p.italic = Some(look.italic || look.text.is_some_and(|t| t.italic));
        // Only the font of formulas is made smaller in an index.
        if look.text.is_none() || look.math_font {
            p.latin = Some(FONT.to_owned());
            (p.east_asian, p.complex) = (None, None);
        }
        if let Some(c) = look.color {
            p.fill = Some(Fill::Solid(c));
        }
        if let Some(f) = look.scale {
            p.size = Some((self.size * f * 100.0).round() as i32);
        }
        p.write(&mut self.w, "a:rPr");
    }

    fn put(&mut self, text: &str, look: Look) {
        for c in text.chars() {
            let look = Look {
                color: self.color,
                kind: kind_of(c),
                ..look
            };
            if look != self.look {
                self.flush();
                self.look = look;
            }
            self.run.push(c);
        }
    }

    /// The sign at which lines are aligned with each other.
    fn mark(&mut self) {
        self.put("&", Look::default());
    }

    /// Writes the letters that wait.
    fn flush(&mut self) {
        if self.run.is_empty() {
            return;
        }
        let run = std::mem::take(&mut self.run);
        let look = self.look;
        self.w.start("m:r");
        // Ordinary text is never made smaller, so in an index it is written
        // as upright letters.
        if look.text.is_some() && !look.math_font {
            self.w.start("m:rPr").start("m:nor").end().end();
        } else if !look.italic {
            self.w.start("m:rPr");
            self.val("m:sty", "p");
            self.w.end();
        }
        self.letters(look);
        self.w.text_elem("m:t", &run);
        self.w.end();
    }

    fn sign(&mut self, c: char, v: Variant) {
        // The plain one would align lines.
        let c = if c == '&' { '＆' } else { c };
        let (c, _) = styled(c, v);
        // Letters of the slanted alphabets; PowerPoint says so twice.
        let italic = matches!(u32::from(c),
            0x1D434..=0x1D49B | 0x1D608..=0x1D66F | 0x1D6A4..=0x1D6A5
            | 0x1D6E2..=0x1D755 | 0x1D790..=0x1D7C9 | 0x210E | 0x210F);
        self.put(
            c.encode_utf8(&mut [0; 4]),
            Look {
                italic,
                ..Look::default()
            },
        );
    }

    /// Space as characters of about that width. Less than none is none.
    fn space(&mut self, em: f64) {
        const WIDTHS: [(f64, char); 5] = [
            (1.0, '\u{2003}'),
            (0.5, '\u{2002}'),
            (0.25, '\u{2005}'),
            (0.2, '\u{205F}'),
            (0.15, '\u{2009}'),
        ];
        let mut left = em.min(40.0) + 0.02;
        for (w, c) in WIDTHS {
            while left >= w {
                self.put(c.encode_utf8(&mut [0; 4]), Look::default());
                left -= w;
            }
        }
    }

    /// A part in an element of its own.
    fn part(&mut self, tag: &str, m: &Math, display: bool) {
        let small = matches!(tag, "m:sub" | "m:sup" | "m:lim" | "m:deg");
        let outer = self.small;
        self.small |= small;
        self.parts(tag, &items(bare(m)), display);
        self.small = outer;
    }

    fn parts(&mut self, tag: &str, parts: &[&Math], display: bool) {
        if parts.iter().all(|m| is_nothing(m)) {
            return self.empty(tag);
        }
        self.open(tag);
        self.row(parts, display);
        self.close();
    }

    /// An element with nothing in it, where Office wants one.
    fn empty(&mut self, tag: &str) {
        self.open(tag);
        self.put(NOTHING, Look::default());
        self.close();
    }

    fn row(&mut self, parts: &[&Math], display: bool) {
        let mut i = 0;
        while i < parts.len() {
            let m = parts[i];
            let rest = &parts[i + 1..];
            let stands_before = i.checked_sub(1).is_some_and(|p| {
                !matches!(parts[p], Math::Space(..))
                    && matches!(
                        role(parts[p]),
                        Class::Normal | Class::Closing | Class::Fence
                    )
            });
            let deeper = self.nested < MAX_NESTED;
            i += 1;
            let (core, below, above) = match m {
                Math::Scripts { base, below, above } => {
                    (bare(base), below.as_deref(), above.as_deref())
                }
                m => (m, None, None),
            };
            match core {
                // A sum, an integral and the like with what it works on.
                Math::Symbol(c, Class::Large, ..) if deeper => {
                    let integral = matches!(c, '∫'..='∳' | '⨋'..='⨜');
                    let before = if integral {
                        Before::Integral
                    } else {
                        Before::Sum
                    };
                    let n = operand(rest, before, in_bars(&parts[..i - 1]));
                    if n > 0 {
                        let around = takes_limits(core, display);
                        let outer = std::mem::replace(&mut self.integral, integral);
                        self.nested += 1;
                        self.nary(*c, around, below, above, &rest[..n], display);
                        self.nested -= 1;
                        self.integral = outer;
                        i += n;
                        continue;
                    }
                }
                Math::Operator(..) if deeper => {
                    let before = Before::Function(self.integral);
                    let n = operand(rest, before, in_bars(&parts[..i - 1]));
                    if n > 0 {
                        self.nested += 1;
                        self.open("m:func");
                        self.pr("m:funcPr", &[]);
                        self.open("m:fName");
                        self.one(m, display);
                        self.close();
                        self.parts("m:e", &rest[..n], display);
                        self.close();
                        self.nested -= 1;
                        i += n;
                        continue;
                    }
                }
                // Brackets of a size of their own: Office has only such
                // that grow with what they hold.
                Math::Sized(open, _, Class::Opening) if below.is_none() && above.is_none() => {
                    let mut depth = 0;
                    let end = rest.iter().position(|m| {
                        let m = match m {
                            Math::Scripts { base, .. } => base.as_ref(),
                            m => m,
                        };
                        match m {
                            Math::Sized(_, _, Class::Opening) => depth += 1,
                            Math::Sized(_, _, Class::Closing) if depth == 0 => return true,
                            Math::Sized(_, _, Class::Closing) => depth -= 1,
                            _ => {}
                        }
                        false
                    });
                    if let Some(end) = end {
                        let (last, below, above) = match rest[end] {
                            Math::Scripts { base, below, above } => {
                                (base.as_ref(), below.as_deref(), above.as_deref())
                            }
                            m => (m, None, None),
                        };
                        let close = match last {
                            Math::Sized(c, ..) => Some(*c),
                            _ => None,
                        };
                        let inner = &rest[..end];
                        self.scripted(below, above, |o| {
                            o.fence(Some(*open), close, None, &[inner], display);
                        });
                        i += end + 1;
                        continue;
                    }
                }
                // Scripts of nothing stand before what follows.
                _ if is_nothing(core)
                    && (below.is_some() || above.is_some())
                    && !stands_before
                    && deeper
                    && after_scripts(rest).is_some() =>
                {
                    let n = after_scripts(rest).unwrap_or(1);
                    self.nested += 1;
                    self.open("m:sPre");
                    self.pr("m:sPrePr", &[]);
                    for (tag, part) in [("m:sub", below), ("m:sup", above)] {
                        match part {
                            Some(p) => self.part(tag, p, false),
                            None => self.empty(tag),
                        }
                    }
                    self.parts("m:e", &rest[..n], display);
                    self.close();
                    self.nested -= 1;
                    i += n;
                    continue;
                }
                _ => {}
            }
            self.one(m, display);
        }
    }

    fn nary(
        &mut self,
        sign: char,
        around: bool,
        below: Option<&Math>,
        above: Option<&Math>,
        of: &[&Math],
        display: bool,
    ) {
        self.open("m:nary");
        let hidden = |m: Option<&Math>| if m.is_none() { "1" } else { "0" };
        self.pr(
            "m:naryPr",
            &[
                ("m:chr", sign.encode_utf8(&mut [0; 4])),
                ("m:limLoc", if around { "undOvr" } else { "subSup" }),
                ("m:subHide", hidden(below)),
                ("m:supHide", hidden(above)),
            ],
        );
        for (tag, part) in [("m:sub", below), ("m:sup", above)] {
            match part {
                Some(p) => self.part(tag, p, false),
                None => {
                    self.open(tag);
                    self.close();
                }
            }
        }
        self.parts("m:e", of, display);
        self.close();
    }

    fn fence(
        &mut self,
        open: Option<char>,
        close: Option<char>,
        bar: Option<char>,
        parts: &[&[&Math]],
        display: bool,
    ) {
        let text = |c: Option<char>| c.map(String::from).unwrap_or_default();
        let (open, close, bar) = (text(open), text(close), text(bar));
        self.open("m:d");
        self.pr(
            "m:dPr",
            &[
                ("m:begChr", &open),
                ("m:sepChr", &bar),
                ("m:endChr", &close),
            ],
        );
        for part in parts {
            if part.is_empty() {
                self.empty("m:e");
            } else {
                self.parts("m:e", part, display);
            }
        }
        self.close();
    }

    /// Writes something with an index and an exponent beside it.
    fn scripted(
        &mut self,
        below: Option<&Math>,
        above: Option<&Math>,
        base: impl FnOnce(&mut Self),
    ) {
        let tag = match (below, above) {
            (None, None) => return base(self),
            (Some(_), None) => "m:sSub",
            (None, Some(_)) => "m:sSup",
            (Some(_), Some(_)) => "m:sSubSup",
        };
        self.open(tag);
        self.pr(&format!("{tag}Pr"), &[]);
        self.open("m:e");
        base(self);
        self.close();
        if let Some(m) = below {
            self.part("m:sub", m, false);
        }
        if let Some(m) = above {
            self.part("m:sup", m, false);
        }
        self.close();
    }

    /// Writes something with small parts above and below it. `brace` says
    /// that it is a brace below something.
    fn limited(
        &mut self,
        below: Option<&Math>,
        above: Option<&Math>,
        brace: bool,
        base: impl FnOnce(&mut Self),
    ) {
        if below.is_some() {
            self.open("m:limLow");
            self.pr("m:limLowPr", &[]);
            self.open("m:e");
        }
        if above.is_some() {
            self.open("m:limUpp");
            self.pr("m:limUppPr", &[]);
            self.open("m:e");
        }
        base(self);
        for (m, under) in [(above, false), (below, brace)] {
            let Some(m) = m else { continue };
            self.close();
            if under {
                // PowerPoint writes the label into a brace below. Something
                // high that is not shown keeps it away.
                let letter = || {
                    Box::new(Math::Symbol(
                        'A',
                        Class::Normal,
                        Variant::default(),
                        super::Limits::Never,
                    ))
                };
                let high = Math::Fraction {
                    above: letter(),
                    below: letter(),
                    line: true,
                    size: None,
                    brackets: false,
                };
                self.open("m:lim");
                let outer = std::mem::replace(&mut self.small, true);
                let hidden = [("m:show", "0"), ("m:zeroWid", "1"), ("m:zeroDesc", "1")];
                self.phantom(&hidden, &high, false);
                self.row(&items(bare(m)), false);
                self.small = outer;
                self.close();
            } else {
                self.part("m:lim", m, false);
            }
            self.close();
        }
    }

    /// Writes something that acts as one sign between others.
    fn boxed(&mut self, class: Class, inner: impl FnOnce(&mut Self)) {
        if !matches!(class, Class::Relation | Class::Binary) {
            return inner(self);
        }
        self.open("m:box");
        self.pr("m:boxPr", &[("m:opEmu", "1")]);
        self.open("m:e");
        inner(self);
        self.close();
        self.close();
    }

    fn table(&mut self, t: &Table, display: bool) {
        // PowerPoint forgets how the columns of a matrix are aligned, so
        // such that are not in the middle are lines aligned at places.
        let align = |i: usize| t.align.get(i).or(t.align.last());
        if !t.lines && t.align.iter().any(|a| *a != ColumnAlign::Center) {
            self.open("m:eqArr");
            self.pr("m:eqArrPr", &[]);
            for row in &t.rows {
                if row.iter().all(is_nothing) {
                    self.empty("m:e");
                    continue;
                }
                self.open("m:e");
                for (i, cell) in row.iter().enumerate() {
                    if i > 0 {
                        self.mark();
                        self.space(1.0);
                    }
                    let right = align(i) == Some(&ColumnAlign::Right);
                    if !right {
                        self.mark();
                    }
                    self.row(&items(cell), t.size == Some(Size::Display));
                    if right {
                        self.mark();
                    }
                }
                self.close();
            }
            self.close();
            return;
        }
        // Lines that are aligned with each other.
        if t.lines && t.rows.iter().any(|row| row.len() > 1) {
            self.open("m:eqArr");
            self.pr("m:eqArrPr", &[]);
            for row in &t.rows {
                if row.iter().all(is_nothing) {
                    self.empty("m:e");
                    continue;
                }
                self.open("m:e");
                for (i, cell) in row.iter().enumerate() {
                    if i > 0 {
                        self.mark();
                    }
                    self.row(&items(cell), display);
                }
                self.close();
            }
            self.close();
            return;
        }
        let columns = t.rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
        self.open("m:m");
        self.open("m:mPr");
        self.val("m:plcHide", "1");
        self.open("m:mcs");
        self.open("m:mc");
        self.open("m:mcPr");
        self.val("m:count", &columns.to_string());
        self.val("m:mcJc", "center");
        self.close();
        self.close();
        self.close();
        self.control();
        self.close();
        for row in &t.rows {
            self.open("m:mr");
            for i in 0..columns {
                match row.get(i).filter(|c| !is_nothing(c)) {
                    Some(cell) => {
                        let display = display && t.lines || t.size == Some(Size::Display);
                        self.parts("m:e", &items(cell), display);
                    }
                    None => self.empty("m:e"),
                }
            }
            self.close();
        }
        self.close();
    }

    fn one(&mut self, m: &Math, display: bool) {
        match m {
            Math::Row(_) => self.row(&items(m), display),
            Math::Group(b) => self.row(&items(b), display),
            Math::Symbol(c, _, v, _) => self.sign(*c, *v),
            Math::Text(s, style) => {
                // Spaces at the ends are kept by those that do not break.
                let text = Look {
                    text: Some(*style),
                    math_font: self.small,
                    ..Look::default()
                };
                self.put(&s.replace(' ', "\u{A0}").replace('&', "＆"), text);
            }
            Math::Operator(name, _, v) => {
                for c in name.chars() {
                    let v = Variant {
                        italic: Some(false),
                        ..*v
                    };
                    self.sign(c, v);
                }
            }
            Math::Space(w, points) => {
                self.space(if *points { w / self.size.max(1.0) } else { *w });
            }
            Math::Fraction {
                above,
                below,
                line,
                size,
                brackets,
            } => {
                if *brackets {
                    self.open("m:d");
                    self.pr("m:dPr", &[]);
                    self.open("m:e");
                }
                let display = match size {
                    Some(s) => *s == Size::Display,
                    None => display,
                };
                self.open("m:f");
                let kind = [("m:type", "noBar")];
                self.pr("m:fPr", if *line { &[] } else { &kind });
                let outer = self.small;
                self.small |= !display;
                for (tag, m) in [("m:num", above), ("m:den", below)] {
                    if is_nothing(m) {
                        self.empty(tag);
                    } else {
                        self.part(tag, m, false);
                    }
                }
                self.close();
                self.small = outer;
                if *brackets {
                    self.close();
                    self.close();
                }
            }
            Math::Root { body, index } => {
                self.open("m:rad");
                let hide = [("m:degHide", "1")];
                self.pr("m:radPr", if index.is_some() { &[] } else { &hide });
                match index {
                    Some(i) => self.part("m:deg", i, false),
                    None => {
                        self.open("m:deg");
                        self.close();
                    }
                }
                self.part("m:e", body, display);
                self.close();
            }
            Math::Scripts { base, below, above } => {
                let (base, below, above) = (bare(base), below.as_deref(), above.as_deref());
                let inner = |o: &mut Self| {
                    if is_nothing(base) {
                        o.put(NOTHING, Look::default());
                    } else {
                        o.one(base, display);
                    }
                };
                if takes_limits(base, display) {
                    let brace = matches!(
                        base,
                        Math::Accent {
                            below: true,
                            brace: true,
                            ..
                        }
                    );
                    self.limited(below, above, brace, inner);
                } else {
                    self.scripted(below, above, inner);
                }
            }
            Math::Accent {
                base,
                mark,
                below,
                brace,
                ..
            } => {
                let mark = mark.encode_utf8(&mut [0; 4]).to_owned();
                if *brace || *below {
                    let place = if *below { "bot" } else { "top" };
                    // The line the brace belongs to stays where it is.
                    let line = if *below { "top" } else { "bot" };
                    let mark = match mark.as_str() {
                        "\u{20ef}" => "→",
                        "\u{20ee}" => "←",
                        m => m,
                    };
                    self.open("m:groupChr");
                    self.pr(
                        "m:groupChrPr",
                        &[("m:chr", mark), ("m:pos", place), ("m:vertJc", line)],
                    );
                } else {
                    self.open("m:acc");
                    self.pr("m:accPr", &[("m:chr", &mark)]);
                }
                self.part("m:e", base, display);
                self.close();
            }
            Math::Line(base, over) => {
                self.open("m:bar");
                self.pr("m:barPr", &[("m:pos", if *over { "top" } else { "bot" })]);
                self.part("m:e", base, display);
                self.close();
            }
            Math::Fenced {
                open,
                parts,
                bars,
                close,
            } => {
                // One kind of bar parts them all; others stay as signs.
                let first = bars.first().copied().flatten();
                let rows: Vec<Vec<&Math>> = parts.iter().map(items).collect();
                if bars.iter().all(|b| *b == first) {
                    let rows: Vec<&[&Math]> = rows.iter().map(Vec::as_slice).collect();
                    self.fence(*open, *close, first, &rows, display);
                    return;
                }
                let signs: Vec<Math> = bars
                    .iter()
                    .map(|b| {
                        b.map_or(Math::Row(Vec::new()), |c| {
                            Math::Symbol(
                                c,
                                Class::Relation,
                                Variant::default(),
                                super::Limits::Never,
                            )
                        })
                    })
                    .collect();
                let mut all: Vec<&Math> = Vec::new();
                for (i, row) in rows.iter().enumerate() {
                    if i > 0 {
                        all.extend(signs.get(i - 1));
                    }
                    all.extend(row);
                }
                self.fence(*open, *close, None, &[&all], display);
            }
            Math::Sized(c, scale, _) => self.put(
                c.encode_utf8(&mut [0; 4]),
                Look {
                    scale: Some(*scale),
                    ..Look::default()
                },
            ),
            Math::Arrow { mark, above, below } => {
                let mark = mark.encode_utf8(&mut [0; 4]).to_owned();
                self.boxed(Class::Relation, |o| {
                    o.limited(below.as_deref(), None, false, |o| {
                        o.open("m:groupChr");
                        o.pr("m:groupChrPr", &[("m:chr", &mark), ("m:vertJc", "bot")]);
                        // The arrow is as long as what stands on it.
                        o.open("m:e");
                        o.space(0.5);
                        if is_nothing(above) {
                            o.space(0.5);
                        } else {
                            o.row(&items(above), false);
                        }
                        o.space(0.5);
                        o.close();
                        o.close();
                    });
                });
            }
            Math::Stack {
                base,
                above,
                below,
                class,
            } => {
                self.boxed(*class, |o| {
                    o.limited(below.as_deref(), above.as_deref(), false, |o| {
                        o.row(&items(bare(base)), display);
                    });
                });
            }
            Math::Table(t) => {
                if t.open.is_none() && t.close.is_none() {
                    return self.table(t, display);
                }
                let whole = Math::Table(Table {
                    open: None,
                    close: None,
                    ..t.clone()
                });
                self.fence(t.open, t.close, None, &[&[&whole]], display);
            }
            Math::Class(b, class, _) => {
                let plain = matches!(bare(b), Math::Symbol(..));
                let class = if plain { Class::Normal } else { *class };
                self.boxed(class, |o| o.row(&items(bare(b)), display));
            }
            // PowerPoint chooses the sizes; what follows from them is kept.
            Math::Size(b, size) => self.row(&items(b), *size == Size::Display),
            Math::Color(b, color) => {
                let outer = self.color.replace(*color);
                self.row(&items(b), display);
                self.color = outer;
            }
            Math::Cancel(b, up, down) => {
                let mut values = HIDDEN.to_vec();
                if *up {
                    values.push(("m:strikeBLTR", "1"));
                }
                if *down {
                    values.push(("m:strikeTLBR", "1"));
                }
                self.open("m:borderBox");
                self.pr("m:borderBoxPr", &values);
                self.part("m:e", b, display);
                self.close();
            }
            Math::Boxed(b) => {
                self.open("m:borderBox");
                self.pr("m:borderBoxPr", &[]);
                self.part("m:e", b, display);
                self.close();
            }
            Math::Phantom(b, wide, high) => {
                let mut values = vec![("m:show", "0")];
                if !wide {
                    values.push(("m:zeroWid", "1"));
                }
                if !high {
                    values.extend([("m:zeroAsc", "1"), ("m:zeroDesc", "1")]);
                }
                self.phantom(&values, b, display);
            }
            Math::Smash(b, top, bottom) => {
                let mut values = vec![("m:show", "1")];
                if *top {
                    values.push(("m:zeroAsc", "1"));
                }
                if *bottom {
                    values.push(("m:zeroDesc", "1"));
                }
                self.phantom(&values, b, display);
            }
        }
    }

    fn phantom(&mut self, values: &[(&str, &str)], b: &Math, display: bool) {
        self.open("m:phant");
        self.pr("m:phantPr", values);
        self.part("m:e", b, display);
        self.close();
    }
}

const HIDDEN: [(&str, &str); 4] = [
    ("m:hideTop", "1"),
    ("m:hideBot", "1"),
    ("m:hideLeft", "1"),
    ("m:hideRight", "1"),
];
