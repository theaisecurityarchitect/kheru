//! The 48 looks of a chart PowerPoint has by number (`c:style`). They say
//! what is not said about a series, a line or the ground. Measured on
//! pictures PowerPoint drew of all of them.

use kheru_ooxml::{Element, ns};

use super::val;
use crate::canvas::Rgba;
use crate::style::{Fill, Line, Look, from_linear, to_linear};

/// How light the greys of the looks without a colour are, in percent of the
/// dark colour, in the order of the series.
const GREYS: [f64; 6] = [88.5, 55.0, 78.0, 92.5, 70.0, 30.0];
const GREYS_ON_DARK: [f64; 6] = [5.0, 55.0, 78.0, 15.0, 70.0, 30.0];

/// The number of a look, from 0 on: six rows of eight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Number(u32);

fn tint([r, g, b, a]: Rgba, t: f64) -> Rgba {
    let f = |v: u8| {
        let v = to_linear(f64::from(v) / 255.0) * t + 1.0 - t;
        (from_linear(v) * 255.0).round().clamp(0.0, 255.0) as u8
    };
    [f(r), f(g), f(b), a]
}

fn shade([r, g, b, a]: Rgba, s: f64) -> Rgba {
    let f = |v: u8| {
        let v = to_linear(f64::from(v) / 255.0) * s;
        (from_linear(v) * 255.0).round().clamp(0.0, 255.0) as u8
    };
    [f(r), f(g), f(b), a]
}

/// One of several of the same colour: the first ones darker, the last ones
/// lighter.
fn spread(color: Rgba, at: usize, count: usize) -> Rgba {
    let by = 1.4 * (at as f64 + 1.0) / (count as f64 + 1.0) - 0.7;
    if by < -1.0e-9 {
        shade(color, 1.0 + by)
    } else if by > 1.0e-9 {
        tint(color, 1.0 - by.min(0.7))
    } else {
        color
    }
}

impl Number {
    pub fn of(root: &Element) -> Self {
        // Newer programs name the number twice, once in a form of their own.
        let newer = || {
            let list = root.elements().find(|e| e.local() == "AlternateContent")?;
            let choice = list.elements().find(|e| e.local() == "Choice")?;
            let style = choice.elements().find(|e| e.local() == "style")?;
            let n = style.attr("val")?.parse::<u32>().ok()?;
            n.checked_sub(100)
        };
        let n = val(root, "style")
            .and_then(|v| v.parse::<u32>().ok())
            .or_else(newer)
            .filter(|n| (1..=48).contains(n))
            .unwrap_or(2);
        Self(n - 1)
    }

    fn column(self) -> u32 {
        self.0 % 8
    }

    fn row(self) -> u32 {
        self.0 / 8
    }

    /// Light writing on a dark ground.
    pub fn dark(self) -> bool {
        self.row() == 5
    }

    fn slot(look: &Look, name: &str) -> Rgba {
        let [r, g, b] = look.slot(name).unwrap_or([90, 90, 90]);
        [r, g, b, 255]
    }

    /// The colour of the series or point with this place among so many.
    pub fn color(self, look: &Look, at: usize, count: usize) -> Rgba {
        let count = count.max(1);
        if self.column() >= 2 {
            let base = Self::slot(look, &format!("accent{}", self.column() - 1));
            return spread(base, at, count);
        }
        let base = if self.column() == 0 {
            let greys = if self.dark() { GREYS_ON_DARK } else { GREYS };
            tint(Self::slot(look, "dk1"), greys[at % 6] / 100.0)
        } else {
            Self::slot(look, &format!("accent{}", at % 6 + 1))
        };
        // With the sixth the colours begin to change, and after it they come
        // again.
        let rounds = count / 6 + 1;
        if rounds > 1 {
            spread(base, at / 6, rounds)
        } else {
            base
        }
    }

    /// What something in this colour is filled with.
    pub fn fill(self, look: &Look, color: Rgba) -> Fill {
        match look.style_fill([1, 1, 3, 3, 1, 3][self.row() as usize % 6], Some(color)) {
            Fill::None => Fill::Solid(color),
            fill => fill,
        }
    }

    /// The line around bars and slices.
    pub fn edge(self, look: &Look) -> Option<Line> {
        if self.row() != 4 || self.column() == 1 {
            return None;
        }
        let base = match self.column() {
            0 => Self::slot(look, "dk1"),
            n => Self::slot(look, &format!("accent{}", n - 1)),
        };
        look.line(&[], Some((1, Some(shade(base, 0.5)))))
    }

    /// The style of the theme for the effects of a series.
    pub fn effects(self) -> Option<u32> {
        match self.row() {
            2 => Some(2),
            3 | 5 => Some(3),
            _ => None,
        }
    }

    /// The colour axes and the lines of the grid have, and of what leads
    /// from one thing to another.
    pub fn thin(self, look: &Look) -> Option<Line> {
        look.line(&[], Some((1, Some(Self::slot(look, "tx1")))))
    }

    /// How many times as wide as a thin line the line of a series is.
    pub fn times(self) -> f64 {
        [3.0, 5.0, 5.0, 7.0, 5.0, 7.0][self.row() as usize % 6]
    }

    /// The lines of a table below a chart.
    pub fn table(self, look: &Look) -> Option<Line> {
        let color = tint(Self::slot(look, "tx1"), 0.75);
        look.line(&[], Some((1, Some(color))))
    }

    /// What lies behind a chart, and the line around it.
    pub fn ground(self, look: &Look) -> Option<(Rgba, Option<Line>)> {
        match self.row() {
            4 => Some((Self::slot(look, "bg1"), self.table(look))),
            5 => Some((Self::slot(look, "dk1"), None)),
            _ => None,
        }
    }

    /// What lies behind the plot.
    pub fn field(self, look: &Look) -> Option<Rgba> {
        match (self.row(), self.column()) {
            (4, 0 | 1) => Some(tint(Self::slot(look, "dk1"), 0.2)),
            (4, n) => Some(Self::slot(look, &format!("accent{}", n - 1))),
            (5, _) => Some(tint(Self::slot(look, "dk1"), 0.95)),
            _ => None,
        }
    }

    /// The bars between the first and the last series, where that rises and
    /// where it falls.
    pub fn up_down(self, look: &Look, up: bool) -> Rgba {
        match (self.column(), up) {
            (0 | 1, true) => tint(Self::slot(look, "dk1"), 0.05),
            (0 | 1, false) => tint(Self::slot(look, "dk1"), 0.95),
            (n, true) => tint(Self::slot(look, &format!("accent{}", n - 1)), 0.25),
            (n, false) => shade(Self::slot(look, &format!("accent{}", n - 1)), 0.25),
        }
    }
}

/// Whether one of these says which colour its text has.
pub fn colored(props: &[&Element]) -> bool {
    props.iter().any(|p| {
        let mut found = false;
        p.walk(&mut |e| found |= e.is(ns::A, "solidFill"));
        found
    })
}
