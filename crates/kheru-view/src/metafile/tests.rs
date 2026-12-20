use std::time::Instant;

use super::*;

const OWN: &[u8] = include_bytes!("../../tests/metafiles/own.emf");
const PLUS: &[u8] = include_bytes!("../../tests/metafiles/plus.emf");
const OLD: &[u8] = include_bytes!("../../tests/metafiles/own.wmf");
const UP: &[u8] = include_bytes!("../../tests/metafiles/lomet.emf");

/// Draws a metafile and gives the colour at places of its sheet.
fn at<const N: usize>(data: &[u8], sheet: Point, places: [Point; N]) -> [[u8; 4]; N] {
    let drawing = to_svg(data).unwrap();
    assert!(drawing.notes.is_empty(), "{:?}", drawing.notes);
    let limits = kheru_ooxml::Limits::default();
    let drawn = crate::svg::draw(drawing.svg.as_bytes(), 1480, 100_000, &limits, None).unwrap();
    let p = drawn.pixels;
    places.map(|(x, y)| {
        let x = (x / sheet.0 * p.width as f64) as usize;
        let y = (y / sheet.1 * p.height as f64) as usize;
        p.data[y * p.width + x]
    })
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 12)
}

const BLUE: [u8; 4] = [0x30, 0x70, 0xC0, 255];
const ORANGE: [u8; 4] = [0xF0, 0xA0, 0x20, 255];
const NONE: [u8; 4] = [0; 4];

#[test]
fn an_emf_is_drawn_call_by_call() {
    let seen = at(
        OWN,
        (740.0, 500.0),
        [
            // A rectangle, its border, outside of a round corner, an ellipse.
            (60.0, 40.0),
            (10.0, 40.0),
            (131.0, 11.0),
            (300.0, 40.0),
            // A polygon, and the hole of two.
            (60.0, 120.0),
            (420.0, 135.0),
            (380.0, 135.0),
            // A gradient within a circle, and outside of it.
            (14.0, 260.0),
            (14.0, 204.0),
            // A picture that was put through a mask, and beside it.
            (570.0, 260.0),
            (525.0, 215.0),
            // Two pieces of a region, and between them.
            (500.0, 450.0),
            (545.0, 450.0),
            (590.0, 450.0),
            // Colours mixed bit by bit.
            (640.0, 430.0),
            (670.0, 450.0),
            (710.0, 480.0),
        ],
    );
    let teal = [0x20, 0xA0, 0xA0, 255];
    let sky = [0x80, 0xC0, 0xF0, 255];
    let want = [
        BLUE,
        [0x20, 0x30, 0x40, 255],
        [255; 4],
        BLUE,
        ORANGE,
        [255; 4],
        ORANGE,
        [0x27, 0x62, 0xBB, 255],
        [255; 4],
        [0xF0, 0x3C, 0x3C, 255],
        sky,
        teal,
        [255; 4],
        teal,
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
    ];
    for (i, (a, b)) in seen.into_iter().zip(want).enumerate() {
        assert!(near(a, b), "{i}: {a:?} {b:?}");
    }
    let drawing = to_svg(OWN).unwrap();
    for text in ["Georgia Größe 28", "Schräg 30 Grad", "hinterlegt"] {
        assert!(drawing.svg.contains(text), "{text}");
    }
    assert!(drawing.families.contains("Georgia"));
}

#[test]
fn gdi_plus_is_drawn_where_there_is_nothing_else() {
    let seen = at(
        PLUS,
        (740.0, 270.0),
        [
            (40.0, 30.0),
            (95.0, 60.0),
            (270.0, 35.0),
            (345.0, 85.0),
            (535.0, 40.0),
            (610.0, 55.0),
            (600.0, 160.0),
            (565.0, 125.0),
        ],
    );
    assert!(near(seen[0], BLUE));
    // Half of it lets through what is beneath.
    assert!(seen[1][3] == 255 && !near(seen[1], BLUE));
    assert!(near(seen[2], NONE));
    assert!(near(seen[3], [0x37, 0x70, 0xC6, 255]), "{:?}", seen[3]);
    assert!(near(seen[4], ORANGE));
    assert!(near(seen[5], [255; 4]), "{:?}", seen[5]);
    assert!(seen[6][3] == 255 && seen[7][3] == 0);
    let drawing = to_svg(PLUS).unwrap();
    assert!(drawing.svg.contains(">Treiber<") && drawing.svg.contains(">umbrochen<"));
}

#[test]
fn an_old_metafile_is_drawn_call_by_call() {
    let seen = at(
        OLD,
        (740.0, 500.0),
        [
            (60.0, 40.0),
            (300.0, 40.0),
            (60.0, 120.0),
            (420.0, 135.0),
            (70.0, 260.0),
            (135.0, 260.0),
        ],
    );
    let teal = [0x20, 0xA0, 0xA0, 255];
    for (a, b) in seen.into_iter().zip([BLUE, BLUE, BLUE, NONE, teal, NONE]) {
        assert!(near(a, b), "{a:?} {b:?}");
    }
    let svg = to_svg(OLD).unwrap().svg;
    assert!(svg.contains("Georgia Größe 28") && svg.contains("Привет"));
}

#[test]
fn numbers_that_grow_upwards_leave_text_upright() {
    let drawing = to_svg(UP).unwrap();
    let text = drawing.svg.split("<text").nth(1).unwrap();
    let m = text.split("matrix(").nth(1).unwrap();
    let m: Vec<f64> = m
        .split([' ', ')'])
        .take(4)
        .map(|v| v.parse().unwrap())
        .collect();
    assert!(m[0] > 0.0 && m[3] > 0.0, "{m:?}");
}

#[test]
fn damaged_metafiles_do_no_harm() {
    let limits = kheru_ooxml::Limits::default();
    let begin = Instant::now();
    for data in [OWN, PLUS, OLD, UP] {
        for cut in (0..data.len()).step_by(61) {
            let _ = to_svg(&data[..cut]);
        }
        for at in (0..data.len()).step_by(5) {
            for value in [0, 0x7F, 0x80, 0xFF] {
                let mut bad = data.to_vec();
                bad[at] = value;
                if let Ok(d) = to_svg(&bad)
                    && at % 35 == 0
                {
                    assert!(kheru_ooxml::xml::parse(d.svg.as_bytes(), &limits).is_ok());
                }
            }
        }
    }
    assert!(begin.elapsed().as_secs() < 120);
}

#[test]
fn letters_of_old_code_pages_are_known() {
    assert_eq!(wmf::ansi(b"Gr\xF6\xDFe \x80", 0), "Größe €");
    assert_eq!(wmf::ansi(b"\xCF\xF0\xE8", 204), "При");
    assert_eq!(wmf::ansi(b"\xC1\xDC", 161), "Αά");
    assert_eq!(wmf::ansi(b"\xA3\xF3\x9C", 238), "Łóś");
    assert_eq!(wmf::ansi(b"\xDD\xFE", 162), "İş");
}
