//! The handles of the preset shapes: what can be changed about a shape, such
//! as how far the head of an arrow reaches.
//!
//! The handles and their usual values were read out of PowerPoint for Mac,
//! which says them for every shape. It says 340.96 degrees for the head of
//! `leftCircularArrow`, where only -19.04 gives the shape it draws.

use Handle::{Angle, Share};

/// A handle of a shape, with its usual value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Handle {
    /// A share, mostly of the shorter side: 0.5 is half of it.
    Share(f64),
    /// An angle in degrees, clockwise, 0 to the right.
    Angle(f64),
}

impl Handle {
    /// The number a file holds for a value of this handle.
    pub fn stored(self, value: f64) -> i64 {
        let by = match self {
            Share(_) => 100_000.0,
            Angle(_) => 60_000.0,
        };
        (value * by).round().clamp(-21_600_000.0, 21_600_000.0) as i64
    }
}

/// The handles of a shape in their order; none if it has no handles.
pub fn of(preset: &str) -> &'static [Handle] {
    HANDLES
        .binary_search_by(|(name, _)| (*name).cmp(preset))
        .map_or(&[], |i| HANDLES[i].1)
}

/// The name a file calls a handle by.
pub fn name(preset: &str, index: usize) -> &'static str {
    const NAMES: [&str; 8] = [
        "adj1", "adj2", "adj3", "adj4", "adj5", "adj6", "adj7", "adj8",
    ];
    if of(preset).len() == 1 && !NUMBERED.contains(&preset) {
        return "adj";
    }
    NAMES.get(index).copied().unwrap_or("adj")
}

/// What a file says about a shape besides its handles, when it names them at
/// all: how much the points of a star reach beyond a circle. PowerPoint
/// wants the list whole; it cannot export slides with a part of it.
pub fn fixed(preset: &str) -> &'static [(&'static str, i64)] {
    match preset {
        "star5" => &[("hf", 105_146), ("vf", 110_557)],
        "star6" => &[("hf", 115_470)],
        "star7" => &[("hf", 102_572), ("vf", 105_210)],
        "star10" => &[("hf", 105_146)],
        "hexagon" => &[("vf", 115_470)],
        _ => &[],
    }
}

/// Shapes with one handle that is called by a number all the same.
const NUMBERED: &[&str] = &[
    "bentConnector3",
    "curvedConnector3",
    "frame",
    "mathMinus",
    "mathMultiply",
    "mathPlus",
];

