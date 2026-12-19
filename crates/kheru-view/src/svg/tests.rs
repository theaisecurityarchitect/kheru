use super::*;

fn drawn(body: &str) -> Drawn {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 100 100">{body}</svg>"#
    );
    draw(svg.as_bytes(), 100, 4000, &Limits::default(), None).unwrap()
}

/// The colours at some places, multiplied by how opaque they are.
fn at<const N: usize>(body: &str, places: [(usize, usize); N]) -> [[u8; 4]; N] {
    let d = drawn(body);
    assert_eq!(d.notes, Vec::<&str>::new(), "{body}");
    places.map(|(x, y)| d.pixels.data[y * 100 + x])
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const NONE: [u8; 4] = [0; 4];

#[test]
fn shapes_are_filled_and_drawn() {
    let c = at(
        r#"<rect x="10" y="10" width="30" height="30" rx="10" fill="red"/>
           <circle cx="70" cy="25" r="15" fill="none" stroke="blue" stroke-width="6"/>
           <path d="M10 60h30v30h-30zM20 70h10v10h-10z" fill="red" fill-rule="evenodd"/>
           <polyline points="60,60 90,60 90,90" fill="none" stroke="blue" stroke-width="4"/>"#,
        [
            (25, 25),
            (10, 10),
            (70, 25),
            (85, 25),
            (25, 75),
            (12, 75),
            (90, 75),
            (65, 80),
        ],
    );
    assert_eq!(c, [RED, NONE, NONE, BLUE, NONE, RED, BLUE, NONE]);
}

#[test]
fn styles_come_from_sheets_and_parents() {
    let c = at(
        r#"<style>.a{fill:red} g .b{fill:blue}</style>
           <rect class="a" width="20" height="20" fill="blue"/>
           <g fill="red"><rect class="b" x="30" width="20" height="20"/>
           <rect x="60" width="20" height="20" opacity=".5"/></g>
           <g color="blue"><rect y="50" width="20" height="20" style="fill:currentColor"/></g>"#,
        [(5, 5), (35, 5), (65, 5), (5, 55)],
    );
    assert_eq!(c, [RED, BLUE, [128, 0, 0, 128], BLUE]);
}

#[test]
fn opacity_is_that_of_a_group_as_a_whole() {
    let c = at(
        r#"<g opacity="0.5"><rect width="50" height="50" fill="red"/><rect x="20" width="50" height="50" fill="blue"/></g>"#,
        [(10, 10), (30, 10)],
    );
    assert_eq!(c, [[128, 0, 0, 128], [0, 0, 128, 128]]);
}

#[test]
fn gradients_and_patterns_follow_the_box() {
    let c = at(
        r##"<defs><linearGradient id="base"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient>
           <linearGradient id="l" xlink:href="#base" x2="0" y2="1"/>
           <radialGradient id="r" href="#base" cx="50%" cy="50%" r="50%"/>
           <pattern id="p" width="10" height="10" patternUnits="userSpaceOnUse" x="5"><rect width="5" height="10" fill="red"/></pattern></defs>
           <rect width="40" height="40" fill="url(#l)"/>
           <rect x="50" width="40" height="40" fill="url(#r)"/>
           <rect y="50" width="100" height="40" fill="url(#p)"/>
           <rect y="95" width="5" height="5" fill="url(#gone) blue"/>"##,
        [
            (20, 0),
            (20, 39),
            (20, 20),
            (70, 20),
            (51, 1),
            (7, 60),
            (12, 60),
            (2, 97),
        ],
    );
    assert!(c[0][0] > 248 && c[1][2] > 248, "{c:?}");
    assert!(c[2][0].abs_diff(128) < 5 && c[2][2].abs_diff(128) < 5);
    assert!(c[3][0] > 240 && c[4] == BLUE);
    assert_eq!(c[5..], [RED, NONE, BLUE]);
}

#[test]
fn cuts_and_masks_leave_what_they_should() {
    let c = at(
        r##"<defs><clipPath id="c" clipPathUnits="objectBoundingBox"><rect width=".5" height="1"/></clipPath>
           <mask id="m"><rect width="100" height="100" fill="white"/><rect y="60" width="20" height="40"/></mask></defs>
           <rect width="40" height="40" fill="red" clip-path="url(#c)"/>
           <rect y="60" width="40" height="40" fill="blue" mask="url(#m)"/>"##,
        [(10, 10), (30, 10), (10, 80), (30, 80)],
    );
    assert_eq!(c, [RED, NONE, NONE, BLUE]);
}

#[test]
fn parts_are_used_where_they_are_asked_for() {
    let c = at(
        r##"<defs><rect id="q" width="10" height="10"/>
           <symbol id="s" viewBox="0 0 10 10"><rect width="20" height="20" fill="blue"/></symbol></defs>
           <use href="#q" x="20" y="20" fill="red"/>
           <use xlink:href="#s" x="50" y="50" width="20" height="20"/>
           <svg x="80" y="80" width="10" height="10"><rect width="50" height="50" fill="red"/></svg>"##,
        [(25, 25), (5, 5), (60, 60), (75, 60), (85, 85), (95, 95)],
    );
    assert_eq!(c, [RED, NONE, BLUE, NONE, RED, NONE]);
}

#[test]
fn markers_stand_at_the_corners() {
    let c = at(
        r##"<defs><marker id="a" markerWidth="4" markerHeight="4" refX="0" refY="2" orient="auto"><path d="M0 0L4 2L0 4z" fill="blue"/></marker></defs>
           <path d="M10 50H60" stroke="red" stroke-width="5" marker-end="url(#a)"/>"##,
        [(30, 50), (62, 45), (70, 50), (79, 45), (12, 45)],
    );
    assert_eq!(c, [RED, BLUE, BLUE, NONE, NONE]);
}

#[test]
fn a_distorted_line_is_distorted() {
    // Four times as wide across as down.
    let c = at(
        r#"<g transform="scale(4 1)"><path d="M10 10V60" stroke="red" stroke-width="4"/><path d="M1 80H20" stroke="blue" stroke-width="4"/></g>"#,
        [(34, 30), (46, 30), (30, 30), (20, 79), (20, 84)],
    );
    assert_eq!(c, [RED, RED, NONE, BLUE, NONE]);
}

#[test]
fn dots_with_round_ends_are_drawn() {
    let c = at(
        r#"<path d="M10 50H90" stroke="red" stroke-width="10" stroke-linecap="round" stroke-dasharray="0 20"/>"#,
        [(10, 50), (30, 50), (50, 50), (20, 50), (40, 50)],
    );
    assert_eq!(c, [RED, RED, RED, NONE, NONE]);
}

#[test]
fn filters_cast_shadows() {
    let c = at(
        r##"<filter id="f" x="-50%" y="-50%" width="200%" height="200%"><feDropShadow dx="20" dy="0" stdDeviation="0.1" flood-color="blue"/></filter>
           <filter id="g" color-interpolation-filters="sRGB"><feColorMatrix type="matrix" values="0 0 0 0 0  0 0 0 0 0  1 0 0 0 0  0 0 0 1 0"/></filter>
           <filter id="b"><feFlood flood-color="blue" result="x"/><feComposite in="SourceAlpha" in2="x" operator="in"/><feMerge><feMergeNode in="x"/><feMergeNode in="SourceGraphic"/></feMerge></filter>
           <rect width="30" height="30" fill="red" filter="url(#f)"/>
           <rect y="60" width="30" height="30" fill="red" filter="url(#g)"/>
           <circle cx="80" cy="80" r="10" fill="red" filter="url(#b)"/>"##,
        [(10, 10), (40, 10), (60, 10), (10, 70), (80, 80), (70, 70)],
    );
    assert_eq!(c, [RED, BLUE, NONE, BLUE, RED, BLUE]);
}

#[test]
fn text_stands_at_its_anchor() {
    let wide = |body: &str| {
        let d = drawn(body);
        let xs: Vec<usize> = (0..10_000)
            .filter(|i| d.pixels.data[*i][3] > 128)
            .map(|i| i % 100)
            .collect();
        (*xs.iter().min().unwrap(), *xs.iter().max().unwrap())
    };
    let (l, r) = wide(r#"<text x="50" y="50" font-size="20" text-anchor="middle">HOH</text>"#);
    assert!(l.abs_diff(99 - r) <= 2, "{l} {r}");
    let (l, r) = wide(
        r#"<text x="50" y="50" font-size="20" text-anchor="end">  H <tspan font-weight="bold">O</tspan>H </text>"#,
    );
    assert!(l < 20 && (46..50).contains(&r), "{l} {r}");
    let (l, _) = wide(r#"<text x="10 80" y="50" font-size="20"><tspan>H</tspan>H</text>"#);
    assert!((10..13).contains(&l));
    // Down along a line.
    let (l, r) = wide(
        r##"<path id="p" fill="none" d="M50 0V100"/><text font-size="20"><textPath href="#p" startOffset="10">HHHH</textPath></text>"##,
    );
    assert!(l >= 49 && r < 66, "{l} {r}");
}

#[test]
fn pictures_inside_are_shown() {
    let png = image::solid_png(2, 1, [255, 0, 0, 255]);
    let body = format!(
        r#"<image x="10" y="10" width="40" height="40" href="data:image/png;base64,{}"/>"#,
        base64(&png)
    );
    assert_eq!(at(&body, [(30, 30), (30, 12)]), [RED, NONE]);
}

fn base64(data: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in data.chunks(3) {
        let n = three.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - three.len()));
        for i in 0..4 {
            let sign = SIGNS[(n >> (18 - 6 * i) & 63) as usize];
            out.push(if i <= three.len() { sign as char } else { '=' });
        }
    }
    out
}

#[test]
fn what_is_not_drawn_is_said() {
    let d = drawn(
        r#"<filter id="f"><feTurbulence/></filter><text font-family="Papyrus">a</text><rect width="9" height="9" filter="url(#f)"/>"#,
    );
    assert_eq!(
        d.notes,
        ["another font than Arial", "a rarer step of a filter"]
    );
}

#[test]
fn hostile_pictures_end_in_time() {
    let deep = format!(
        "{}<rect width=\"9\" height=\"9\"/>{}",
        r#"<g opacity=".9" filter="url(#b)">"#.repeat(100),
        "</g>".repeat(100)
    );
    let many = format!(
        r##"<defs><g id="a">{}</g><g id="b">{}</g><filter id="b2"><feGaussianBlur stdDeviation="900"/></filter></defs><g filter="url(#b2)">{}</g>"##,
        r#"<path d="M0 0L9e8 9e8L-9e8 3z" stroke="red" stroke-width="1e7" stroke-dasharray=".001"/>"#.repeat(50),
        r##"<use href="#a" opacity=".5"/>"##.repeat(50),
        r##"<use href="#b" transform="scale(1 99999)"/>"##.repeat(50),
    );
    for body in [deep, many] {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><filter id="b"><feGaussianBlur stdDeviation="9"/></filter>{body}</svg>"#
        );
        let start = Instant::now();
        let end = start + std::time::Duration::from_millis(500);
        let _ = draw(svg.as_bytes(), 1000, 4000, &Limits::default(), Some(end));
        assert!(start.elapsed().as_secs() < 8, "{:?}", start.elapsed());
    }
}

