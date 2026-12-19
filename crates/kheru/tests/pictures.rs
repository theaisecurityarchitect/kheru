//! Slides drawn as pictures: what is to be seen, and that files someone
//! made up do no harm.

mod common;
use std::time::{Duration, Instant};

use common::{sound, text};
use kheru::{Assets, render};
use kheru_ooxml::opc::Package;
use kheru_view::{Limits, Options, Picture, count, draw, sheet};

fn assets() -> Assets {
    let mut all = Assets::new();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let name = entry.file_name().into_string().unwrap();
        if !name.ends_with(".json") {
            all.insert(name, std::fs::read(entry.path()).unwrap());
        }
    }
    all
}

fn make(json: &str) -> Vec<u8> {
    render(json.as_bytes(), &assets(), &kheru::Limits::default())
        .unwrap_or_else(|f| panic!("{f}"))
        .pptx
}

fn small() -> Options {
    Options {
        width: 320,
        slides: Vec::new(),
    }
}

fn one(json: &str) -> Picture {
    let options = Options {
        width: 1280,
        slides: vec![1],
    };
    draw(&make(json), &options, &Limits::default())
        .unwrap()
        .remove(0)
}

/// The colour at a place given in shares of the slide.
fn at(p: &Picture, x: f64, y: f64) -> [u8; 3] {
    let i = ((y * p.height as f64) as usize * p.width + (x * p.width as f64) as usize) * 4;
    [p.pixels[i], p.pixels[i + 1], p.pixels[i + 2]]
}

#[test]
fn every_example_is_drawn() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let name = entry.file_name().into_string().unwrap();
        if !name.ends_with(".json") {
            continue;
        }
        let pptx = make(&std::fs::read_to_string(entry.path()).unwrap());
        let limits = Limits::default();
        let pictures = draw(&pptx, &small(), &limits).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(pictures.len(), count(&pptx, &limits).unwrap());
        for p in &pictures {
            assert_eq!((p.width, p.height), (320, 180), "{name}");
            assert_eq!(p.pixels.len(), 320 * 180 * 4);
            // Something is there, and nothing is see-through.
            let first = &p.pixels[..4];
            assert!(
                p.pixels.as_chunks::<4>().0.iter().any(|c| c != first),
                "{name}"
            );
            assert!(
                p.pixels.as_chunks::<4>().0.iter().all(|c| c[3] == 255),
                "{name}"
            );
            assert_eq!(p.notes, Vec::<String>::new(), "{name}, slide {}", p.number);
        }
        seen += 1;
    }
    assert!(seen >= 12);
}

#[test]
fn shapes_are_where_the_json_puts_them() {
    let p = one(r##"{"kheru": 1, "slides": [{"layout": "blank",
        "background": "#102030", "elements": [
        {"type": "shape", "x": 96, "y": 54, "width": 192, "height": 108, "fill": "#ff0000"},
        {"type": "shape", "shape": "ellipse", "x": 480, "y": 270, "width": 192, "height": 108, "fill": "#00ff00"}
        ]}]}"##);
    assert_eq!(at(&p, 0.05, 0.05), [0x10, 0x20, 0x30]);
    assert_eq!(at(&p, 0.2, 0.2), [255, 0, 0]);
    assert_eq!(at(&p, 0.101, 0.101), [255, 0, 0]);
    assert_eq!(at(&p, 0.6, 0.6), [0, 255, 0]);
    // The corner of what is round stays free.
    assert_eq!(at(&p, 0.505, 0.505), [0x10, 0x20, 0x30]);
}

#[test]
fn the_row_above_a_total_knows_of_its_line() {
    let json = r#"{"kheru": 1, "slides": [{"title": "T", "table": {
        "header": [["A", "B"]], "rows": [["1", "2"], [{"type": "cell", "content": "both", "colspan": 2}]],
        "footer": [["Sum", "3"]]}}]}"#;
    let xml = text(&sound(&make(json)), "/ppt/slides/slide1.xml");
    let rows: Vec<&str> = xml.split("<a:tr ").skip(1).collect();
    let side = |row: &str, name: &str| {
        let start = row.find(&format!("<a:{name}")).unwrap();
        let end = row[start..].find(&format!("</a:{name}>")).unwrap();
        row[start + name.len() + 3..start + end].to_owned()
    };
    let above = side(rows[3], "lnT");
    assert!(above.contains("solidFill"), "{above}");
    assert_eq!(side(rows[2], "lnB"), above);
}

