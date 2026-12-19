//! Formulas in lines of text, in tables and as elements.

mod common;
use common::{sound, text};
use kheru::{Assets, Limits, Output, Problem, check, render};
use serde_json::{Value, json};

fn make(doc: &Value) -> (Output, String) {
    let out = render(
        doc.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    let slide = text(&sound(&out.pptx), "/ppt/slides/slide1.xml");
    (out, slide)
}

fn problems(doc: &Value) -> Vec<Problem> {
    check(
        doc.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .err()
    .map(|f| f.problems)
    .unwrap_or_default()
}

fn equation(tex: &str) -> Value {
    json!({"kheru": 1, "slides": [{"title": "T", "equation": tex}]})
}

/// The formula of the slide, without the properties of its letters.
fn formula(tex: &str) -> String {
    let (_, slide) = make(&equation(tex));
    let from = slide.find("<m:oMath>").unwrap();
    let mut rest = &slide[from..slide.find("</m:oMath>").unwrap()];
    let mut out = String::new();
    while let Some(at) = rest.find("<a:rPr") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let tag = rest.find('>').unwrap();
        let end = if rest[..tag].ends_with('/') {
            tag + 1
        } else {
            rest.find("</a:rPr>").unwrap() + 8
        };
        rest = &rest[end..];
    }
    out.push_str(rest);
    out.replace("<m:ctrlPr></m:ctrlPr>", "")
}

#[test]
fn a_formula_is_written_for_programs_that_know_them_and_for_others() {
    let (out, slide) = make(&equation("a^2 + b^2 = c^2"));
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let choice = slide.find(r#"Requires="a14""#).unwrap();
    let fallback = slide.find("<mc:Fallback>").unwrap();
    assert!((choice..fallback).contains(&slide.find("<m:oMathPara").unwrap()));
    assert!(slide[fallback..].contains("<a:t>a^2 + b^2 = c^2</a:t>"));
    assert!(!slide[fallback..].contains("<m:oMath"));
    assert!(slide.contains(r#"descr="a^2 + b^2 = c^2""#));
}

#[test]
fn every_structure_of_the_notation_has_its_own() {
    for (tex, parts) in [
        (r"\frac{a}{b}", &["<m:f>", "<m:num>", "<m:den>"][..]),
        (r"\binom{n}{k}", &["<m:d>", r#"<m:type m:val="noBar"/>"#]),
        (r"\sqrt{x}", &["<m:rad>", r#"<m:degHide m:val="1"/>"#]),
        (r"\sqrt[3]{x}", &["<m:deg><m:r>"]),
        (r"x_1", &["<m:sSub>"]),
        (r"x_1^2", &["<m:sSubSup>"]),
        (
            r"\sum_{i=1}^n i + 1",
            &[r#"<m:chr m:val="∑"/><m:limLoc m:val="undOvr"/>"#],
        ),
        (r"\int_0^1 x", &[r#"<m:limLoc m:val="subSup"/>"#]),
        (r"\lim_{x \to 0} x", &["<m:func>", "<m:limLow>"]),
        (r"\hat{x}", &["<m:acc>"]),
        (r"\overline{x}", &["<m:bar>"]),
        (r"\underbrace{x}_{n}", &["<m:groupChr>", "<m:phant>"]),
        (r"{}^{14}_{6}C", &["<m:sPre>"]),
        (
            r"\left( x \middle| y \right]",
            &[r#"<m:sepChr m:val="|"/>"#],
        ),
        (r"\begin{pmatrix} 1 & 2 \end{pmatrix}", &["<m:mr>", "<m:d>"]),
        (r"a &= b \\ &= c", &["<m:eqArr>", "&amp;="]),
        (r"\begin{cases} 1 & x \\ 2 & y \end{cases}", &["<m:eqArr>"]),
        (r"\boxed{x}", &["<m:borderBox>"]),
        (r"\text{for all}", &["<m:nor/>"]),
        (r"\sin x", &["<m:fName>"]),
    ] {
        let xml = formula(tex);
        for part in parts {
            assert!(xml.contains(part), "{tex}: {part} in {xml}");
        }
    }
    // What is added up ends at the next plus.
    let sum = formula(r"\sum_i a_i + 1");
    assert!(sum.find("</m:nary>").unwrap() < sum.find('+').unwrap());
}

/// PowerPoint loses letters, and cannot save the file any more, when a run
/// holds letters of two alphabets.
#[test]
fn letters_of_two_alphabets_never_share_a_run() {
    let (_, slide) = make(&equation(
        r"i\pi \nabla\times\mathbf{E}\mathbb{R}\mathfrak{g}\mathbf{1}\mathsf{2} \text{a 😀 b}",
    ));
    let block = |c: char| match u32::from(c) {
        0..=0xFFFF => 0,
        c @ 0x1D400..=0x1D6A3 => 1 + (c - 0x1D400) / 52,
        c @ 0x1D6A8..=0x1D7CB => 100 + (c - 0x1D6A8) / 58,
        c @ 0x1D7CE..=0x1D7FF => 200 + (c - 0x1D7CE) / 10,
        _ => 300,
    };
    let mut runs = 0;
    for run in slide.split("<m:t>").skip(1) {
        let run = &run[..run.find("</m:t>").unwrap()];
        let first = block(run.chars().next().unwrap());
        assert!(run.chars().all(|c| block(c) == first), "{run}");
        runs += 1;
    }
    assert!(runs > 8);
}

#[test]
fn formulas_stand_in_lines_tables_and_notes() {
    let math = json!({"type": "math", "tex": "x^2", "alt": "x squared"});
    let (out, slide) = make(&json!({"kheru": 1, "slides": [{
        "title": ["Why ", math], "bullets": [["See ", math, " here"], math],
        "table": {"rows": [["a", math]]}, "notes": ["Say ", math]}]}));
    // The title, the bullets and the table, each once for either reader.
    assert_eq!(slide.matches("<mc:AlternateContent").count(), 3);
    assert_eq!(slide.matches("<a14:m>").count(), 4);
    assert_eq!(slide.matches("x squared").count(), 4);
    // One that has the paragraph to itself says where it stands.
    assert_eq!(slide.matches(r#"<m:jc m:val="left"/>"#).count(), 2);
    let notes = text(&sound(&out.pptx), "/ppt/notesSlides/notesSlide1.xml");
    assert!(notes.contains("x squared") && !notes.contains("m:oMath"));
}

#[test]
fn mistakes_are_told_with_their_place() {
    let found = problems(&equation(r"\frc{a}{b}"));
    assert_eq!(found[0].path, "/slides/0/equation");
    assert_eq!(found[0].hint.as_deref(), Some("did you mean \\frac?"));
    let found = problems(&json!({"kheru": 1, "slides": [{"title": "T",
        "bullets": [["a ", {"type": "math", "tex": "x^"}]]}]}));
    assert_eq!(found[0].path, "/slides/0/bullets/0/1/tex");
    for bad in [
        "",
        "  ",
        "{",
        r"\left(",
        r"\color{nothing}x",
        &"{".repeat(60),
        &"x".repeat(4001),
        &format!(r"\begin{{matrix}}{}\end{{matrix}}", "&".repeat(64)),
        &"\\\\ x".repeat(101),
    ] {
        assert_eq!(problems(&equation(bad)).len(), 1, "{bad}");
    }
    let (out, _) = make(&equation(r"\begin{array}{c|c} a & b \end{array}"));
    assert!(out.warnings[0].message.contains("lines between"));
}

#[test]
fn colours_in_a_formula_have_to_be_readable() {
    let (out, slide) = make(&equation(r"\textcolor{accent2}{a} + b"));
    assert!(slide.contains(r#"<a:schemeClr val="accent2"/>"#));
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let (out, _) = make(&equation(r"\textcolor{#ffffee}{a} + b"));
    assert!(out.warnings[0].message.contains("contrast"));
}

#[test]
fn a_formula_fits_its_room_or_says_so() {
    let size = |slide: &str| -> i32 {
        let at = slide.find("<a14:m>").unwrap();
        let at = at + slide[at..].find("sz=\"").unwrap() + 4;
        slide[at..at + slide[at..].find('"').unwrap()]
            .parse()
            .unwrap()
    };
    let of = |n: usize| equation(&vec!["a"; n].join("+"));
    let (_, short) = make(&of(3));
    let (_, long) = make(&of(30));
    assert!(
        size(&short) > size(&long),
        "{} {}",
        size(&short),
        size(&long)
    );
    let (out, _) = make(&of(120));
    assert!(
        out.warnings
            .iter()
            .any(|w| w.message.contains("the formula needs"))
    );
}

#[test]
fn many_parts_reach_the_limit() {
    let limits = Limits {
        max_runs: 500,
        ..Limits::default()
    };
    let doc = equation(&"x+".repeat(400)).to_string();
    let err = render(doc.as_bytes(), &Assets::new(), &limits).unwrap_err();
    assert!(err.problems[0].message.contains("500"), "{err}");
}
