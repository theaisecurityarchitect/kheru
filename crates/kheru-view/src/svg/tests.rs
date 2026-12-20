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

/// The steps that make, bend, sharpen and light a picture, at places that
/// tell; as a whole they were laid beside the picture the system draws.
#[test]
fn rarer_steps_of_filters_are_taken() {
    let one = |steps: &str, shape: &str, places: [(usize, usize); 2]| {
        let body = format!(
            r#"<filter id="f" filterUnits="userSpaceOnUse" x="0" y="0" width="100" height="100" color-interpolation-filters="sRGB">{steps}</filter><g filter="url(#f)">{shape}</g>"#
        );
        assert_eq!(drawn(&body).notes, Vec::<&str>::new(), "{steps}");
        at(&body, places)
    };
    let half = r#"<rect width="50" height="100" fill="red"/>"#;
    // A flood of full red and half green moves everything by half the scale.
    let moved = one(
        r##"<feFlood flood-color="#ff8000" result="n"/><feDisplacementMap in="SourceGraphic" in2="n" scale="40" xChannelSelector="R" yChannelSelector="G"/>"##,
        half,
        [(25, 50), (35, 50)],
    );
    assert_eq!(moved, [RED, NONE]);
    let tiles = one(
        r#"<feOffset x="40" y="0" width="20" height="20"/><feTile/>"#,
        half,
        [(5, 90), (15, 90)],
    );
    assert_eq!(tiles, [RED, NONE]);
    // One weight beside the middle takes the point beside it.
    let beside = one(
        r#"<feConvolveMatrix order="3 1" kernelMatrix="0 0 1" divisor="1"/>"#,
        half,
        [(40, 50), (60, 50)],
    );
    assert_eq!(beside, [RED, NONE]);
    // Light from straight above on what is flat leaves its own colour.
    let lit = one(
        r#"<feDiffuseLighting lighting-color="red"><feDistantLight elevation="90"/></feDiffuseLighting>"#,
        half,
        [(20, 50), (80, 50)],
    );
    assert_eq!(lit, [RED, RED]);
    let png = base64(&image::solid_png(2, 2, [255, 0, 0, 255]));
    let inside = one(
        &format!(
            r#"<feImage href="data:image/png;base64,{png}" x="10" y="10" width="30" height="30"/>"#
        ),
        half,
        [(20, 20), (45, 45)],
    );
    assert_eq!(inside, [RED, NONE]);
}

/// Grey under a colour: its hue and fullness stay or change as they are told.
#[test]
fn whole_colours_are_mixed() {
    let one = |how: &str| {
        at(
            &format!(
                r##"<rect width="100" height="100" fill="#808080"/><rect width="50" height="100" fill="red" style="mix-blend-mode:{how}"/>"##
            ),
            [(25, 50), (75, 50)],
        )[0]
    };
    let grey = [128, 128, 128, 255];
    assert_eq!(one("hue"), grey);
    assert_eq!(one("saturation"), grey);
    // The brightness of red is three tenths.
    assert_eq!(one("luminosity"), [77, 77, 77, 255]);
    let tint = one("color");
    assert!(
        tint[0] > 240 && tint[1] < 80 && tint[1] == tint[2],
        "{tint:?}"
    );
}

#[test]
fn what_is_not_drawn_is_said() {
    let d = drawn(
        r##"<filter id="f"><feImage href="#g"/></filter><text font-family="Papyrus">a</text><rect width="9" height="9" filter="url(#f)"/>"##,
    );
    assert_eq!(
        d.notes,
        [
            "another font than Arial",
            "a picture inside of it",
            "a rarer step of a filter"
        ]
    );
}

