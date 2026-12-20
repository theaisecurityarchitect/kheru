//! Where lines are attached to the preset shapes.
//!
//! Made by `tools/connection-points.sh`: PowerPoint for Mac was asked which
//! point of a shape a line takes that comes from above, the right, below or
//! the left, and then where that point lies for eight sizes and places of
//! the handles. The point was looked for among the corners of the outline
//! (see `kheru_view::corners`) and the middles between two of them; only
//! what fits all eight is listed. So a point goes where a handle moves it.

use kheru_ooxml::drawing::Geometry;

/// The number of the point in PowerPoint, and which two corners it lies
/// between, across and down. 0 is the left or the top of the frame, 1 the
/// right or the bottom, and the corners of the outline follow.
type Site = Option<(u8, [u16; 2], [u16; 2])>;

/// A point lines can hold on to: its number, and where it lies as shares of
/// the frame.
pub(crate) type Hold = (u32, (f64, f64));

/// The points at the top, right, bottom and left of a preset shape of a
/// size.
pub(crate) fn of(
    preset: &str,
    handles: &[(&'static str, i64)],
    (w, h): (f64, f64),
) -> [Option<Hold>; 4] {
    let Ok(i) = SITES.binary_search_by(|(name, _)| (*name).cmp(preset)) else {
        return [None; 4];
    };
    let (w, h) = (w.max(1.0e-6), h.max(1.0e-6));
    let adjust: Vec<(String, f64)> = handles
        .iter()
        .map(|(n, v)| ((*n).to_owned(), *v as f64))
        .collect();
    let mut corners = vec![(0.0, 0.0), (w, h)];
    corners.extend(kheru_view::corners(preset, &adjust, w, h));
    SITES[i].1.map(|site| {
        let (number, across, down) = site?;
        let corner = |i: u16| corners.get(usize::from(i)).copied();
        let x = (corner(across[0])?.0 + corner(across[1])?.0) / 2.0 / w;
        let y = (corner(down[0])?.1 + corner(down[1])?.1) / 2.0 / h;
        (x.is_finite() && y.is_finite()).then_some((u32::from(number), (x, y)))
    })
}

/// The points of an outline.
pub(crate) fn of_outline(geometry: &Geometry, size: (f64, f64)) -> [Option<Hold>; 4] {
    match geometry {
        // Written by Kheru in the order of a rectangle: top, left, bottom,
        // right.
        Geometry::Custom(_, s) => [0, 3, 2, 1].map(|i: usize| {
            let (x, y) = s[i];
            Some((i as u32, (f64::from(x) / 1.0e5, f64::from(y) / 1.0e5)))
        }),
        Geometry::Preset(name, handles) => of(name, handles, size),
        Geometry::Held(_) => of("rect", &[], size),
    }
}

/// Sorted by name.
#[rustfmt::skip]
const SITES: &[(&str, [Site; 4])] = &[
    ("accentBorderCallout1", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("accentBorderCallout2", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("accentBorderCallout3", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("accentCallout1", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("accentCallout2", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("accentCallout3", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("actionButtonBackPrevious", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [6, 6])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [6, 6]))]),
    ("actionButtonBeginning", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [10, 10])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [10, 10]))]),
    ("actionButtonBlank", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("actionButtonDocument", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("actionButtonEnd", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [10, 10])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [10, 10]))]),
    ("actionButtonForwardNext", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [6, 6])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [6, 6]))]),
    ("actionButtonHelp", [Some((3, [8, 8], [0, 0])), Some((0, [1, 1], [12, 12])), Some((1, [8, 8], [1, 1])), Some((2, [0, 0], [12, 12]))]),
    ("actionButtonHome", [Some((3, [14, 14], [0, 0])), Some((0, [1, 1], [6, 6])), Some((1, [14, 14], [1, 1])), Some((2, [0, 0], [6, 6]))]),
    ("actionButtonInformation", [Some((3, [8, 8], [0, 0])), Some((0, [1, 1], [6, 6])), Some((1, [8, 8], [1, 1])), Some((2, [0, 0], [6, 6]))]),
    ("actionButtonMovie", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("actionButtonReturn", [Some((3, [8, 8], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [8, 8], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("actionButtonSound", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [14, 14])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [14, 14]))]),
    ("arc", [Some((0, [2, 2], [2, 2])), None, Some((1, [0, 1], [0, 1])), Some((1, [0, 1], [0, 1]))]),
    ("bentArrow", [Some((0, [6, 6], [0, 0])), Some((3, [1, 1], [8, 8])), Some((2, [0, 13], [1, 1])), Some((2, [0, 13], [1, 1]))]),
    ("bentUpArrow", [Some((0, [6, 6], [0, 0])), Some((5, [1, 1], [4, 4])), Some((3, [0, 8], [1, 1])), Some((2, [0, 0], [1, 2]))]),
    ("bevel", [Some((6, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((4, [0, 0], [0, 1]))]),
    ("blockArc", [Some((2, [0, 1], [0, 1])), None, Some((2, [0, 1], [0, 1])), None]),
    ("borderCallout1", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("borderCallout2", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("borderCallout3", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("bracePair", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [7, 7])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [7, 7]))]),
    ("bracketPair", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("callout1", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("callout2", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("callout3", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("can", [Some((1, [4, 4], [0, 0])), Some((4, [1, 1], [0, 1])), Some((3, [4, 4], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("chevron", [Some((0, [0, 3], [0, 0])), Some((3, [1, 1], [4, 4])), Some((2, [0, 3], [1, 1])), Some((1, [7, 7], [4, 4]))]),
    ("chord", [None, Some((0, [2, 2], [2, 2])), Some((0, [2, 2], [2, 2])), None]),
    ("circularArrow", [None, None, Some((0, [2, 3], [2, 3])), Some((0, [2, 3], [2, 3]))]),
    ("cloud", [Some((3, [0, 1], [14, 14])), Some((0, [23, 23], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [44, 44], [0, 1]))]),
    ("cloudCallout", [Some((3, [0, 1], [41, 41])), Some((2, [50, 50], [0, 1])), Some((4, [4, 4], [2, 2])), Some((0, [71, 71], [0, 1]))]),
    ("corner", [Some((3, [0, 3], [0, 0])), Some((0, [1, 1], [1, 4])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("cornerTabs", [Some((4, [3, 3], [0, 0])), Some((9, [1, 1], [4, 4])), Some((6, [3, 3], [1, 1])), Some((1, [0, 0], [4, 4]))]),
    ("cube", [Some((0, [1, 7], [0, 0])), Some((5, [1, 1], [0, 12])), Some((3, [0, 3], [1, 1])), Some((2, [0, 0], [1, 2]))]),
    ("curvedDownArrow", [None, Some((4, [16, 16], [9, 9])), Some((3, [8, 8], [1, 1])), None]),
    ("curvedLeftArrow", [Some((0, [0, 0], [0, 7])), Some((4, [1, 1], [4, 5])), Some((3, [9, 9], [16, 16])), Some((2, [0, 0], [8, 8]))]),
    ("curvedRightArrow", [Some((4, [1, 1], [0, 7])), Some((2, [1, 1], [8, 8])), Some((1, [9, 9], [16, 16])), Some((0, [0, 0], [4, 5]))]),
    ("curvedUpArrow", [Some((0, [8, 8], [0, 0])), Some((4, [16, 16], [9, 9])), None, None]),
    ("decagon", [Some((8, [5, 5], [0, 0])), Some((1, [1, 1], [2, 2])), Some((3, [4, 4], [1, 1])), Some((6, [0, 0], [2, 2]))]),
    ("diagStripe", [Some((3, [1, 3], [0, 0])), Some((3, [1, 3], [0, 0])), Some((1, [0, 0], [1, 2])), Some((1, [0, 0], [1, 2]))]),
    ("diamond", [Some((0, [2, 2], [0, 0])), Some((3, [1, 1], [3, 3])), Some((2, [2, 2], [1, 1])), Some((1, [0, 0], [3, 3]))]),
    ("dodecagon", [Some((10, [5, 5], [0, 0])), Some((1, [1, 1], [8, 8])), Some((4, [4, 4], [1, 1])), Some((7, [0, 0], [2, 2]))]),
    ("donut", [Some((0, [4, 4], [0, 0])), Some((6, [1, 1], [2, 2])), Some((4, [4, 4], [1, 1])), Some((2, [0, 0], [2, 2]))]),
    ("doubleWave", [Some((0, [9, 9], [2, 2])), Some((3, [1, 6], [0, 1])), Some((2, [4, 4], [7, 7])), Some((1, [0, 11], [0, 1]))]),
    ("downArrow", [Some((0, [5, 5], [0, 0])), Some((3, [1, 1], [3, 3])), Some((2, [5, 5], [1, 1])), Some((1, [0, 0], [3, 3]))]),
    ("downArrowCallout", [Some((0, [7, 7], [0, 0])), Some((3, [1, 1], [0, 3])), Some((2, [7, 7], [1, 1])), Some((1, [0, 0], [0, 3]))]),
    ("ellipse", [Some((0, [4, 4], [0, 0])), Some((6, [1, 1], [2, 2])), Some((4, [4, 4], [1, 1])), Some((2, [0, 0], [2, 2]))]),
    ("ellipseRibbon", [Some((0, [27, 27], [27, 27])), Some((3, [9, 9], [9, 9])), Some((2, [27, 27], [1, 1])), Some((1, [21, 21], [9, 9]))]),
    ("ellipseRibbon2", [Some((0, [27, 27], [0, 0])), Some((3, [9, 9], [9, 9])), Some((2, [27, 27], [27, 27])), Some((1, [21, 21], [9, 9]))]),
    ("flowChartAlternateProcess", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("flowChartCollate", [Some((0, [0, 1], [0, 0])), Some((1, [0, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 1], [0, 1]))]),
    ("flowChartConnector", [Some((0, [4, 4], [0, 0])), Some((6, [1, 1], [2, 2])), Some((4, [4, 4], [1, 1])), Some((2, [0, 0], [2, 2]))]),
    ("flowChartDecision", [Some((0, [2, 2], [0, 0])), Some((3, [1, 1], [3, 3])), Some((2, [2, 2], [1, 1])), Some((1, [0, 0], [3, 3]))]),
    ("flowChartDelay", [Some((0, [3, 3], [0, 0])), Some((3, [1, 1], [5, 5])), Some((2, [3, 3], [1, 1])), Some((1, [0, 0], [5, 5]))]),
    ("flowChartDisplay", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [2, 2])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [2, 2]))]),
    ("flowChartDocument", [Some((0, [5, 5], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [5, 5], [6, 6])), Some((1, [0, 0], [0, 1]))]),
    ("flowChartExtract", [Some((0, [2, 2], [0, 0])), Some((3, [1, 2], [0, 1])), Some((2, [2, 2], [1, 1])), Some((1, [0, 2], [0, 1]))]),
    ("flowChartInputOutput", [Some((1, [0, 1], [0, 0])), Some((5, [1, 4], [0, 1])), Some((4, [0, 1], [1, 1])), Some((2, [0, 2], [0, 1]))]),
    ("flowChartInternalStorage", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("flowChartMagneticDisk", [Some((1, [4, 4], [0, 0])), Some((4, [1, 1], [0, 1])), Some((3, [4, 4], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("flowChartMagneticDrum", [Some((0, [0, 1], [0, 0])), Some((4, [1, 1], [5, 5])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [5, 5]))]),
    ("flowChartMagneticTape", [Some((0, [2, 2], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [2, 2], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("flowChartManualInput", [Some((0, [0, 1], [0, 2])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("flowChartManualOperation", [Some((0, [0, 1], [0, 0])), Some((3, [1, 4], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 5], [0, 1]))]),
    ("flowChartMerge", [Some((0, [4, 4], [0, 0])), Some((3, [1, 4], [0, 1])), Some((2, [4, 4], [1, 1])), Some((1, [0, 4], [0, 1]))]),
    ("flowChartMultidocument", [Some((0, [1, 2], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [13, 13], [14, 14])), Some((1, [0, 0], [0, 1]))]),
    ("flowChartOfflineStorage", [Some((3, [4, 4], [0, 0])), Some((0, [1, 4], [0, 1])), Some((1, [4, 4], [1, 1])), Some((2, [0, 4], [0, 1]))]),
    ("flowChartOffpageConnector", [Some((0, [5, 5], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [5, 5], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("flowChartOnlineStorage", [Some((0, [0, 1], [0, 0])), Some((3, [5, 5], [5, 5])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [5, 5]))]),
    ("flowChartOr", [Some((0, [4, 4], [0, 0])), Some((6, [1, 1], [2, 2])), Some((4, [4, 4], [1, 1])), Some((2, [0, 0], [2, 2]))]),
    ("flowChartPredefinedProcess", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("flowChartPreparation", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [4, 4])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [4, 4]))]),
    ("flowChartProcess", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("flowChartPunchedCard", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("flowChartPunchedTape", [Some((0, [3, 3], [2, 2])), Some((3, [1, 1], [0, 1])), Some((2, [3, 3], [5, 5])), Some((1, [0, 0], [0, 1]))]),
    ("flowChartSort", [Some((0, [2, 2], [0, 0])), Some((3, [1, 1], [3, 3])), Some((2, [2, 2], [1, 1])), Some((1, [0, 0], [3, 3]))]),
    ("flowChartSummingJunction", [Some((0, [4, 4], [0, 0])), Some((6, [1, 1], [2, 2])), Some((4, [4, 4], [1, 1])), Some((2, [0, 0], [2, 2]))]),
    ("flowChartTerminator", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("foldedCorner", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("frame", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("gear9", [Some((8, [30, 30], [3, 3])), Some((1, [15, 16], [15, 16])), Some((3, [27, 28], [27, 28])), Some((6, [0, 0], [15, 16]))]),
    ("halfFrame", [Some((3, [0, 1], [0, 0])), Some((0, [1, 4], [0, 4])), Some((1, [0, 5], [1, 6])), Some((2, [0, 0], [0, 1]))]),
    ("heart", [Some((0, [2, 2], [2, 2])), Some((0, [2, 2], [2, 2])), Some((1, [2, 2], [1, 1])), Some((0, [2, 2], [2, 2]))]),
    ("heptagon", [Some((6, [2, 2], [0, 0])), Some((1, [1, 1], [4, 4])), Some((2, [5, 5], [1, 1])), Some((4, [0, 0], [4, 4]))]),
    ("hexagon", [Some((4, [2, 2], [0, 0])), Some((0, [1, 1], [4, 4])), Some((1, [3, 3], [1, 1])), Some((3, [0, 0], [4, 4]))]),
    ("homePlate", [Some((0, [0, 3], [0, 0])), Some((3, [1, 1], [4, 4])), Some((2, [0, 3], [1, 1])), Some((1, [0, 0], [4, 4]))]),
    ("horizontalScroll", [Some((0, [0, 1], [3, 3])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [23, 23])), Some((1, [0, 0], [0, 1]))]),
    ("irregularSeal1", [Some((0, [3, 3], [0, 0])), Some((3, [1, 1], [9, 9])), Some((2, [15, 15], [1, 1])), Some((1, [0, 0], [21, 21]))]),
    ("irregularSeal2", [Some((0, [29, 29], [29, 29])), Some((3, [1, 1], [7, 7])), Some((2, [15, 15], [15, 15])), Some((1, [0, 0], [23, 23]))]),
    ("leftArrow", [Some((0, [3, 3], [0, 0])), Some((3, [1, 1], [5, 5])), Some((2, [3, 3], [1, 1])), Some((1, [0, 0], [5, 5]))]),
    ("leftArrowCallout", [Some((0, [1, 3], [0, 0])), Some((3, [1, 1], [7, 7])), Some((2, [1, 3], [1, 1])), Some((1, [0, 0], [7, 7]))]),
    ("leftBrace", [Some((0, [1, 1], [0, 0])), Some((0, [1, 1], [0, 0])), Some((2, [1, 1], [1, 1])), Some((1, [0, 0], [7, 7]))]),
    ("leftBracket", [Some((0, [1, 1], [0, 0])), Some((0, [1, 1], [0, 0])), Some((2, [1, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("leftCircularArrow", [Some((0, [2, 3], [2, 3])), None, None, Some((0, [2, 3], [2, 3]))]),
    ("leftRightArrow", [Some((0, [5, 5], [0, 0])), Some((7, [1, 1], [2, 2])), Some((4, [3, 3], [1, 1])), Some((3, [0, 0], [2, 2]))]),
    ("leftRightArrowCallout", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [2, 2])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [2, 2]))]),
    ("leftRightRibbon", [Some((4, [3, 3], [0, 0])), Some((0, [1, 1], [16, 16])), Some((1, [14, 14], [1, 1])), Some((3, [0, 0], [2, 2]))]),
    ("leftRightUpArrow", [Some((0, [8, 8], [0, 0])), Some((3, [1, 1], [2, 2])), Some((2, [8, 8], [16, 16])), Some((1, [0, 0], [2, 2]))]),
    ("leftUpArrow", [Some((0, [8, 8], [0, 0])), Some((7, [1, 1], [6, 6])), Some((4, [3, 3], [1, 1])), Some((3, [0, 0], [2, 2]))]),
    ("lightningBolt", [Some((0, [2, 2], [0, 0])), Some((4, [1, 1], [1, 1])), Some((4, [1, 1], [1, 1])), Some((1, [0, 0], [12, 12]))]),
    ("mathDivide", [Some((3, [8, 8], [8, 8])), Some((0, [3, 3], [0, 1])), Some((1, [8, 8], [21, 21])), Some((2, [2, 2], [0, 1]))]),
    ("mathEqual", [Some((5, [0, 1], [2, 2])), Some((0, [3, 3], [2, 4])), Some((2, [0, 1], [8, 8])), Some((3, [2, 2], [2, 4]))]),
    ("mathMinus", [Some((3, [0, 1], [2, 2])), Some((0, [3, 3], [0, 1])), Some((1, [0, 1], [4, 4])), Some((2, [2, 2], [0, 1]))]),
    ("mathMultiply", [Some((0, [5, 6], [8, 9])), Some((1, [2, 3], [8, 9])), Some((2, [2, 3], [2, 3])), Some((0, [5, 6], [8, 9]))]),
    ("mathNotEqual", [Some((5, [4, 5], [4, 5])), None, Some((2, [14, 15], [14, 15])), None]),
    ("mathPlus", [Some((3, [0, 1], [2, 2])), Some((0, [5, 5], [0, 1])), Some((1, [0, 1], [8, 8])), Some((2, [11, 11], [0, 1]))]),
    ("moon", [Some((0, [1, 1], [0, 0])), Some((0, [1, 1], [0, 0])), Some((2, [1, 1], [1, 1])), Some((1, [0, 0], [4, 4]))]),
    ("noSmoking", [Some((0, [4, 4], [0, 0])), Some((6, [1, 1], [2, 2])), Some((4, [4, 4], [1, 1])), Some((2, [0, 0], [2, 2]))]),
    ("nonIsoscelesTrapezoid", [Some((3, [0, 1], [0, 0])), Some((0, [1, 3], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 2], [0, 1]))]),
    ("notchedRightArrow", [Some((0, [3, 3], [0, 0])), Some((3, [1, 1], [5, 5])), Some((2, [3, 3], [1, 1])), Some((1, [9, 9], [5, 5]))]),
    ("octagon", [Some((6, [3, 3], [0, 0])), Some((0, [1, 1], [2, 2])), Some((2, [4, 4], [1, 1])), Some((4, [0, 0], [6, 6]))]),
    ("parallelogram", [Some((0, [0, 1], [0, 0])), Some((2, [1, 4], [0, 1])), Some((4, [0, 1], [1, 1])), Some((5, [0, 2], [0, 1]))]),
    ("pentagon", [Some((0, [2, 2], [0, 0])), Some((5, [1, 1], [3, 3])), Some((3, [2, 2], [1, 1])), Some((1, [0, 0], [3, 3]))]),
    ("pie", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("pieWedge", [Some((0, [1, 1], [0, 1])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((1, [0, 1], [1, 1]))]),
    ("plaque", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("plaqueTabs", [Some((4, [3, 3], [0, 0])), Some((9, [1, 1], [5, 5])), Some((6, [3, 3], [1, 1])), Some((1, [0, 0], [5, 5]))]),
    ("plus", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("quadArrow", [Some((0, [2, 2], [0, 0])), Some((3, [1, 1], [10, 10])), Some((2, [2, 2], [1, 1])), Some((1, [0, 0], [10, 10]))]),
    ("quadArrowCallout", [Some((0, [2, 2], [0, 0])), Some((3, [1, 1], [10, 10])), Some((2, [2, 2], [1, 1])), Some((1, [0, 0], [10, 10]))]),
    ("rect", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("ribbon", [Some((0, [0, 1], [13, 13])), Some((3, [11, 11], [11, 11])), Some((2, [0, 1], [1, 1])), Some((1, [31, 31], [11, 11]))]),
    ("ribbon2", [Some((0, [0, 1], [0, 0])), Some((3, [11, 11], [11, 11])), Some((2, [0, 1], [13, 13])), Some((1, [31, 31], [11, 11]))]),
    ("rightArrow", [Some((0, [3, 3], [0, 0])), Some((3, [1, 1], [5, 5])), Some((2, [3, 3], [1, 1])), Some((1, [0, 0], [5, 5]))]),
    ("rightArrowCallout", [Some((0, [0, 3], [0, 0])), Some((3, [1, 1], [7, 7])), Some((2, [0, 3], [1, 1])), Some((1, [0, 0], [7, 7]))]),
    ("rightBrace", [Some((0, [0, 0], [0, 0])), Some((1, [1, 1], [7, 7])), Some((2, [0, 0], [1, 1])), Some((0, [0, 0], [0, 0]))]),
    ("rightBracket", [Some((0, [0, 0], [0, 0])), Some((2, [1, 1], [0, 1])), Some((1, [0, 0], [1, 1])), Some((0, [0, 0], [0, 0]))]),
    ("round1Rect", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("round2DiagRect", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("round2SameRect", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("roundRect", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("rtTriangle", [Some((0, [0, 0], [0, 0])), Some((4, [1, 1], [1, 1])), Some((3, [0, 1], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("smileyFace", [Some((0, [4, 4], [0, 0])), Some((6, [1, 1], [2, 2])), Some((4, [4, 4], [1, 1])), Some((2, [0, 0], [2, 2]))]),
    ("snip1Rect", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("snip2DiagRect", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("snip2SameRect", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("snipRoundRect", [Some((3, [0, 1], [0, 0])), Some((0, [1, 1], [0, 1])), Some((1, [0, 1], [1, 1])), Some((2, [0, 0], [0, 1]))]),
    ("squareTabs", [Some((6, [3, 3], [0, 0])), Some((11, [1, 1], [4, 4])), Some((8, [3, 3], [1, 1])), Some((1, [0, 0], [4, 4]))]),
    ("star10", [Some((8, [2, 2], [0, 0])), Some((0, [1, 1], [6, 6])), Some((3, [2, 2], [1, 1])), Some((5, [0, 0], [8, 8]))]),
    ("star12", [Some((10, [2, 2], [0, 0])), Some((1, [1, 1], [8, 8])), Some((4, [2, 2], [1, 1])), Some((7, [0, 0], [8, 8]))]),
    ("star16", [Some((14, [2, 2], [0, 0])), Some((2, [1, 1], [10, 10])), Some((6, [2, 2], [1, 1])), Some((10, [0, 0], [10, 10]))]),
    ("star24", [Some((0, [2, 2], [0, 0])), Some((3, [1, 1], [14, 14])), Some((2, [2, 2], [1, 1])), Some((1, [0, 0], [14, 14]))]),
    ("star32", [Some((0, [2, 2], [0, 0])), Some((3, [1, 1], [18, 18])), Some((2, [2, 2], [1, 1])), Some((1, [0, 0], [18, 18]))]),
    ("star4", [Some((0, [2, 2], [0, 0])), Some((3, [1, 1], [4, 4])), Some((2, [2, 2], [1, 1])), Some((1, [0, 0], [4, 4]))]),
    ("star5", [Some((0, [2, 2], [0, 0])), Some((4, [1, 1], [4, 4])), Some((2, [8, 8], [1, 1])), Some((1, [0, 0], [4, 4]))]),
    ("star6", [Some((5, [2, 2], [0, 0])), Some((0, [1, 1], [4, 4])), Some((2, [2, 2], [1, 1])), Some((3, [0, 0], [6, 6]))]),
    ("star7", [Some((6, [2, 2], [0, 0])), Some((1, [1, 1], [6, 6])), Some((2, [8, 8], [1, 1])), Some((4, [0, 0], [6, 6]))]),
    ("star8", [Some((6, [2, 2], [0, 0])), Some((0, [1, 1], [6, 6])), Some((2, [2, 2], [1, 1])), Some((4, [0, 0], [6, 6]))]),
    ("stripedRightArrow", [Some((0, [11, 11], [0, 0])), Some((3, [1, 1], [13, 13])), Some((2, [11, 11], [1, 1])), Some((1, [0, 0], [13, 13]))]),
    ("sun", [Some((0, [8, 8], [0, 0])), Some((3, [1, 1], [2, 2])), Some((2, [8, 8], [1, 1])), Some((1, [0, 0], [2, 2]))]),
    ("swooshArrow", [Some((1, [5, 5], [0, 0])), Some((2, [1, 1], [6, 6])), Some((0, [0, 0], [1, 1])), Some((0, [0, 0], [1, 1]))]),
    ("teardrop", [Some((6, [4, 4], [0, 0])), Some((0, [1, 1], [2, 2])), Some((2, [4, 4], [1, 1])), Some((4, [0, 0], [2, 2]))]),
    ("trapezoid", [Some((0, [0, 1], [0, 0])), Some((3, [1, 3], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [0, 2], [0, 1]))]),
    ("triangle", [Some((0, [2, 2], [0, 0])), Some((4, [1, 1], [1, 1])), Some((3, [2, 2], [1, 1])), Some((2, [0, 0], [1, 1]))]),
    ("upArrow", [Some((0, [5, 5], [0, 0])), Some((3, [1, 1], [3, 3])), Some((2, [5, 5], [1, 1])), Some((1, [0, 0], [3, 3]))]),
    ("upArrowCallout", [Some((0, [7, 7], [0, 0])), Some((3, [1, 1], [3, 3])), Some((2, [7, 7], [1, 1])), Some((1, [0, 0], [3, 3]))]),
    ("upDownArrow", [Some((0, [2, 2], [0, 0])), Some((5, [1, 1], [5, 5])), Some((4, [2, 2], [1, 1])), Some((1, [0, 0], [3, 3]))]),
    ("upDownArrowCallout", [Some((0, [2, 2], [0, 0])), Some((3, [1, 1], [0, 1])), Some((2, [2, 2], [1, 1])), Some((1, [0, 0], [0, 1]))]),
    ("uturnArrow", [Some((3, [0, 8], [0, 0])), Some((2, [1, 1], [9, 9])), Some((4, [0, 19], [1, 1])), Some((4, [0, 19], [1, 1]))]),
    ("verticalScroll", [Some((0, [0, 1], [0, 0])), Some((3, [23, 23], [0, 1])), Some((2, [0, 1], [1, 1])), Some((1, [3, 3], [0, 1]))]),
    ("wave", [Some((0, [3, 3], [2, 2])), Some((3, [4, 5], [0, 1])), Some((2, [6, 6], [5, 5])), Some((1, [2, 7], [0, 1]))]),
    ("wedgeEllipseCallout", [Some((0, [0, 1], [0, 0])), Some((6, [1, 1], [0, 1])), None, Some((2, [0, 0], [0, 1]))]),
    ("wedgeRectCallout", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((4, [8, 8], [8, 8])), Some((1, [0, 0], [0, 1]))]),
    ("wedgeRoundRectCallout", [Some((0, [0, 1], [0, 0])), Some((3, [1, 1], [0, 1])), Some((4, [12, 12], [12, 12])), Some((1, [0, 0], [0, 1]))]),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn near(hold: Option<Hold>, number: u32, x: f64, y: f64) -> bool {
        hold.is_some_and(|(n, p)| n == number && (p.0 - x).abs() < 0.005 && (p.1 - y).abs() < 0.005)
    }

    #[test]
    fn the_table_is_sorted_and_whole() {
        assert!(SITES.windows(2).all(|w| w[0].0 < w[1].0));
        for (name, sites) in SITES {
            assert!(kheru_ooxml::drawing::preset(name).is_some(), "{name}");
            let found = of(name, &[], (200.0, 130.0));
            for (site, hold) in sites.iter().zip(found) {
                assert_eq!(site.is_some(), hold.is_some(), "{name}");
            }
        }
    }

    #[test]
    fn points_go_where_the_handles_move_them() {
        let rect = of("rect", &[], (200.0, 100.0));
        assert!(near(rect[0], 0, 0.5, 0.0) && near(rect[1], 3, 1.0, 0.5));
        // The notch of a chevron.
        let left = |v| of("chevron", &[("adj", v)], (200.0, 100.0))[3];
        assert!(near(left(50_000), 1, 0.25, 0.5), "{:?}", left(50_000));
        assert!(near(left(80_000), 1, 0.4, 0.5));
        // The tip of a triangle.
        let top = of("triangle", &[("adj", 20_000)], (200.0, 100.0))[0];
        assert!(near(top, 0, 0.2, 0.0), "{top:?}");
        // Numbers no outline can have do no harm.
        of("chevron", &[("adj", i64::MAX)], (f64::NAN, 0.0));
    }
}