#[test]
fn limits_are_kept() {
    let pptx = make(r#"{"kheru": 1, "slides": [{"title": "One"}, {"title": "Two"}]}"#);
    let run = |width: usize, slides: &[usize], limits: &Limits| {
        let options = Options {
            width,
            slides: slides.to_vec(),
        };
        draw(&pptx, &options, limits)
    };
    let limits = Limits::default();
    assert_eq!(run(100, &[2], &limits).unwrap()[0].number, 2);
    for (width, slides) in [
        (8, &[1][..]),
        (9000, &[1]),
        (usize::MAX, &[1]),
        (100, &[3]),
        (100, &[0]),
    ] {
        assert!(run(width, slides, &limits).is_err(), "{width} {slides:?}");
    }
    let few = Limits {
        max_slides: 1,
        ..Limits::default()
    };
    assert!(run(100, &[], &few).is_err());
    let hurry = Limits {
        max_time: Duration::ZERO,
        ..Limits::default()
    };
    assert!(run(100, &[], &hurry).unwrap_err().contains("too long"));
    assert!(draw(b"not a file", &small(), &limits).is_err());
}

#[test]
fn pictures_stand_side_by_side() {
    let pptx = make(r#"{"kheru": 1, "slides": [{"title": "1"}, {"title": "2"}, {"title": "3"}]}"#);
    let all = draw(&pptx, &small(), &Limits::default()).unwrap();
    let s = sheet(&all, 2).unwrap();
    assert!(s.width > 640 && s.height > 360 && s.width < 720 && s.height < 420);
    assert_eq!(s.pixels.len(), s.width * s.height * 4);
    assert!(sheet(&[], 2).is_none());
    assert_eq!(&s.png().unwrap()[1..4], b"PNG");
}

/// Numbers in a fixed order that looks like none.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

const WILD: &[&str] = &[
    "",
    "0",
    "-1",
    "1",
    "-99999999999999999999",
    "9223372036854775807",
    "2147483647",
    "1e308",
    "NaN",
    "inf",
    "0.0000001",
    "16200000",
    "\u{1F600}",
    "rId1",
    "true",
];

/// Puts something else into some attributes and numbers.
fn spoil(xml: &str, dice: &mut Dice) -> String {
    let places: Vec<(usize, usize)> = xml
        .match_indices("=\"")
        .filter_map(|(i, _)| {
            let start = i + 2;
            Some((start, start + xml[start..].find('"')?))
        })
        .filter(|(s, e)| !xml[*s..*e].contains("://"))
        .collect();
    let mut chosen: Vec<(usize, usize)> = (0..1 + dice.roll(12))
        .filter_map(|_| places.get(dice.roll(places.len())).copied())
        .collect();
    chosen.sort_unstable();
    chosen.dedup();
    let mut out = String::new();
    let mut last = 0;
    for (s, e) in chosen {
        out.push_str(&xml[last..s]);
        out.push_str(WILD[dice.roll(WILD.len())]);
        last = e;
    }
    out.push_str(&xml[last..]);
    out
}

#[test]
fn spoiled_files_neither_crash_nor_take_long() {
    let limits = Limits {
        max_time: Duration::from_secs(5),
        ..Limits::default()
    };
    let options = Options {
        width: 160,
        slides: Vec::new(),
    };
    let rounds = std::env::var("KHERU_ROUNDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(6);
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    for name in [
        "gallery",
        "drawings",
        "technical",
        "business-figures",
        "effects",
        "diagrams",
    ] {
        let json = std::fs::read_to_string(format!("{dir}/{name}.json")).unwrap();
        let whole = Package::read(&make(&json), &kheru_ooxml::Limits::default()).unwrap();
        let parts: Vec<String> = whole
            .names()
            .filter(|n| n.ends_with(".xml") && n.starts_with("/ppt/"))
            .map(str::to_owned)
            .collect();
        for round in 0..rounds {
            let mut pkg = whole.clone();
            for part in &parts {
                if dice.roll(3) > 0 {
                    let xml = spoil(&text(&pkg, part), &mut dice);
                    pkg.get_mut(part).unwrap().data = xml.into_bytes();
                }
            }
            let start = Instant::now();
            let _ = draw(&pkg.write().unwrap(), &options, &limits);
            let took = start.elapsed();
            assert!(took < Duration::from_secs(60), "{name} {round}: {took:?}");
        }
    }
}