#[test]
fn hostile_pictures_end_in_time() {
    let deep = format!(
        "{}<rect width=\"9\" height=\"9\"/>{}",
        r#"<g opacity=".9" filter="url(#blur)">"#.repeat(100),
        "</g>".repeat(100)
    );
    let many = format!(
        r##"<defs><g id="a">{}</g><g id="b">{}</g><filter id="b2"><feGaussianBlur stdDeviation="900"/></filter></defs><g filter="url(#b2)">{}</g>"##,
        r#"<path d="M0 0L9e8 9e8L-9e8 3z" stroke="red" stroke-width="1e7" stroke-dasharray=".001"/>"#.repeat(50),
        r##"<use href="#a" opacity=".5"/>"##.repeat(50),
        r##"<use href="#b" transform="scale(1 99999)"/>"##.repeat(50),
    );
    // One line through the whole picture, again and again.
    let zigzag: String = (0..100_000)
        .map(|i| format!("{} {} ", i * 37 % 100, i % 2 * 100))
        .collect();
    let long = format!(r#"<polyline points="{zigzag}" stroke="red"/>"#);
    // Every letter has to find its place on a line of many pieces.
    let rail = format!(
        r##"<path id="p" d="M{zigzag}"/><text font-size="90"><textPath href="#p">{}</textPath></text>"##,
        "a".repeat(15_000)
    );
    // Steps that cost a lot at every point of the picture.
    let costly = format!(
        r##"<filter id="c">{}</filter><rect width="100" height="100" filter="url(#c)"/>"##,
        format!(
            r#"<feTurbulence baseFrequency="9" numOctaves="9"/><feConvolveMatrix order="25" kernelMatrix="{}"/><feSpecularLighting specularExponent="99"><feSpotLight z="9"/></feSpecularLighting>"#,
            "1 ".repeat(625)
        )
        .repeat(30)
    );
    for (body, notes) in [
        (costly, "what took too long to draw"),
        (deep, "effects within too many other effects"),
        (many, "what took too long to draw"),
        // These are drawn in full, and in much less than the time they have.
        (long, ""),
        (rail, ""),
    ] {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><filter id="blur"><feGaussianBlur stdDeviation="9"/></filter>{body}</svg>"#
        );
        // Reading it takes a while as well, and is not what counts here.
        let begin = Instant::now();
        kheru_ooxml::svg::check(svg.as_bytes(), 4000, &Limits::default()).unwrap();
        let start = Instant::now();
        let mut end = start + (start - begin) * 2 + std::time::Duration::from_millis(500);
        if notes.is_empty() {
            end += std::time::Duration::from_secs(20);
        }
        let side = if notes.is_empty() { 200 } else { 1000 };
        let d = draw(svg.as_bytes(), side, 4000, &Limits::default(), Some(end)).unwrap();
        assert!(end.elapsed().as_secs() < 3, "{:?}", start.elapsed());
        if notes.is_empty() {
            assert_eq!(d.notes, Vec::<&str>::new());
            let seen = d.pixels.data.iter().filter(|p| p[3] > 0).count();
            assert!(seen > 1000, "{seen}");
        } else {
            assert!(d.notes.contains(&notes), "{notes}: {:?}", d.notes);
        }
    }
}

/// What is nested or repeated without end may not fill the memory.
#[test]
fn memory_has_an_end() {
    let notes = |body: &str| {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">{body}</svg>"#
        );
        let d = draw(svg.as_bytes(), 1000, 4000, &Limits::default(), None).unwrap();
        d.notes
    };
    let patterns: String = (0..20)
        .map(|i| {
            format!(
                r##"<pattern id="p{i}" width="1" height="1" patternUnits="userSpaceOnUse" patternTransform="scale(300)"><rect width="1" height="1" fill="url(#p{})"/></pattern>"##,
                i + 1
            )
        })
        .collect();
    let n = notes(&format!(
        r#"{patterns}<rect width="100" height="100" fill="url(#p0)"/>"#
    ));
    assert_eq!(n, ["patterns within too many other patterns"]);
    let rules: String = (0..3000).map(|i| format!("rect{{x:{i}}}")).collect();
    let n = notes(&format!(
        "<style>{rules}</style>{}",
        r#"<rect width="1" height="1"/>"#.repeat(100)
    ));
    assert_eq!(n, ["rules of a style sheet for very many elements"]);
    let path = format!("M0 0{}", "C9 9 8 8 0 0".repeat(40_000));
    let n = notes(&format!(
        r##"<path id="p" d="{path}"/><text><textPath href="#p">a</textPath></text>"##
    ));
    assert_eq!(n, ["text along a very long line"]);
    // Many texts on one line share it.
    let path = format!("M0 0{}", "C9 9 8 8 0 0".repeat(20_000));
    let n = notes(&format!(
        r##"<path id="p" d="{path}"/><text>{}</text>"##,
        r##"<textPath href="#p">a</textPath>"##.repeat(300)
    ));
    assert!(n.is_empty(), "{n:?}");
}

