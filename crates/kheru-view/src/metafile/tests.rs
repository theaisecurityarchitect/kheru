use std::time::Instant;

use super::*;

const OWN: &[u8] = include_bytes!("../../tests/metafiles/own.emf");
const PLUS: &[u8] = include_bytes!("../../tests/metafiles/plus.emf");
const OLD: &[u8] = include_bytes!("../../tests/metafiles/own.wmf");
const UP: &[u8] = include_bytes!("../../tests/metafiles/lomet.emf");

/// Draws a metafile and gives the colour at places of its sheet.
fn at<const N: usize>(data: &[u8], sheet: Point, places: [Point; N]) -> [[u8; 4]; N] {
    let drawing = to_svg(data, None).unwrap();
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
    let drawing = to_svg(OWN, None).unwrap();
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
    let drawing = to_svg(PLUS, None).unwrap();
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
    let svg = to_svg(OLD, None).unwrap().svg;
    assert!(svg.contains("Georgia Größe 28") && svg.contains("Привет"));
}

#[test]
fn numbers_that_grow_upwards_leave_text_upright() {
    let drawing = to_svg(UP, None).unwrap();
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
            let _ = to_svg(&data[..cut], None);
        }
        for at in (0..data.len()).step_by(5) {
            for value in [0, 0x7F, 0x80, 0xFF] {
                let mut bad = data.to_vec();
                bad[at] = value;
                if let Ok(d) = to_svg(&bad, None)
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

fn ints(v: &[i32]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A record of an EMF: its kind and what follows its size.
fn record(kind: i32, parts: &[&[u8]]) -> Vec<u8> {
    let mut body = parts.concat();
    body.resize(body.len().next_multiple_of(4), 0);
    let mut out = ints(&[kind, body.len() as i32 + 8]);
    out.extend(body);
    out
}

/// An EMF whose sheet is 100 by 100 dots large.
fn emf(records: &[Vec<u8>]) -> Vec<u8> {
    let mut head = ints(&[0, 0, 100, 100, 0, 0, 2600, 2600]);
    head.extend(b" EMF");
    head.resize(64, 0);
    head.extend(ints(&[1000, 1000, 260, 260]));
    head.resize(100, 0);
    let mut out = record(1, &[&head]);
    out.extend(records.concat());
    out.extend(record(14, &[&ints(&[0, 16, 20])]));
    out
}

/// A record with those of GDI+, each with its kind and flags.
fn plus_of(records: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
    let mut all = b"EMF+".to_vec();
    for (kind, flags, body) in records {
        all.extend(kind.to_le_bytes());
        all.extend(flags.to_le_bytes());
        all.extend(ints(&[body.len() as i32 + 12, body.len() as i32]));
        all.extend(body);
    }
    record(70, &[&ints(&[all.len() as i32]), &all])
}

fn floats(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn red_brush() -> Vec<u8> {
    [
        record(39, &[&ints(&[1, 0, 0x0000FF, 0])]),
        record(37, &[&ints(&[1])]),
        // No pen.
        record(37, &[&ints(&[8 | i32::MIN])]),
    ]
    .concat()
}

fn rectangle(at: [i32; 4]) -> Vec<u8> {
    record(43, &[&ints(&at)])
}

const RED: [u8; 4] = [255, 0, 0, 255];

#[test]
fn the_same_part_cut_out_again_and_again_stays() {
    let cut = record(30, &[&ints(&[10, 10, 50, 50])]);
    let mut all = vec![red_brush()];
    all.extend(std::iter::repeat_n(cut, 300));
    // One within it, put aside and taken back.
    all.push(record(33, &[]));
    all.push(record(30, &[&ints(&[0, 40, 90, 90])]));
    all.push(record(34, &[&ints(&[-1])]));
    all.push(rectangle([0, 0, 100, 100]));
    let data = emf(&all);
    let seen = at(
        &data,
        (100.0, 100.0),
        [(20.0, 20.0), (48.0, 48.0), (70.0, 70.0)],
    );
    assert_eq!(seen, [RED, RED, NONE]);
    assert!(to_svg(&data, None).unwrap().svg.len() < 2000);
}

#[test]
fn parts_are_cut_out_in_every_way_of_gdi_plus() {
    let area = |x: f32, y: f32, w: f32, h: f32| floats(&[x, y, w, h]);
    let clip = |how: u16, a: Vec<u8>| (0x4032, how << 8, a);
    let fill = (
        0x400A,
        0x8000,
        [
            ints(&[0xFFFF_0000_u32 as i32, 1]),
            area(0.0, 0.0, 100.0, 100.0),
        ]
        .concat(),
    );
    let head = (0x4001, 0, ints(&[0xDBC0_1002_u32 as i32, 0, 96, 96]));
    // To the left, in both, to the right.
    let places = [(20.0, 50.0), (50.0, 50.0), (80.0, 50.0)];
    let see = |first: Option<u16>, how: u16| {
        let mut all = vec![head.clone()];
        if let Some(first) = first {
            all.push(clip(first, area(10.0, 10.0, 50.0, 80.0)));
        }
        all.push(clip(how, area(40.0, 10.0, 50.0, 80.0)));
        all.push(fill.clone());
        at(&emf(&[plus_of(&all)]), (100.0, 100.0), places).map(|c| c == RED)
    };
    assert_eq!(see(Some(0), 0), [false, true, true]);
    assert_eq!(see(Some(0), 1), [false, true, false]);
    assert_eq!(see(Some(0), 2), [true, true, true]);
    assert_eq!(see(Some(0), 3), [true, false, true]);
    assert_eq!(see(Some(0), 4), [true, false, false]);
    assert_eq!(see(Some(0), 5), [false, false, true]);
    assert_eq!(see(None, 3), [true, false, false]);
    assert_eq!(see(None, 5), [false, false, false]);

    // A region of two parts, within what drawing was kept to before.
    let part = |x: f32, w: f32| [ints(&[0x1000_0000]), area(x, 0.0, w, 100.0)].concat();
    let region = [ints(&[0, 2, 2]), part(0.0, 30.0), part(70.0, 30.0)].concat();
    let data = emf(&[plus_of(&[
        head,
        (0x4008, 4 << 8, region),
        clip(0, area(0.0, 0.0, 100.0, 60.0)),
        (0x4034, 1 << 8, Vec::new()),
        fill,
    ])]);
    let places = [(20.0, 50.0), (50.0, 50.0), (80.0, 50.0), (20.0, 80.0)];
    let seen = at(&data, (100.0, 100.0), places).map(|c| c == RED);
    assert_eq!(seen, [true, false, true, false]);
}

#[test]
fn plain_records_between_those_of_gdi_plus_are_drawn() {
    let head = (0x4001, 0, ints(&[0xDBC0_1002_u32 as i32, 0, 96, 96]));
    let data = emf(&[
        plus_of(&[head, (0x4004, 0, Vec::new())]),
        red_brush(),
        rectangle([10, 10, 50, 50]),
        plus_of(&[(0x4002, 0, Vec::new())]),
        rectangle([60, 60, 90, 90]),
    ]);
    let seen = at(&data, (100.0, 100.0), [(30.0, 30.0), (75.0, 75.0)]);
    assert_eq!(seen, [RED, NONE]);
}

fn bitmap_head(w: i32, h: i32) -> Vec<u8> {
    let mut out = ints(&[40, w, h]);
    out.extend([1, 0, 1, 0]);
    out.extend(ints(&[0, 0, 0, 0, 2, 0, 0, 0xFF_FFFF]));
    out
}

#[test]
fn small_metafiles_cannot_ask_for_endless_work() {
    let begin = Instant::now();
    // A large bitmap that is not there.
    let head = bitmap_head(8000, 8000);
    let at = ints(&[
        0, 0, 10, 10, 0, 0, 0, 0, 1, 1, 80, 48, 128, 4, 0, 0xCC_0020, 10, 10,
    ]);
    let lie = emf(&vec![record(81, &[&at, &head, &[255; 4]]); 100]);
    let notes = to_svg(&lie, None).unwrap().notes;
    assert!(notes.iter().any(|n| n.contains("too large")), "{notes:?}");

    // Bitmaps that are there, but of which nothing is shown: the room for
    // them ends.
    let (w, h) = (4096, 4096);
    let (head, bits) = (bitmap_head(w, h), vec![0xAA; 4096 * 512]);
    let at = ints(&[
        0,
        0,
        10,
        10,
        0,
        0,
        9000,
        9000,
        1,
        1,
        80,
        48,
        128,
        4096 * 512,
        0,
        0xCC_0020,
        10,
        10,
    ]);
    let many = emf(&vec![record(81, &[&at, &head, &bits]); 12]);
    let notes = to_svg(&many, None).unwrap().notes;
    assert!(notes.iter().any(|n| n.contains("too large")), "{notes:?}");

    // Many texts that all name the same blanks.
    let (count, length) = (20_000, 100_000);
    let mut texts = ints(&[0, 0, 10, 10, 1]);
    texts.extend(floats(&[1.0, 1.0]));
    texts.extend(ints(&[count]));
    for _ in 0..count {
        texts.extend(ints(&[0, 0, length, 40 + count * 40, 0, 0, 0, 0, 0, 0]));
    }
    texts.extend([32, 0].repeat(length as usize));
    let notes = to_svg(&emf(&[record(97, &[&texts])]), None).unwrap().notes;
    assert_eq!(notes, ["the end of a very large metafile"]);

    // When there is no time, nothing is drawn, and that is said.
    let data = emf(&vec![rectangle([0, 0, 9, 9]); 100]);
    let notes = to_svg(&data, Some(begin)).unwrap().notes;
    assert_eq!(notes, ["the end of a very large metafile"]);
    assert!(begin.elapsed().as_secs() < 60, "{:?}", begin.elapsed());
}

#[test]
fn long_text_of_gdi_plus_is_broken_into_lines_in_time() {
    let word = "Wort ".repeat(40_000);
    let units: Vec<u8> = word.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let font = [
        floats(&[0.0, 10.0]),
        ints(&[0, 0, 0, 5]),
        "Arial".encode_utf16().flat_map(u16::to_le_bytes).collect(),
    ]
    .concat();
    let text = [
        ints(&[0xFF00_0000_u32 as i32, 9, units.len() as i32 / 2]),
        floats(&[0.0, 0.0, 1.0e5, 100.0]),
        units,
    ]
    .concat();
    let head = (0x4001, 0, ints(&[0xDBC0_1002_u32 as i32, 0, 96, 96]));
    let begin = Instant::now();
    let d = to_svg(
        &emf(&[plus_of(&[
            head,
            (0x4008, 6 << 8, font),
            (0x401C, 0x8000, text),
        ])]),
        None,
    )
    .unwrap();
    assert!(d.svg.matches("<text").count() > 5, "{:?}", d.notes);
    assert!(begin.elapsed().as_secs() < 20, "{:?}", begin.elapsed());
}