#[test]
fn sharp_corners_have_their_tips() {
    // About 53 degrees: the tip reaches 2.2 widths out.
    let v = |more: &str| {
        let body = format!(
            r#"<path d="M30 80L50 40L70 80" fill="none" stroke="red" stroke-width="10" {more}/>"#
        );
        at(&body, [(50, 31), (50, 37)])
    };
    assert_eq!(v(""), [RED, RED]);
    assert_eq!(v(r#"stroke-miterlimit="2""#)[0], NONE);
    assert_eq!(v(r#"stroke-linejoin="round""#)[0], NONE);
    // The corner where a figure closes has one as well.
    let c = at(
        r#"<path d="M50 40L70 80H30z" fill="none" stroke="red" stroke-width="10"/>"#,
        [(50, 31), (24, 83)],
    );
    assert_eq!(c, [RED, RED]);
}

#[test]
fn a_thick_ring_is_round() {
    let d = drawn(r#"<circle cx="50" cy="50" r="30" fill="none" stroke="red" stroke-width="30"/>"#);
    for (i, dot) in d.pixels.data.iter().enumerate() {
        let (x, y) = ((i % 100) as f64 + 0.5, (i / 100) as f64 + 0.5);
        let far = (x - 50.0).hypot(y - 50.0);
        let there = dot[3];
        assert!(!(16.0..=44.0).contains(&far) || there == 255, "{far}");
        assert!((14.0..=46.0).contains(&far) || there == 0, "{far}");
    }
}