#[test]
fn what_is_moved_far_away_is_gone() {
    let body = r#"<filter id="f" filterUnits="userSpaceOnUse" x="-9" y="-9" width="99" height="99"><feOffset dx="900000000"/></filter><g transform="scale(1e6)"><g transform="scale(1e6)"><rect width="1" height="1" filter="url(#f)"/></g></g>"#;
    for body in [body.to_owned(), body.replace("dx=\"9", "dx=\"-9")] {
        assert_eq!(at(&body, [(5, 5)]), [NONE]);
    }
}

/// Each of these was compared with the picture a browser makes of it.
#[test]
fn small_rules_are_kept() {
    let green = [0, 128, 0, 255];
    let c = at(
        r##"<style>.x > g rect{fill:red} rect{fill:blue}</style>
            <g class="x"><g><g><rect width="10" height="10"/></g></g></g>
            <rect x="20" width="10" height="10" style="/* fill:lime; */FILL:red"/>
            <g color="green"><rect x="40" width="10" height="10" style="fill:url(#no) currentColor"/></g>
            <clipPath id="c"><g><rect width="100" height="100"/></g></clipPath>
            <rect x="80" width="10" height="10" clip-path="url(#c)"/>"##,
        [(5, 5), (25, 5), (45, 5), (85, 5)],
    );
    assert_eq!(c, [RED, RED, green, NONE]);
    let d = drawn(r#"<rect width="10" height="10" fill="red" transform="foo"/>"#);
    assert_eq!(d.pixels.data[5 * 100 + 5], RED);
    assert_eq!(d.notes, ["a transformation that cannot be read"]);
    let m = r##"<marker id="m" markerWidth="10" markerHeight="10" markerUnits="userSpaceOnUse" refX="5" refY="5"><rect width="10" height="10" fill="red"/></marker>"##;
    let c = at(
        &format!(
            r##"{m}<rect x="20" y="20" width="20" height="20" fill="none" style="marker:url(#m)"/>
            <path d="M60 20H90" marker="url(#m)"/><path d="M60 60H90" style="marker:url(#m)"/>"##
        ),
        [(20, 20), (60, 20), (60, 60)],
    );
    assert_eq!(c, [NONE, NONE, RED]);
    // The place within counts instead of the one around it.
    let c = at(
        r#"<text x="0" y="90" font-size="60" dx="50"><tspan dx="10">I</tspan></text>"#,
        [(18, 70), (68, 70)],
    );
    assert_eq!(c, [[0, 0, 0, 255], NONE]);
    // A dash that goes round a corner has its tip.
    let c = at(
        r#"<path d="M30 80L50 40L70 80" fill="none" stroke="red" stroke-width="10" stroke-dasharray="60 5"/>"#,
        [(50, 31), (50, 37)],
    );
    assert_eq!(c, [RED, RED]);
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

#[test]
fn lines_without_length_are_dots() {
    let c = at(
        r#"<g stroke="red" stroke-width="10"><g stroke-linecap="round"><path d="M10 10h0M30 10z"/><line x1="50" y1="10" x2="50" y2="10"/><path d="M70 10"/></g>
           <path stroke-linecap="square" d="M10 40L10 40"/><path d="M30 40h0"/>
           <path stroke-linecap="round" stroke-dasharray="5" d="M50 40h0"/></g>"#,
        [
            (10, 10),
            (30, 10),
            (50, 10),
            (70, 10),
            (14, 44),
            (30, 40),
            (50, 40),
            (14, 14),
        ],
    );
    assert_eq!(c, [RED, RED, RED, NONE, RED, NONE, RED, NONE]);
}

#[test]
fn dashes_are_counted_as_they_are_written() {
    let c = at(
        r#"<g stroke="red" stroke-width="4"><path d="M0 10H100" stroke-dasharray="10 -1"/>
           <path d="M0 20H100" stroke-dasharray="10 foo"/><path d="M0 30H100" stroke-dasharray="10,10,"/>
           <path d="M0 40H100" stroke-dasharray="1 1" pathLength="10"/>
           <path d="M-9000000 50H9000000" stroke-dasharray="10 , 10"/>
           <g stroke-dasharray="10"><path d="M0 60H100" stroke-dasharray="x"/><path d="M0 70H100" stroke-dasharray="none"/></g></g>"#,
        [
            (15, 10),
            (15, 20),
            (15, 30),
            (5, 40),
            (15, 40),
            (5, 50),
            (15, 50),
            (95, 50),
            (15, 60),
            (15, 70),
        ],
    );
    assert_eq!(c, [RED, RED, RED, RED, NONE, RED, NONE, NONE, NONE, RED]);
}

#[test]
fn a_pen_wider_than_the_bend_leaves_no_hole() {
    for turned in ["", r#" transform="matrix(-1 0 .2 1 80 0)""#] {
        let c = at(
            &format!(
                r#"<g fill="none" stroke="red"{turned}><circle cx="30" cy="30" r="3" stroke-width="20"/><circle cx="30" cy="30" r="5" stroke-width="30"/>
                   <path d="M60 80C60 70 64 70 64 80" stroke-width="20"/></g>"#
            ),
            if turned.is_empty() {
                [(30, 30), (30, 17), (62, 72), (30, 8), (62, 58)]
            } else {
                [(56, 30), (54, 17), (32, 72), (54, 8), (30, 58)]
            },
        );
        assert_eq!(c, [RED, RED, RED, NONE, NONE], "{turned}");
    }
}

#[test]
fn comments_in_styles_hold_no_comments() {
    let c = at(
        r#"<rect width="20" height="20" style="fill:red /* a /* b */"/><rect x="30" width="20" height="20" style="/* x */ fill: /* y */ blue /* z */;"/>"#,
        [(5, 5), (35, 5)],
    );
    assert_eq!(c, [RED, BLUE]);
}

#[test]
fn photos_inside_are_turned_as_they_say() {
    // Red on the left, blue on the right, to be turned to the right: then
    // red is at the top.
    let png = image::draw_png(8, 4, |x, _| if x < 4 { RED } else { BLUE });
    let exif = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    let tagged = [b"eXIf", &exif[..]].concat();
    let part = [
        &(exif.len() as u32).to_be_bytes()[..],
        &tagged,
        &kheru_ooxml::zip::crc32(&tagged).to_be_bytes(),
    ]
    .concat();
    let png = [&png[..33], &part, &png[33..]].concat();
    // The notes are gone, and how it is turned is still there.
    for data in [png.clone(), kheru_ooxml::notes::plain_picture(png)] {
        let c = at(
            &format!(
                r#"<image width="40" height="80" href="data:image/png;base64,{}"/>"#,
                base64(&data)
            ),
            [(5, 10), (35, 10), (5, 70), (35, 70)],
        );
        assert_eq!(c, [RED, RED, BLUE, BLUE]);
    }
}
