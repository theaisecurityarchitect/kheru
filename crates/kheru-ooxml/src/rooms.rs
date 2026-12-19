//! The room a preset shape leaves for its text: PowerPoint keeps the text of
//! a triangle out of its corners. Measured in PowerPoint for Mac for every
//! shape at three sizes and settings of its handles (`tools/text-rooms.sh`).

use std::f64::consts::FRAC_1_SQRT_2;

/// The room for text, from the top left corner of the shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// How far a round corner reaches into the room, as a share of its radius.
const ROUND: f64 = 1.0 - FRAC_1_SQRT_2;

/// The point of an ellipse about 0 one sees at an angle in degrees.
fn on(rx: f64, ry: f64, degrees: f64) -> (f64, f64) {
    let (s, c) = degrees.to_radians().sin_cos();
    let t = (rx * s).atan2(ry * c);
    (rx * t.cos(), ry * t.sin())
}

/// The room in a preset shape of a size. `handle` says where a handle stands
/// by its name, as the file writes it, if the file says so.
pub fn room(preset: &str, handle: &dyn Fn(&str) -> Option<f64>, w: f64, h: f64) -> Room {
    let ss = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let adj = |n: &str, usual: f64| {
        let v = handle(n).filter(|v| v.is_finite());
        v.map_or(usual, |v| v / 100_000.0).clamp(-100.0, 100.0)
    };
    // As above, between 0 and a most.
    let up_to = |n: &str, usual: f64, most: f64| adj(n, usual).clamp(0.0, most);
    let angle = |n: &str, usual: f64| {
        let v = handle(n).filter(|v| v.is_finite());
        v.map_or(usual, |v| v / 60_000.0).clamp(0.0, 359.999)
    };
    let room = |left: f64, top: f64, right: f64, bottom: f64| Room {
        left,
        top,
        right,
        bottom,
    };
    // As much off at both sides.
    let inset = |x: f64, y: f64| room(x, y, w - x, h - y);
    // Shares of the width and the height.
    let share = |l: f64, t: f64, r: f64, b: f64| room(w * l, h * t, w * r, h * b);
    // About the middle of an ellipse, as shares of its half axes.
    let round = |x: f64, y: f64| inset(cx * (1.0 - x), cy * (1.0 - y));
    let found = match preset {
        "ellipse"
        | "chord"
        | "donut"
        | "pie"
        | "noSmoking"
        | "smileyFace"
        | "teardrop"
        | "flowChartConnector"
        | "flowChartOr"
        | "flowChartSummingJunction"
        | "flowChartMagneticTape"
        | "wedgeEllipseCallout" => round(FRAC_1_SQRT_2, FRAC_1_SQRT_2),
        "arc" | "blockArc" => {
            let (from, to, band) = if preset == "arc" {
                (angle("adj1", 270.0), angle("adj2", 0.0), 0.0)
            } else {
                let band = ss * up_to("adj3", 0.25, 0.5);
                (angle("adj1", 180.0), angle("adj2", 0.0), band)
            };
            let swing = (to - from).rem_euclid(360.0);
            let mut points = vec![on(cx, cy, from), on(cx, cy, to)];
            if preset == "blockArc" {
                let (rx, ry) = ((cx - band).max(0.0), (cy - band).max(0.0));
                points.extend([on(rx, ry, from), on(rx, ry, to)]);
            }
            for quarter in [0.0, 90.0, 180.0, 270.0] {
                if (quarter - from).rem_euclid(360.0) <= swing {
                    points.push(on(cx, cy, quarter));
                }
            }
            let of = |f: fn(f64, f64) -> f64, first: f64, y: bool| {
                points
                    .iter()
                    .map(|p| if y { p.1 } else { p.0 })
                    .fold(first, f)
            };
            room(
                cx + of(f64::min, f64::MAX, false),
                cy + of(f64::min, f64::MAX, true),
                cx + of(f64::max, f64::MIN, false),
                cy + of(f64::max, f64::MIN, true),
            )
        }
        "bevel" | "frame" => {
            let n = if preset == "frame" { "adj1" } else { "adj" };
            let d = ss * up_to(n, 0.125, 0.5);
            inset(d, d)
        }
        "bentUpArrow" => {
            let th = ss * up_to("adj1", 0.25, 0.5);
            room(0.0, h - th, w - ss * up_to("adj2", 0.25, 0.5) + th / 2.0, h)
        }
        "bracePair" => {
            let d = ss * up_to("adj", 0.083_33, 0.25);
            let x = d * (1.0 + ROUND);
            room(x, x, w - x, h - d * ROUND)
        }
        "bracketPair" | "roundRect" | "flowChartAlternateProcess" => {
            let d = ss * up_to("adj", 0.166_67, 0.5) * ROUND;
            inset(d, d)
        }
        "wedgeRoundRectCallout" => {
            let d = ss * up_to("adj3", 0.166_67, 0.5) * ROUND;
            inset(d, d)
        }
        "can" => {
            let d = ss * up_to("adj", 0.25, 0.5 * h / ss.max(1.0e-9));
            room(0.0, d, w, h - d / 2.0)
        }
        // Text in these has no room at all in PowerPoint.
        "chartPlus" | "chartStar" | "chartX" => room(0.0, 0.0, 0.0, 0.0),
        "chevron" => {
            let d = (ss * adj("adj", 0.5).max(0.0)).min(w);
            if d < cx {
                inset(d, 0.0)
            } else {
                inset(0.0, 0.0)
            }
        }
        "circularArrow" | "leftCircularArrow" | "leftRightCircularArrow" => {
            let head = ss * up_to("adj5", 0.125, 0.25);
            let th = (ss * adj("adj1", 0.125).max(0.0)).min(2.0 * head);
            let d = head - th / 2.0;
            inset(cx - (cx - d) * FRAC_1_SQRT_2, cy - (cy - d) * FRAC_1_SQRT_2)
        }
        "cloud" | "cloudCallout" => share(0.137_82, 0.151_02, 0.791_06, 0.802_64),
        "corner" => {
            if w > h {
                room(0.0, h - ss * up_to("adj1", 0.5, 1.0), w, h)
            } else {
                room(0.0, 0.0, ss * up_to("adj2", 0.5, 1.0), h)
            }
        }
        "cornerTabs" | "plaqueTabs" | "squareTabs" => {
            let d = (w.hypot(h) / 20.0).min(ss / 2.0);
            inset(d, d)
        }
        "cube" => {
            let d = ss * up_to("adj", 0.25, 1.0);
            room(0.0, d, w - d, h)
        }
        "decagon" => round(0.809_02, 0.618_03),
        "diagStripe" => {
            let a = up_to("adj", 0.5, 1.0);
            room(0.0, 0.0, w * (1.0 + a) / 2.0, h * (1.0 + a) / 2.0)
        }
        "diamond" | "flowChartDecision" | "flowChartCollate" | "flowChartSort" => {
            inset(w / 4.0, h / 4.0)
        }
        "dodecagon" => round(0.732_05, 0.732_05),
        "wave" | "doubleWave" => {
            let (usual, most) = if preset == "wave" {
                (0.125, 0.2)
            } else {
                (0.0625, 0.125)
            };
            let side = w * 2.0 * adj("adj2", 0.0).abs().min(0.1);
            inset(side, 2.0 * h * up_to("adj1", usual, most))
        }
        "rightArrow" | "leftArrow" | "upArrow" | "downArrow" | "leftRightArrow" | "upDownArrow"
        | "notchedRightArrow" | "stripedRightArrow" => {
            let shaft = up_to("adj1", 0.5, 1.0);
            let stands = matches!(preset, "upArrow" | "downArrow" | "upDownArrow");
            let long = if stands { h } else { w };
            let both = matches!(preset, "leftRightArrow" | "upDownArrow");
            let room_for = if both { long / 2.0 } else { long };
            // Where the head is as wide as the shaft.
            let d = (ss * adj("adj2", 0.5).max(0.0)).min(room_for) * shaft;
            let off = |side: f64| side * (1.0 - shaft) / 2.0;
            match preset {
                "rightArrow" => room(0.0, off(h), w - d, h - off(h)),
                "leftArrow" => room(d, off(h), w, h - off(h)),
                "upArrow" => room(off(w), d, w - off(w), h),
                "downArrow" => room(off(w), 0.0, w - off(w), h - d),
                "upDownArrow" => inset(off(w), d),
                "stripedRightArrow" => room(ss * 5.0 / 32.0, off(h), w - d, h - off(h)),
                _ => inset(d, off(h)),
            }
        }
        "rightArrowCallout" | "leftArrowCallout" | "upArrowCallout" | "downArrowCallout" => {
            let stands = preset.starts_with("up") || preset.starts_with("down");
            let long = if stands { h } else { w };
            let head = (ss * adj("adj3", 0.25).max(0.0)).min(long);
            let size = (long * adj("adj4", 0.649_77).max(0.0)).min(long - head);
            match preset {
                "rightArrowCallout" => room(0.0, 0.0, size, h),
                "leftArrowCallout" => room(w - size, 0.0, w, h),
                "upArrowCallout" => room(0.0, h - size, w, h),
                _ => room(0.0, 0.0, w, size),
            }
        }
        "leftRightArrowCallout" | "upDownArrowCallout" => {
            let stands = preset.starts_with("up");
            let long = if stands { h } else { w };
            let head = (ss * adj("adj3", 0.25).max(0.0)).min(long / 2.0);
            let size = (long * adj("adj4", 0.481_23).max(0.0)).min(long - 2.0 * head);
            let d = (long - size) / 2.0;
            if stands { inset(0.0, d) } else { inset(d, 0.0) }
        }
        "quadArrow" => {
            let aw = ss * up_to("adj2", 0.225, 0.5);
            let t = (ss * adj("adj1", 0.225).max(0.0)).min(2.0 * aw) / 2.0;
            let long = (ss * adj("adj3", 0.225).max(0.0)).min(ss / 2.0 - aw);
            inset(long * t / aw.max(1.0e-9), cy - t)
        }
        "quadArrowCallout" => {
            let aw = ss * up_to("adj2", 0.185_15, 0.5);
            let t = (ss * adj("adj1", 0.185_15).max(0.0)).min(2.0 * aw);
            let long = (ss * adj("adj3", 0.185_15).max(0.0)).min(ss / 2.0 - aw);
            let side = ss.max(1.0e-9);
            let a = adj("adj4", 0.481_23)
                .min(1.0 - 2.0 * long / side)
                .max(t / side);
            round(a, a)
        }
        "leftRightUpArrow" | "leftUpArrow" => {
            let aw = ss * up_to("adj2", 0.25, 0.5);
            let t = (ss * adj("adj1", 0.25).max(0.0)).min(2.0 * aw) / 2.0;
            let sides = if preset == "leftUpArrow" { 1.0 } else { 2.0 };
            let long = (ss * adj("adj3", 0.25).max(0.0)).min((ss - 2.0 * aw) / sides);
            let d = long * t / aw.max(1.0e-9);
            let right = if preset == "leftUpArrow" {
                w - aw
            } else {
                w - d
            };
            room(d, h - aw - t, right, h - aw + t)
        }
        "leftRightRibbon" => {
            let fold = up_to("adj3", 0.166_67, 0.333_33);
            let shaft = up_to("adj1", 0.5, 1.0 - fold);
            let long = (ss * adj("adj2", 0.5).max(0.0)).min((cx - w / 32.0).max(0.0));
            inset(long, h * (1.0 - fold - shaft) / 2.0)
        }
        "ribbon" | "ribbon2" => {
            let drop = h * up_to("adj1", 0.166_67, 0.333_33);
            let x = cx - cx * adj("adj2", 0.5).clamp(0.25, 0.75);
            if preset == "ribbon" {
                room(x, drop, w - x, h)
            } else {
                room(x, 0.0, w - x, h - drop)
            }
        }
        "ellipseRibbon" | "ellipseRibbon2" => {
            let drop = up_to("adj1", 0.25, 1.0);
            let half = adj("adj2", 0.5).clamp(0.25, 0.75);
            let x = cx - cx * half;
            let sag = adj("adj3", 0.125).clamp((drop * 1.5 - 0.5).max(0.0), drop);
            // How much less its edge hangs through beside the middle.
            let rest = h * sag * half * half;
            let drop = h * drop;
            if preset == "ellipseRibbon" {
                room(x, drop, w - x, h - rest)
            } else {
                room(x, rest, w - x, h - drop)
            }
        }
        "flowChartDelay" => room(
            0.0,
            h * ROUND / 2.0,
            w * (1.0 - ROUND / 2.0),
            h * (1.0 - ROUND / 2.0),
        ),
        "flowChartDisplay" | "flowChartOnlineStorage" => inset(w / 6.0, 0.0),
        "flowChartDocument" => share(0.0, 0.0, 1.0, 0.801_94),
        "flowChartExtract" => share(0.25, 0.5, 0.75, 1.0),
        "flowChartMerge" | "flowChartOfflineStorage" => share(0.25, 0.0, 0.75, 0.5),
        "flowChartInputOutput" | "flowChartManualOperation" | "flowChartPreparation" => {
            inset(w / 5.0, 0.0)
        }
        "flowChartInternalStorage" => share(0.125, 0.125, 1.0, 1.0),
        "flowChartMagneticDisk" => share(0.0, 1.0 / 3.0, 1.0, 5.0 / 6.0),
        "flowChartMagneticDrum" => share(1.0 / 6.0, 0.0, 2.0 / 3.0, 1.0),
        "flowChartManualInput" | "flowChartPunchedCard" => share(0.0, 0.2, 1.0, 1.0),
        "flowChartMultidocument" => share(0.0, 0.170_14, 0.860_88, 0.962_13),
        "flowChartOffpageConnector" => share(0.0, 0.0, 1.0, 0.8),
        "flowChartPredefinedProcess" => inset(w / 8.0, 0.0),
        "flowChartPunchedTape" => inset(0.0, h / 5.0),
        "flowChartTerminator" => inset(w * 0.047_13, h * 0.146_44),
        "foldedCorner" => room(0.0, 0.0, w, h - ss * up_to("adj", 0.166_67, 0.5)),
        "gear6" | "gear9" => {
            let usual = if preset == "gear6" {
                (0.15, 0.035_26)
            } else {
                (0.1, 0.017_63)
            };
            let long = ss * up_to("adj1", usual.0, 0.2);
            let slope = ss * up_to("adj2", usual.1, 0.1);
            let (rx, ry) = ((cx - long).max(0.0), (cy - long).max(0.0));
            let wide = ((long + slope) / 2.0).atan2(rx.min(ry).max(1.0e-9));
            let up = if preset == "gear6" {
                30.0_f64.to_radians() + wide
            } else {
                50.0_f64.to_radians() - wide
            };
            let down = 30.0_f64.to_radians() + wide;
            let x = rx * up.cos();
            room(cx - x, cy - ry * up.sin(), cx + x, cy + ry * down.sin())
        }
        "heart" => share(1.0 / 6.0, 0.25, 5.0 / 6.0, 2.0 / 3.0),
        "heptagon" => inset(w * 0.099_03, h * 0.198_06),
        "pentagon" => share(0.190_98, 0.236_07, 0.809_02, 1.0),
        "hexagon" => {
            let most = cx.max(1.0e-9);
            let a = (ss * adj("adj", 0.25).max(0.0)).min(most) / most;
            let d = if a > 0.5 {
                1.0 + 6.0 * a
            } else {
                2.0 + 4.0 * a
            } / 24.0;
            inset(w * d, h * d)
        }
        "homePlate" => {
            let d = (ss * adj("adj", 0.5).max(0.0)).min(w);
            room(0.0, 0.0, w - d / 2.0, h)
        }
        "horizontalScroll" | "verticalScroll" => {
            let d = ss * up_to("adj", 0.125, 0.25);
            if preset == "horizontalScroll" {
                room(d, d, w - d / 2.0, h - d)
            } else {
                room(d, d, w - d, h - d / 2.0)
            }
        }
        "irregularSeal1" => share(0.214_21, 0.292_59, 0.773_24, 0.645_23),
        "irregularSeal2" => share(0.248_7, 0.295_46, 0.677_78, 0.737_73),
        "lightningBolt" => share(0.405_42, 0.344_31, 0.644_31, 0.660_97),
        "leftBrace" | "rightBrace" => {
            let mid = up_to("adj2", 0.5, 1.0);
            let r = ss * adj("adj1", 0.083_33).max(0.0);
            let d = r.min(h * mid.min(1.0 - mid) / 2.0) * ROUND;
            if preset == "leftBrace" {
                room(w - cx * FRAC_1_SQRT_2, d, w, h - d)
            } else {
                room(0.0, d, cx * FRAC_1_SQRT_2, h - d)
            }
        }
        "leftBracket" | "rightBracket" => {
            let d = (ss * adj("adj", 0.083_33).max(0.0)).min(cy) * ROUND;
            if preset == "leftBracket" {
                room(w * ROUND, d, w, h - d)
            } else {
                room(0.0, d, w * FRAC_1_SQRT_2, h - d)
            }
        }
        "mathDivide" | "mathMinus" | "mathPlus" => {
            let (side, most) = match preset {
                "mathPlus" => (ss, 0.734_9),
                "mathMinus" => (h, 1.0),
                _ => (h, 0.367_45),
            };
            inset(w * 0.132_55, cy - side * up_to("adj1", 0.2352, most) / 2.0)
        }
        "mathEqual" | "mathNotEqual" => {
            let (n, most) = if preset == "mathEqual" {
                ("adj2", 0.367_45)
            } else {
                ("adj3", 0.5)
            };
            let t = up_to("adj1", 0.2352, most);
            let gap = adj(n, 0.1176).clamp(
                0.0,
                (if preset == "mathEqual" { 1.0 } else { 0.7349 } - 2.0 * t).max(0.0),
            );
            inset(w * 0.132_55, cy - h * (gap / 2.0 + t))
        }
        "mathMultiply" => {
            let far = w.hypot(h);
            let t = ss * up_to("adj1", 0.2352, 0.519_65) / 2.0;
            let (s, c) = (h / far.max(1.0e-9), w / far.max(1.0e-9));
            let reach = far * 0.259_83;
            inset(cx - reach * c - t * s, cy - reach * s - t * c)
        }
        "moon" => {
            let a = up_to("adj", 0.5, 0.875);
            let l = a * ROUND;
            let up = (1.0 - (1.0 - l) * (1.0 - l)).max(0.0).sqrt();
            room(w * l, cy - cy * up, w * a, cy + cy * up)
        }
        "octagon" => {
            let d = ss * up_to("adj", 0.292_89, 0.5) / 2.0;
            inset(d, d)
        }
        "parallelogram" => {
            let a = (ss * adj("adj", 0.25).max(0.0)).min(w) / w.max(1.0e-9);
            let d = (1.0 + 5.0 * a) / 12.0;
            inset(w * d, h * d)
        }
        "pieWedge" => share(ROUND, ROUND, 1.0, 1.0),
        "plaque" => {
            let d = ss * up_to("adj", 0.166_67, 0.5) * FRAC_1_SQRT_2;
            inset(d, d)
        }
        "plus" => {
            let d = ss * up_to("adj", 0.25, 0.5);
            if w > h { inset(0.0, d) } else { inset(d, 0.0) }
        }
        "round1Rect" => room(0.0, 0.0, w - ss * up_to("adj", 0.166_67, 0.5) * ROUND, h),
        "snip1Rect" => {
            let d = ss * up_to("adj", 0.166_67, 0.5) / 2.0;
            room(0.0, d, w - d, h)
        }
        "round2DiagRect" | "round2SameRect" | "snip2DiagRect" | "snip2SameRect" => {
            let (a, b) = if preset == "snip2DiagRect" {
                (0.0, 0.166_67)
            } else {
                (0.166_67, 0.0)
            };
            let by = if preset.starts_with("snip") {
                0.5
            } else {
                ROUND
            };
            let a = ss * up_to("adj1", a, 0.5) * by;
            let b = ss * up_to("adj2", b, 0.5) * by;
            let d = a.max(b);
            if preset.ends_with("SameRect") {
                room(d, a, w - d, h - b)
            } else {
                inset(d, d)
            }
        }
        "snipRoundRect" => {
            let a = ss * up_to("adj1", 0.166_67, 0.5) * ROUND;
            room(a, a, w - ss * up_to("adj2", 0.166_67, 0.5) / 2.0, h)
        }
        "rtTriangle" => share(1.0 / 12.0, 7.0 / 12.0, 7.0 / 12.0, 11.0 / 12.0),
        "triangle" => {
            let x = w * up_to("adj", 0.5, 1.0) / 2.0;
            room(x, cy, x + cx, h)
        }
        "trapezoid" | "nonIsoscelesTrapezoid" => {
            let most = cx.max(1.0e-9);
            let a = |n: &str| (ss * adj(n, 0.25).max(0.0)).min(most) / most / 3.0;
            let (l, r) = if preset == "trapezoid" {
                (a("adj"), a("adj"))
            } else {
                (a("adj1"), a("adj2"))
            };
            room(w * l, h * l.max(r), w * (1.0 - r), h)
        }
        "star4" | "star8" | "star12" | "star16" | "star24" | "star32" | "star6" | "star10" => {
            let usual = match preset {
                "star4" => 0.125,
                "star6" => 0.288_68,
                "star10" => 0.425_33,
                _ => 0.375,
            };
            let a = 2.0 * up_to("adj", usual, 0.5);
            let (x, y) = match preset {
                "star6" => (1.1547, 0.866_03),
                "star8" => (0.923_88, 0.923_88),
                "star10" => (1.051_46 * 0.809_02, 0.587_79),
                _ => (FRAC_1_SQRT_2, FRAC_1_SQRT_2),
            };
            round(a * x, a * y)
        }
        "star5" | "star7" => {
            // Their middle lies a little lower than that of the frame.
            let (usual, high, x, up, down) = if preset == "star5" {
                (0.190_98, 1.105_57, 1.0, 0.809_02, 1.0)
            } else {
                (0.346_01, 1.052_1, 1.025_72 * 0.781_83, 0.900_97, 0.623_49)
            };
            let a = 2.0 * up_to("adj", usual, 0.5);
            let y = cy * high;
            room(
                cx - cx * a * x,
                y - y * a * up,
                cx + cx * a * x,
                y + y * a * down,
            )
        }
        "sun" => {
            let a = (1.0 - 2.0 * adj("adj", 0.25).clamp(0.125, 0.468_75)) * FRAC_1_SQRT_2;
            round(a, a)
        }
        _ => room(0.0, 0.0, w, h),
    };
    // Never outside of the shape, and never less than nothing.
    let across = |v: f64, side: f64| {
        if v.is_finite() {
            v.clamp(0.0, side.max(0.0))
        } else {
            0.0
        }
    };
    let (left, top) = (across(found.left, w), across(found.top, h));
    Room {
        left,
        top,
        right: across(found.right, w).max(left),
        bottom: across(found.bottom, h).max(top),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handles::{self, Handle};

    /// What PowerPoint for Mac said: for each shape where the room begins
    /// and ends at 300 x 200 points with its usual handles, at 160 x 300
    /// with shares a fifth less and angles 10 degrees back, and at 400 x 150
    /// with shares a fifth more and angles 10 degrees on.
    const MEASURED: &str = include_str!("rooms.txt");

    #[test]
    fn rooms_are_those_powerpoint_gives() {
        let mut wrong = Vec::new();
        for line in MEASURED.lines().filter(|l| !l.starts_with('#')) {
            let mut words = line.split_whitespace();
            let name = words.next().unwrap();
            let numbers: Vec<f64> = words.map(|v| v.parse().unwrap()).collect();
            let sizes = [
                (300.0, 200.0, 1.0),
                (160.0, 300.0, 0.8),
                (400.0, 150.0, 1.2),
            ];
            for (want, (w, h, by)) in numbers.as_chunks::<4>().0.iter().zip(sizes) {
                let handle = |n: &str| {
                    let all = handles::of(name);
                    let i = (0..all.len()).find(|i| handles::name(name, *i) == n)?;
                    let v = match all[i] {
                        _ if by == 1.0 => return None,
                        Handle::Share(v) => v * by,
                        Handle::Angle(v) => v + (by - 1.0) * 50.0,
                    };
                    Some(all[i].stored(v) as f64)
                };
                let r = room(name, &handle, w, h);
                let got = [r.left, r.top, r.right, r.bottom];
                if got.iter().zip(want).any(|(a, b)| (a - b).abs() > 0.6) {
                    wrong.push(format!("{name} {w}x{h}: {got:.1?} instead of {want:?}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn wild_numbers_do_no_harm() {
        for name in crate::drawing::PRESETS {
            for v in [f64::NAN, -1.0e15, 1.0e15, 0.0] {
                for (w, h) in [(0.0, 0.0), (100.0, 0.0), (0.0, 50.0), (60.0, 60.0)] {
                    let r = room(name, &|_| Some(v), w, h);
                    assert!(r.left >= 0.0 && r.left <= r.right && r.right <= w, "{name}");
                    assert!(r.top >= 0.0 && r.top <= r.bottom && r.bottom <= h, "{name}");
                }
            }
        }
    }
}
