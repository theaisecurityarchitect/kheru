//! What the fuzz targets share.

use std::sync::OnceLock;
use std::time::Duration;

use kheru::{Assets, Limits, Output, Problem};
use kheru_ooxml::opc::Package;

#[path = "../crates/kheru/tests/common/mod.rs"]
pub mod common;

/// Limits that keep one run short. They are low enough to be reached.
pub fn limits() -> Limits {
    let mut limits = Limits {
        max_input_bytes: 1 << 18,
        max_slides: 30,
        max_values: 20_000,
        max_elements: 500,
        max_shapes_per_slide: 400,
        max_paragraphs: 2_000,
        max_runs: 5_000,
        max_total_chart_points: 5_000,
        max_effects: 1_000,
        max_picture_side: 2_000,
        max_time: Some(Duration::from_secs(8)),
        ..Limits::default()
    };
    limits.package = package_limits();
    limits.data.max_nodes = 20_000;
    limits.data.max_bytes = 1 << 20;
    limits
}

/// The same for a file that is read.
pub fn package_limits() -> kheru_ooxml::Limits {
    kheru_ooxml::Limits {
        max_archive_bytes: 4 << 20,
        max_part_bytes: 8 << 20,
        max_total_bytes: 32 << 20,
        max_xml_nodes: 100_000,
        ..kheru_ooxml::Limits::default()
    }
}

/// The presentation the targets `part` and `change` begin with. It has
/// something of everything that is read again.
pub fn base() -> &'static Package {
    static BASE: OnceLock<Package> = OnceLock::new();
    BASE.get_or_init(|| {
        let out = kheru::render(include_bytes!("base.json"), &pictures(), &Limits::default())
            .unwrap_or_else(|f| panic!("{f}"));
        common::sound(&out.pptx)
    })
}

/// Pictures a presentation may name.
pub fn pictures() -> Assets {
    let mut assets = Assets::new();
    assets.insert(
        "logo.png".into(),
        kheru_ooxml::image::solid_png(4, 3, [200, 30, 30, 255]),
    );
    assets.insert(
        "plant.svg".into(),
        include_bytes!("../examples/plant.svg").to_vec(),
    );
    assets
}

/// Renders, and checks what must hold for every presentation.
pub fn render(json: &[u8], assets: &Assets) -> Option<Output> {
    render_from(json, assets, true)
}

/// The same from a file that may not hold together.
fn render_from(json: &[u8], assets: &Assets, was_sound: bool) -> Option<Output> {
    match kheru::render(json, assets, &limits()) {
        Ok(out) => {
            told(&out.warnings);
            told(&out.advice);
            if was_sound {
                common::sound(&out.pptx);
            }
            draw(&out.pptx);
            Some(out)
        }
        Err(f) => {
            assert!(!f.problems.is_empty(), "refused without a reason");
            told(&f.problems);
            None
        }
    }
}

/// Draws the slides of a file, small ones.
pub fn draw(pptx: &[u8]) {
    let limits = kheru_view::Limits {
        package: package_limits(),
        max_slides: 30,
        max_shapes: 2_000,
        max_side: 2_000,
        max_pixels_kept: 8_000_000,
        max_time: Duration::from_secs(8),
        ..kheru_view::Limits::default()
    };
    let options = kheru_view::Options {
        width: 160,
        slides: Vec::new(),
    };
    let _ = kheru_view::draw(pptx, &options, &limits);
}

/// Messages are short and cannot steer a terminal.
fn told(problems: &[Problem]) {
    for p in problems {
        let text = p.to_string();
        assert!(
            !text.chars().any(|c| c != '\n' && kheru::steers(c)),
            "a message that steers: {text:?}"
        );
        assert!(text.len() < 10_000, "a message of {} bytes", text.len());
    }
}

const CHANGE: &str = r##"{"kheru": 1, "edit": "report.pptx", "changes": [
    {"replace": {"Plan": "Draft"}},
    {"slide": 1, "title": "Changed", "notes": "Other notes"},
    {"slide": 2, "charts": {"Sales": {"alt": "x", "categories": ["a", "b", "c"], "series": [{"values": [1, 2, 3]}, {"values": [3, 2, 1]}]}}},
    {"slide": 4, "tables": {"Costs": {"rows": [["1", "2"], ["3", "4"], ["5", "6"]]}}},
    {"slide": 2, "copy": true, "after": 5},
    {"after": 1, "add": {"title": "New", "bullets": ["One"]}},
    {"slide": 3, "remove": true}
]}"##;
const TEMPLATE: &str = r#"{"kheru": 1, "template": "report.pptx", "slides": [
    {"title": "New", "bullets": ["One", "Two"], "notes": "Say it"},
    {"title": "Numbers", "chart": {"kind": "column", "alt": "x", "categories": ["a"], "series": [{"values": [1]}]}}
]}"#;

/// Uses a file from elsewhere in one of three ways: it is drawn, changed or
/// taken as a template. One way for each run keeps the runs short. With
/// `KEEP=a.pptx` in the environment the file is kept, to look at a finding.
pub fn use_file(file: Vec<u8>, way: u8) {
    if let Some(path) = std::env::var_os("KEEP") {
        std::fs::write(path, &file).expect("the file is kept");
    }
    if way % 3 == 0 {
        return draw(&file);
    }
    let mut assets = pictures();
    let _ = kheru::inspect(&file, &limits());
    // What is wrong with a file before may be wrong with it afterwards.
    let was_sound = common::holds(&file).is_ok();
    assets.insert("report.pptx".into(), file);
    let json = if way % 3 == 1 { CHANGE } else { TEMPLATE };
    render_from(json.as_bytes(), &assets, was_sound);
}