const HANDLES: &[(&str, &[Handle])] = &[
    (
        "accentBorderCallout1",
        &[
            Share(0.1875),
            Share(-0.08333),
            Share(1.125),
            Share(-0.38333),
        ],
    ),
    (
        "accentBorderCallout2",
        &[
            Share(0.1875),
            Share(-0.08333),
            Share(0.1875),
            Share(-0.16667),
            Share(1.125),
            Share(-0.46667),
        ],
    ),
    (
        "accentBorderCallout3",
        &[
            Share(0.1875),
            Share(-0.08333),
            Share(0.1875),
            Share(-0.16667),
            Share(1.0),
            Share(-0.16667),
            Share(1.12963),
            Share(-0.08333),
        ],
    ),
    (
        "accentCallout1",
        &[
            Share(0.1875),
            Share(-0.08333),
            Share(1.125),
            Share(-0.38333),
        ],
    ),
    (
        "accentCallout2",
        &[
            Share(0.1875),
            Share(-0.08333),
            Share(0.1875),
            Share(-0.16667),
            Share(1.125),
            Share(-0.46667),
        ],
    ),
    (
        "accentCallout3",
        &[
            Share(0.1875),
            Share(-0.08333),
            Share(0.1875),
            Share(-0.16667),
            Share(1.0),
            Share(-0.16667),
            Share(1.12963),
            Share(-0.08333),
        ],
    ),
    ("arc", &[Angle(270.0), Angle(0.0)]),
    (
        "bentArrow",
        &[Share(0.25), Share(0.25), Share(0.25), Share(0.4375)],
    ),
    ("bentConnector3", &[Share(0.5)]),
    ("bentConnector4", &[Share(0.5), Share(0.5)]),
    ("bentConnector5", &[Share(0.5), Share(0.5), Share(0.5)]),
    ("bentUpArrow", &[Share(0.25), Share(0.25), Share(0.25)]),
    ("bevel", &[Share(0.125)]),
    ("blockArc", &[Angle(180.0), Angle(0.0), Share(0.25)]),
    (
        "borderCallout1",
        &[
            Share(0.1875),
            Share(-0.08333),
            Share(1.125),
            Share(-0.38333),
        ],
    ),
    (
        "borderCallout2",
        &[
            Share(0.1875),
            Share(-0.08333),
            Share(0.1875),
            Share(-0.16667),
            Share(1.125),
            Share(-0.46667),
        ],
    ),
    (
        "borderCallout3",
        &[
            Share(0.1875),
            Share(-0.08333),
            Share(0.1875),
            Share(-0.16667),
            Share(1.0),
            Share(-0.16667),
            Share(1.12963),
            Share(-0.08333),
        ],
    ),
    ("bracePair", &[Share(0.08333)]),
    ("bracketPair", &[Share(0.16667)]),
    (
        "callout1",
        &[
            Share(0.1875),
            Share(-0.08333),
            Share(1.125),
            Share(-0.38333),
        ],
    ),
    (
        "callout2",
        &[
            Share(0.1875),
            Share(-0.08333),
            Share(0.1875),
            Share(-0.16667),
            Share(1.125),
            Share(-0.46667),
        ],
    ),
    (
        "callout3",
        &[
            Share(0.1875),
            Share(-0.08333),
            Share(0.1875),
            Share(-0.16667),
            Share(1.0),
            Share(-0.16667),
            Share(1.12963),
            Share(-0.08333),
        ],
    ),
    ("can", &[Share(0.25)]),
    ("chevron", &[Share(0.5)]),
    ("chord", &[Angle(45.0), Angle(270.0)]),
    (
        "circularArrow",
        &[
            Share(0.125),
            Angle(19.04),
            Angle(340.96),
            Angle(180.0),
            Share(0.125),
        ],
    ),
    ("cloudCallout", &[Share(-0.20833), Share(0.625)]),
    ("corner", &[Share(0.5), Share(0.5)]),
    ("cube", &[Share(0.25)]),
    ("curvedConnector3", &[Share(0.5)]),
    ("curvedConnector4", &[Share(0.5), Share(0.5)]),
    ("curvedConnector5", &[Share(0.5), Share(0.5), Share(0.5)]),
    ("curvedDownArrow", &[Share(0.25), Share(0.5), Share(0.25)]),
    ("curvedLeftArrow", &[Share(0.25), Share(0.5), Share(0.25)]),
    ("curvedRightArrow", &[Share(0.25), Share(0.5), Share(0.25)]),
    ("curvedUpArrow", &[Share(0.25), Share(0.5), Share(0.25)]),
    ("diagStripe", &[Share(0.5)]),
    ("donut", &[Share(0.25)]),
    ("doubleWave", &[Share(0.0625), Share(0.0)]),
    ("downArrow", &[Share(0.5), Share(0.5)]),
    (
        "downArrowCallout",
        &[Share(0.25), Share(0.25), Share(0.25), Share(0.64977)],
    ),
    ("ellipseRibbon", &[Share(0.25), Share(0.5), Share(0.125)]),
    ("ellipseRibbon2", &[Share(0.25), Share(0.5), Share(0.125)]),
    ("foldedCorner", &[Share(0.16667)]),
    ("frame", &[Share(0.125)]),
    ("gear6", &[Share(0.15), Share(0.03526)]),
    ("gear9", &[Share(0.1), Share(0.01763)]),
    ("halfFrame", &[Share(0.33333), Share(0.33333)]),
    ("hexagon", &[Share(0.25)]),
    ("homePlate", &[Share(0.5)]),
    ("horizontalScroll", &[Share(0.125)]),
    ("leftArrow", &[Share(0.5), Share(0.5)]),
    (
        "leftArrowCallout",
        &[Share(0.25), Share(0.25), Share(0.25), Share(0.64977)],
    ),
    ("leftBrace", &[Share(0.08333), Share(0.5)]),
    ("leftBracket", &[Share(0.08333)]),
    (
        "leftCircularArrow",
        &[
            Share(0.125),
            Angle(-19.04),
            Angle(19.04),
            Angle(180.0),
            Share(0.125),
        ],
    ),
    ("leftRightArrow", &[Share(0.5), Share(0.5)]),
    (
        "leftRightArrowCallout",
        &[Share(0.25), Share(0.25), Share(0.25), Share(0.48123)],
    ),
    (
        "leftRightCircularArrow",
        &[
            Share(0.125),
            Angle(19.04),
            Angle(340.96),
            Angle(199.04),
            Share(0.125),
        ],
    ),
    ("leftRightRibbon", &[Share(0.5), Share(0.5), Share(0.16667)]),
    ("leftRightUpArrow", &[Share(0.25), Share(0.25), Share(0.25)]),
    ("leftUpArrow", &[Share(0.25), Share(0.25), Share(0.25)]),
    ("mathDivide", &[Share(0.2352), Share(0.0588), Share(0.1176)]),
    ("mathEqual", &[Share(0.2352), Share(0.1176)]),
    ("mathMinus", &[Share(0.2352)]),
    ("mathMultiply", &[Share(0.2352)]),
    (
        "mathNotEqual",
        &[Share(0.2352), Angle(110.0), Share(0.1176)],
    ),
    ("mathPlus", &[Share(0.2352)]),
    ("moon", &[Share(0.5)]),
    ("noSmoking", &[Share(0.1875)]),
    ("nonIsoscelesTrapezoid", &[Share(0.25), Share(0.25)]),
    ("notchedRightArrow", &[Share(0.5), Share(0.5)]),
    ("octagon", &[Share(0.29289)]),
    ("parallelogram", &[Share(0.25)]),
    ("pie", &[Angle(0.0), Angle(270.0)]),
    ("plaque", &[Share(0.16667)]),
    ("plus", &[Share(0.25)]),
    ("quadArrow", &[Share(0.225), Share(0.225), Share(0.225)]),
    (
        "quadArrowCallout",
        &[
            Share(0.18515),
            Share(0.18515),
            Share(0.18515),
            Share(0.48123),
        ],
    ),
    ("ribbon", &[Share(0.16667), Share(0.5)]),
    ("ribbon2", &[Share(0.16667), Share(0.5)]),
    ("rightArrow", &[Share(0.5), Share(0.5)]),
    (
        "rightArrowCallout",
        &[Share(0.25), Share(0.25), Share(0.25), Share(0.64977)],
    ),
    ("rightBrace", &[Share(0.08333), Share(0.5)]),
    ("rightBracket", &[Share(0.08333)]),
    ("round1Rect", &[Share(0.16667)]),
    ("round2DiagRect", &[Share(0.16667), Share(0.0)]),
    ("round2SameRect", &[Share(0.16667), Share(0.0)]),
    ("roundRect", &[Share(0.16667)]),
    ("smileyFace", &[Share(0.04653)]),
    ("snip1Rect", &[Share(0.16667)]),
    ("snip2DiagRect", &[Share(0.0), Share(0.16667)]),
    ("snip2SameRect", &[Share(0.16667), Share(0.0)]),
    ("snipRoundRect", &[Share(0.16667), Share(0.16667)]),
    ("star10", &[Share(0.42533)]),
    ("star12", &[Share(0.375)]),
    ("star16", &[Share(0.375)]),
    ("star24", &[Share(0.375)]),
    ("star32", &[Share(0.375)]),
    ("star4", &[Share(0.125)]),
    ("star5", &[Share(0.19098)]),
    ("star6", &[Share(0.28868)]),
    ("star7", &[Share(0.34601)]),
    ("star8", &[Share(0.375)]),
    ("stripedRightArrow", &[Share(0.5), Share(0.5)]),
    ("sun", &[Share(0.25)]),
    ("swooshArrow", &[Share(0.25), Share(0.16667)]),
    ("teardrop", &[Share(1.0)]),
    ("trapezoid", &[Share(0.25)]),
    ("triangle", &[Share(0.5)]),
    ("upArrow", &[Share(0.5), Share(0.5)]),
    (
        "upArrowCallout",
        &[Share(0.25), Share(0.25), Share(0.25), Share(0.64977)],
    ),
    ("upDownArrow", &[Share(0.5), Share(0.5)]),
    (
        "upDownArrowCallout",
        &[Share(0.25), Share(0.25), Share(0.25), Share(0.48123)],
    ),
    (
        "uturnArrow",
        &[
            Share(0.25),
            Share(0.25),
            Share(0.25),
            Share(0.4375),
            Share(0.75),
        ],
    ),
    ("verticalScroll", &[Share(0.125)]),
    ("wave", &[Share(0.125), Share(0.0)]),
    ("wedgeEllipseCallout", &[Share(-0.20833), Share(0.625)]),
    ("wedgeRectCallout", &[Share(-0.20833), Share(0.625)]),
    (
        "wedgeRoundRectCallout",
        &[Share(-0.20833), Share(0.625), Share(0.16667)],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_sorted_and_names_presets() {
        assert!(HANDLES.is_sorted_by(|a, b| a.0 < b.0));
        for (name, _) in HANDLES {
            assert!(crate::drawing::PRESETS.contains(name), "{name}");
        }
        assert_eq!(name("roundRect", 0), "adj");
        assert_eq!(name("rightArrow", 1), "adj2");
        assert_eq!(Angle(0.0).stored(270.0), 16_200_000);
    }
}
