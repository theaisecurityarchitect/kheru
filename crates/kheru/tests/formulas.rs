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

fn check_tex(tex: &str) -> String {
    kheru::check(
        equation(tex).to_string().as_bytes(),
        &kheru::Assets::new(),
        &kheru::Limits::default(),
    )
    .err()
    .map(|f| f.to_string())
    .unwrap_or_default()
}

#[test]
fn a_formula_is_written_for_programs_that_know_them_and_for_others() {
    let (out, slide) = make(&equation("a^2 + b^2 = c^2"));
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let choice = slide.find(r#"Requires="a14""#).unwrap();
    let fallback = slide.find("<mc:Fallback>").unwrap();
    assert!((choice..fallback).contains(&slide.find("<m:oMathPara").unwrap()));
    assert!(slide[fallback..].contains("<a:t>a² + b² = c²</a:t>"));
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
    assert_eq!(slide.matches("<a:t>x²</a:t>").count(), 4);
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

/// How a formula is put together: what an element works on in square
/// brackets, indices and exponents in round ones, "0" for nothing.
fn built(tex: &str) -> String {
    let xml = formula(tex);
    let mut out = String::new();
    let mut rest = xml.as_str();
    while let Some(at) = rest.find('<') {
        for c in rest[..at].chars() {
            out.push(match u32::from(c) {
                n @ 0x1D44E..=0x1D467 => char::from(b'a' + (n - 0x1D44E) as u8),
                n @ 0x1D434..=0x1D44D => char::from(b'A' + (n - 0x1D434) as u8),
                0x200B => '0',
                _ => c,
            });
        }
        let end = rest.find('>').unwrap();
        out.push_str(match &rest[at + 1..end] {
            "m:sPre" => "pre",
            "m:e" | "m:num" | "m:den" => "[",
            "/m:e" | "/m:num" | "/m:den" => "]",
            "m:sub" => "_(",
            "m:sup" => "^(",
            "/m:sub" | "/m:sup" => ")",
            _ => "",
        });
        rest = &rest[end + 1..];
    }
    out.replace(['\u{2009}', ' '], "")
}

#[test]
fn signs_work_on_what_they_are_meant_for() {
    for (tex, expected) in [
        (r"\sum_i |a+b| + c", "_(i)[|a+b|]+c"),
        (r"\sum_i P(A|B) + c", "_(i)[P(A|B)]+c"),
        (r"|\sum a| + |\sum b|", "|[a]|+|[b]|"),
        (r"\sum \big( a + b \big)", "[(a+b)]"),
        (r"\sin |a+b|", "sin[|a+b|]"),
        (r"\sin(x) y", "sin[(x)]y"),
        (r"\sin\left(x\right) y", "sin[[x]]y"),
        (r"\log n \cdot m", "log[n]⋅m"),
        (r"\int_0^1 \sin x \, dx", "_(0)^(1)[sin[x]dx]"),
        (r"\int_0^1 \sin x dx", "_(0)^(1)[sin[x]dx]"),
        (r"\int x + y \, dx + z", "[x+ydx]+z"),
        (r"\iint f \, dx \, dy + z", "[fdxdy]+z"),
        (r"\int a + b", "[a]+b"),
    ] {
        assert_eq!(built(tex), expected, "{tex}");
    }
}

#[test]
fn scripts_of_nothing_belong_before_only_where_nothing_stands() {
    for (tex, expected) in [
        (r"{}^{14}C", "pre_(0)^(14)[C]"),
        (r"a + {}_b X", "a+pre_(b)^(0)[X]"),
        (r"T^a{}_b + c", "[T]^(a)[0]_(b)+c"),
        (r"R^a{}_b x", "[R]^(a)[0]_(b)x"),
        (r"T{}_b", "T[0]_(b)"),
        (r"{}_a {}^b X", "pre_(a)^(0)[pre_(0)^(b)[X]]"),
        (r"{}_a = b", "[0]_(a)=b"),
    ] {
        assert_eq!(built(tex), expected, "{tex}");
    }
}

#[test]
fn nothing_is_left_empty_where_a_box_would_be_shown() {
    for tex in [
        r"x^{}",
        r"1+\sqrt{}",
        r"1+\hat{}",
        r"1+\boxed{}",
        r"\sum\limits_{}^{n} x",
        r"\left( {} \right)",
        r"\xrightarrow[]{f}",
        r"a &= b \\ \\ &= c",
        r"\begin{array}{ll} a & b \\ & \end{array}",
    ] {
        let xml = formula(tex);
        for tag in ["e", "sub", "sup", "lim", "num", "den"] {
            assert!(
                !xml.contains(&format!("<m:{tag}></m:{tag}>")),
                "{tex}: {xml}"
            );
        }
    }
}

#[test]
fn a_formula_that_shows_nothing_is_a_mistake() {
    for tex in ["$$", "{}", r"\,", "&", r"\phantom{x}", r"\text{ }"] {
        for slide in [
            json!({"title": "T", "equation": tex}),
            json!({"title": "T", "equation": {"tex": tex}}),
            json!({"title": ["T", {"type": "math", "tex": tex}]}),
        ] {
            let found = problems(&json!({"kheru": 1, "slides": [slide]}));
            assert!(
                found.iter().any(|p| p.message.contains("shows nothing")),
                "{tex}: {found:?}"
            );
        }
    }
}

#[test]
fn many_signs_in_a_row_give_a_file_that_can_be_read_again() {
    for tex in [
        format!("{}x", "∑".repeat(400)),
        format!("{}x", r"\sin ".repeat(200)),
        format!("{}x", "{}_a".repeat(300)),
        format!(
            "{}x{}",
            r"\sum\begin{pmatrix}".repeat(29),
            r"\end{pmatrix}".repeat(29)
        ),
    ] {
        let (out, _) = make(&equation(&tex));
        let mut assets = Assets::new();
        assets.insert("a.pptx".into(), out.pptx);
        let change = r#"{"kheru": 1, "edit": "a.pptx", "changes": [{"slide": 1, "title": "N"}]}"#;
        render(change.as_bytes(), &assets, &Limits::default()).unwrap_or_else(|f| panic!("{f}"));
    }
}

#[test]
fn a_changed_slide_says_the_same_in_both_forms() {
    let (out, _) = make(&json!({"kheru": 1, "slides": [{
        "title": ["Why ", {"type": "math", "tex": "x^2"}, " now"], "equation": "a^2 = b"}]}));
    let mut assets = Assets::new();
    assets.insert("a.pptx".into(), out.pptx);
    let edit = |change: Value| {
        let doc = json!({"kheru": 1, "edit": "a.pptx", "changes": [change]});
        let out = render(doc.to_string().as_bytes(), &assets, &Limits::default()).unwrap();
        let slide = text(&sound(&out.pptx), "/ppt/slides/slide1.xml");
        (slide, out.warnings)
    };
    let (slide, _) = edit(json!({"slide": 1, "title": "New title"}));
    assert_eq!(slide.matches("New title").count(), 2);
    assert!(!slide.contains("Why"));

    let (slide, warnings) = edit(json!({"replace": {"now": "then", "a^2": "ZZ", "Why x": "How"}}));
    assert_eq!(slide.matches(" then").count(), 2);
    assert!(!slide.contains("ZZ") && !slide.contains("How"));
    // The title of the file came from the slide, and still says "Why x".
    assert_eq!(warnings.len(), 3, "{warnings:?}");
    assert!(warnings[0].message.contains("properties of the file"));
    assert!(
        warnings[1]
            .to_string()
            .contains("formulas are not searched")
    );
}

#[test]
fn a_formula_stands_where_it_is_put_and_keeps_its_name() {
    let place = json!({"tex": "x", "x": 10, "y": 200, "width": 100, "height": 50, "name": "Eq"});
    for slide in [
        json!({"title": "T", "equation": place}),
        json!({"title": "T", "bullets": ["a"], "equation": place}),
    ] {
        let (_, slide) = make(&json!({"kheru": 1, "slides": [slide]}));
        assert!(
            slide.contains(r#"<a:off x="127000" y="2540000"/><a:ext cx="1270000" cy="635000"/>"#)
        );
        assert!(slide.contains(r#"name="Eq""#));
    }
    let (_, slide) = make(&json!({"kheru": 1, "slides": [{"title": "T", "content": [
        {"type": "equation", "tex": "x", "name": "Eq"},
        {"type": "code", "text": "a\nb", "name": "Source"}]}]}));
    assert!(slide.contains(r#"name="Eq""#) && slide.contains(r#"name="Source""#));
}

#[test]
fn values_of_the_data_are_text_in_a_formula() {
    let with = |tex: &str, v: Value| {
        let doc =
            json!({"kheru": 1, "data": {"v": v}, "slides": [{"title": "T", "equation": tex}]});
        make(&doc).1
    };
    let slide = with("x = {{v}}", json!(r"\frac{a}{b}_1 & 50% ~ $"));
    assert!(!slide.contains("<m:f>") && !slide.contains("<m:sSub>"));
    assert!(slide.contains(r"\frac{a}{b}_1"), "{slide}");
    let slide = with("x = {{v}}", json!(-4.5));
    assert!(slide.contains("4.5") && !slide.contains("<m:nor/>"));
    // A whole formula may come from the data.
    assert!(with("{{v}}", json!(r"\frac{a}{b}")).contains("<m:f>"));
}

#[test]
fn what_is_said_of_a_formula_is_right_and_not_too_long() {
    let (_, slide) = make(&equation(r"a/\frac{b}{c}"));
    assert!(slide.contains(r#"descr="a/(b/c)""#));
    let (out, slide) = make(&json!({"kheru": 1, "slides": [{"title": "T",
        "equation": {"tex": "x", "alt": "a".repeat(5000)}}]}));
    let from = slide.find("descr=\"aaa").unwrap() + 7;
    assert_eq!(slide[from..].find('"').unwrap(), 2000);
    assert!(
        out.warnings[0].message.contains("2000"),
        "{:?}",
        out.warnings
    );
}

#[test]
fn what_is_lost_is_told() {
    for (tex, what) in [
        (r"a \hspace{-1em} b", "less than nothing"),
        (
            r"\begin{aligned}[t] a &= b \\ &= c \end{aligned}",
            "first or last",
        ),
        (
            r"\begin{smallmatrix} a & b \end{smallmatrix}",
            "small matrices",
        ),
    ] {
        let (out, _) = make(&equation(tex));
        assert!(
            out.warnings.iter().any(|w| w.message.contains(what)),
            "{tex}: {:?}",
            out.warnings
        );
    }
    assert!(make(&equation(r"a \! b")).0.warnings.is_empty());
}

#[test]
fn a_size_asked_for_in_a_line_decides_about_limits_and_room() {
    let row = |tex: &str| {
        let (_, slide) = make(&json!({"kheru": 1, "slides": [{"title": "T", "content": [
            {"type": "table", "rows": [["a"], [[{"type": "math", "tex": tex}]]]}]}]}));
        let h: i64 = slide
            .split("<a:tr h=\"")
            .nth(2)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        (h, slide)
    };
    let (plain, _) = row(r"\sum_{i=1}^{n} x");
    let (large, slide) = row(r"\displaystyle\sum_{i=1}^{n} x");
    assert!(large > plain);
    assert!(slide.contains("undOvr"));
    assert!(
        row(r"\begin{dcases}\sum_{i=1}^{n} x\end{dcases}")
            .1
            .contains("undOvr")
    );
}

#[test]
fn a_backslash_that_json_took_is_missed() {
    for (tex, command) in [
        ("\u{c}rac{a}{b}", "frac"),
        ("a \times b", "times"),
        ("\u{8}eta", "beta"),
        ("a \neq b", "neq"),
        ("\\left( x \right)", "right"),
        ("\text{a}", "text"),
    ] {
        let found = problems(&equation(tex));
        let said = found.iter().map(ToString::to_string).collect::<String>();
        assert!(
            said.contains(&format!("missing before \"{command}\"")) && said.contains("twice"),
            "{tex:?}: {said}"
        );
    }
    // Lines and tabs that are only there for the eye.
    make(&equation("a\n\tb \\\\\r\n c"));
}

#[test]
fn a_value_stays_in_one_piece_in_a_formula() {
    let with = |tex: &str, v: Value| {
        let doc =
            json!({"kheru": 1, "data": {"v": v}, "slides": [{"title": "T", "equation": tex}]});
        make(&doc).1
    };
    let whole = |tex: &str| make(&equation(tex)).1;
    for (tex, v, means) in [
        ("x^{{v}}", json!(12), "x^{12}"),
        (r"\frac{{v}}{{v}}", json!(34), r"\frac{34}{34}"),
        (r"\sqrt{{v}}", json!(12), r"\sqrt{12}"),
        ("x_{{v}}", json!(-5), "x_{-5}"),
        (r"a \in{{v}}", json!("t"), r"a \in t"),
        (r"\alpha{{v}}", json!("x"), r"\alpha x"),
        (
            r"\text{Sales {{v}}} = 1",
            json!("N_1"),
            r"\text{Sales N\_1} = 1",
        ),
        (r"\text{{v}} = 1", json!("North"), r"\text{North} = 1"),
        (
            r"\textcolor{ {{v}} }{x}",
            json!("accent2"),
            r"\textcolor{accent2}{x}",
        ),
        ("x = {{v}}", json!("a\tan b"), r"x = \text{a an b}"),
    ] {
        let (got, wanted) = (with(tex, v), whole(means));
        let math = |s: &str| {
            let from = s.find("<m:oMath>").expect("a formula");
            s[from..s.find("</m:oMath>").unwrap()].to_owned()
        };
        assert_eq!(math(&got), math(&wanted), "{tex}");
    }
}

#[test]
fn a_name_like_a_formula_does_not_make_one() {
    let doc = json!({"kheru": 1, "data": {"v": "Nord 50%"},
        "components": {"line": {"params": {"equation": "{{v}}"}, "content": [{"type": "paragraph", "text": "Text: {{equation}}"}]}},
        "slides": [{"title": "T", "content":
            [{"type": "use", "component": "line", "with": {"equation": "a {{v}}"}}]}]});
    let (_, slide) = make(&doc);
    assert!(slide.contains("Text: a Nord 50%"), "{slide}");
}

#[test]
fn every_command_that_lost_its_backslash_is_told() {
    for tex in [
        "\nu",
        "a \ne b",
        "\rightarrow",
        "\tanh x",
        "\rbrace",
        "\tfrac12",
    ] {
        let problems = check_tex(tex);
        assert!(
            problems.contains("backslash is missing"),
            "{tex:?}: {problems}"
        );
    }
    // A line end between two lines is none.
    make(&equation("a = b \\\\\n c = d"));
}

#[test]
fn data_in_a_formula_within_a_sentence_is_text() {
    let show = |tex: &str, v: &str| {
        let doc = json!({"kheru": 1, "data": {"v": v}, "slides": [{"title": "T",
            "content": [{"type": "paragraph", "text": ["a ", {"type": "math", "tex": tex}]}]}]});
        let out = render(
            doc.to_string().as_bytes(),
            &Assets::new(),
            &Limits::default(),
        )
        .unwrap_or_else(|f| panic!("{tex} {v}: {f}"));
        text(&sound(&out.pptx), "/ppt/slides/slide1.xml")
    };
    for v in ["x_y & z", "x y", "12,5 %", "\\frac{1}{2}"] {
        let xml = show("a^{{v}}", v);
        assert!(!xml.contains("<m:f>") && !xml.contains("<m:sSub>"), "{v}");
        assert!(xml.contains("<m:sSup>"), "{v}");
    }
}

#[test]
fn values_stay_within_the_braces_they_are_put_in() {
    let check_it = |tex: &str, v: &str| {
        let doc =
            json!({"kheru": 1, "data": {"v": v}, "slides": [{"title": "T", "equation": tex}]});
        check(
            doc.to_string().as_bytes(),
            &Assets::new(),
            &Limits::default(),
        )
    };
    let sly = "accent2}{\\frac{1}{2}}\\textcolor{red";
    for tex in ["\\textcolor{{v}}{x}", "\\textcolor{ {{v}} }{x}"] {
        let wrong = check_it(tex, sly).unwrap_err().problems;
        assert!(
            wrong.iter().any(|p| p.message.contains("cannot stand")),
            "{wrong:?}"
        );
        assert!(check_it(tex, "accent2").is_ok(), "{tex}");
    }
    // Two braces that are meant do not make it lose its way.
    for tex in ["\\text{Set \\{{a}} of {{v}}}", "a \\\\{{v}}"] {
        if let Err(f) = check_it(tex, "x_1 & y") {
            panic!("{tex}: {f}");
        }
    }
}

#[test]
fn a_line_end_after_the_sign_for_one_is_meant() {
    for (tex, good) in [
        ("a = b \\\\\ne = f", true),
        ("a = b \\\\ \nu = f", true),
        ("a \neq b", false),
    ] {
        let doc = json!({"kheru": 1, "slides": [{"title": "T", "equation": tex}]});
        let found = check(
            doc.to_string().as_bytes(),
            &Assets::new(),
            &Limits::default(),
        );
        assert_eq!(found.is_ok(), good, "{tex:?}");
    }
}

#[test]
fn data_never_becomes_notation_wherever_the_formula_stands() {
    let equation = json!({"title": "T", "equation": "x {{n}}"});
    let used = |component: &str, content: Value, with: Value| {
        json!({"kheru": 1, "data": {"n": "\\frac{1}{2}"},
               "components": {component: {"params": with.clone(), "content": content}},
               "slides": [{"type": "use", "component": component, "with": with}]})
    };
    let mut docs = vec![
        // A whole slide handed over, under any name.
        used("c", json!(["{{s}}"]), json!({"s": equation.clone()})),
        used(
            "c",
            json!(["{{texts}}"]),
            json!({"texts": equation.clone()}),
        ),
        used("c", json!(["{{with}}"]), json!({"with": equation.clone()})),
        // The kind of the element is filled in as well.
        json!({"kheru": 1, "data": {"n": "\\frac{1}{2}"}, "slides": [{"title": "T",
            "content": [{"type": "{{'equation'}}", "tex": "x {{n}}"}]}]}),
    ];
    for name in ["card", "texts", "with", "params", "content"] {
        docs.push(used(name, json!([equation.clone()]), json!({})));
    }
    for doc in docs {
        let (_, slide) = make(&doc);
        assert!(!slide.contains("<m:f>"), "{doc}");
        assert!(slide.contains("frac"), "{doc}");
    }
    // The same for what a parameter is when nothing is given.
    for default in [
        json!("{{n}}"),
        json!("a{{n}}"),
        json!({"title": "T", "equation": "x {{n}}"}),
    ] {
        let content = if default.is_object() {
            json!(["{{v}}"])
        } else {
            json!([{"title": "T", "equation": "x {{v}}"}])
        };
        let (_, slide) = make(&json!({"kheru": 1, "data": {"n": "\\frac{1}{2}"},
                   "components": {"c": {"params": {"v": default}, "content": content}},
                   "slides": [{"type": "use", "component": "c"}]}));
        assert!(
            !slide.contains("<m:f>") && slide.contains("frac"),
            "{slide}"
        );
    }
    // A parameter may be called like a property and is text as before.
    let (_, slide) = make(&used(
        "c",
        json!([{"title": "{{equation}}"}]),
        json!({"equation": "50 {{n}}"}),
    ));
    assert!(slide.contains(r"50 \frac{1}{2}"), "{slide}");
}

/// Whether the data became notation: then there is a fraction.
fn fraction_of(doc: Value) -> Result<bool, kheru::Problem> {
    let mut doc = doc;
    doc["kheru"] = json!(1);
    doc["data"] = json!({"n": r"\frac{1}{2}"});
    kheru::render(
        doc.to_string().as_bytes(),
        &kheru::Assets::new(),
        &kheru::Limits::default(),
    )
    .map(|out| text(&sound(&out.pptx), "/ppt/slides/slide1.xml").contains("<m:f>"))
    .map_err(|mut f| f.problems.remove(0))
}

#[test]
fn data_stays_text_in_what_is_handed_over() {
    // Names that mean something elsewhere, in what a component is given.
    let eq = json!({"title": "T", "equation": "x {{n}}"});
    for name in ["texts", "with", "params", "let", "a"] {
        let given = json!({"a": {name: eq.clone()}});
        let content = json!([format!("{{{{a.{name}}}}}")]);
        let doc = json!({"components": {"c": {"params": {"a": null}, "content": content}},
                         "slides": [{"type": "use", "component": "c", "with": given}]});
        assert_eq!(fraction_of(doc), Ok(false), "{name}");
        // The same as what the component has by itself.
        let doc = json!({"components": {"c": {"params": given, "content": content}},
                         "slides": [{"type": "use", "component": "c"}]});
        assert_eq!(fraction_of(doc), Ok(false), "{name}");
    }
}

#[test]
fn a_formula_put_together_before_it_is_handed_over_is_refused() {
    let with = |equation: Value, given: &str| {
        fraction_of(json!({
            "components": {"c": {"params": {"v": null}, "content": [{"title": "T", "equation": equation}]}},
            "slides": [{"type": "use", "component": "c", "with": {"v": given}}]
        }))
    };
    for equation in [json!("{{v}}"), json!({"tex": "{{v}}"})] {
        let problem = with(equation.clone(), "x {{n}}").unwrap_err();
        assert!(problem.message.contains("put together"), "{problem:?}");
        // What the document writes itself is notation, and so is a formula
        // that is data from end to end.
        assert_eq!(with(equation.clone(), r"\frac{a}{b}"), Ok(true));
        assert_eq!(with(equation, "{{n}}"), Ok(true));
    }
    assert_eq!(with(json!("y {{v}}"), "x {{n}}"), Ok(false));
}

/// The first slide, or the first problem, of a document with this formula as
/// a whole in a component, which is given these values.
fn handed(tex: &str, with: &Value, data: &Value) -> Result<String, String> {
    let doc = json!({"kheru": 1, "data": data,
        "components": {"c": {"params": {"f": null}, "content": [{"title": "T", "equation": {"tex": tex}}]}},
        "slides": [{"type": "use", "component": "c", "with": with}]});
    kheru::render(
        doc.to_string().as_bytes(),
        &kheru::Assets::new(),
        &kheru::Limits::default(),
    )
    .map(|out| text(&sound(&out.pptx), "/ppt/slides/slide1.xml"))
    .map_err(|f| f.problems[0].message.clone())
}

#[test]
fn data_does_not_become_notation_by_a_detour() {
    let refused = |tex: &str, given: Value, data: Value| {
        let problem = handed(tex, &given, &data)
            .map(|_| format!("{tex} {given}"))
            .unwrap_err();
        assert!(
            problem.contains("put together"),
            "{given} {data}: {problem}"
        );
    };
    // Changed on the way, before it is put in or afterwards.
    let f = |t: &str| json!({ "f": t });
    refused("{{f}}", f("x {{a | lower}}"), json!({"a": "\\FRAC{1}{2}"}));
    refused("{{f | lower}}", f("x {{a}}"), json!({"a": "\\FRAC{1}{2}"}));
    refused("{{f}}", f("x {{a | upper}}"), json!({"a": "y^{abc}"}));
    // Two apostrophes are two primes.
    refused("{{f}}", f("x{{a}}"), json!({"a": "''"}));
    // Joined by an expression.
    let data = json!({"a": "\\frac{1}{2}", "l": ["\\frac{1}{2}", "2"], "p": "x^", "q": "2"});
    for joined in ["{{ 'x ' + a }}", "{{ join(l, ' + ') }}", "{{ p + q }}"] {
        refused("{{f}}", f(joined), data.clone());
        refused(joined, f("x"), data.clone());
    }
    let doc = json!({"kheru": 1, "data": data, "let": {"f": "'x ' + a"},
        "slides": [{"title": "T", "equation": {"tex": "{{f}}"}}]});
    assert!(problems(&doc)[0].message.contains("put together"));
    // The whole formula lies somewhere else in the data.
    refused(
        "{{f}}",
        f("y {{a}}"),
        json!({"a": "\\frac{1}{2}", "b": "y \\frac{1}{2}"}),
    );
    // Signs the author uses as well.
    refused("{{f}}", f("x^2 + y{{a}}3"), json!({"a": "^"}));
    // Nobody can tell whose signs they are, so harmless words do not count.
    refused("{{f}}", f("\\frac{ {{a}} }{2}"), json!({"a": "abc"}));
    // Through lists and objects, and under other names.
    refused(
        "{{f.g}}",
        json!({"f": {"g": "y {{a}}"}}),
        json!({"a": "\\frac{1}{2}", "b": "y \\frac{1}{2}"}),
    );
}

#[test]
fn formulas_and_values_that_are_meant_stay() {
    let good = |tex: &str, f: Value, data: Value| {
        handed(tex, &json!({ "f": f }), &data).unwrap_or_else(|p| panic!("{f} {data}: {p}"))
    };
    let whole = json!({"a": "x \\frac{1}{2}", "n": 12, "s": "abc"});
    assert!(good("{{f}}", json!("{{a}}"), whole.clone()).contains("<m:f>"));
    assert!(good("{{f.g}}", json!({"g": "{{a}}"}), whole.clone()).contains("<m:f>"));
    // Values without signs in a formula of the author.
    assert!(good("{{f}}", json!("\\frac{ {{n}} }{2}"), whole.clone()).contains("<m:f>"));
    assert!(
        good(
            "{{f | default:'\\\\frac{1}{2}'}}",
            json!("{{none | default:''}}"),
            json!({"none": ""})
        )
        .contains("<m:f>")
    );
    // A number does no harm, not even one that was written out.
    good("{{f}}", json!("x = {{n | number:2}}"), whole.clone());
    // Another text with a gap in it, of which this is none.
    let doc = json!({"kheru": 1, "data": {"rows": [{"tex": "\\frac{1}{2} + 3", "first": "A", "last": "B"}]},
        "components": {"c": {"params": {"f": null, "name": null},
            "content": [{"title": "{{name}}", "equation": {"tex": "{{f}}"}}]}},
        "slides": [{"type": "each", "in": "rows", "as": "r", "content": [
            {"type": "use", "component": "c", "with": {"f": "{{r.tex}}", "name": "{{r.first}} {{r.last}}"}}]}]});
    assert!(make(&doc).1.contains("<m:f>"));
    // A value with a sign that is no notation.
    let percent = good("{{f | percent}}", json!("{{n}}"), json!({"n": 0.19}));
    assert!(percent.contains("19") && percent.contains('%'), "{percent}");
}

#[test]
fn much_data_does_not_make_a_good_formula_bad() {
    let many: Vec<String> = (0..20_000)
        .map(|i| format!("{i} % of all of them"))
        .collect();
    let slides: Vec<Value> = (0..130)
        .map(|_| json!({"type": "use", "component": "c", "with": {"f": "x^{{n}} + 1"}}))
        .collect();
    let (_, slide) = make(&json!({"kheru": 1, "data": {"n": 5, "many": many},
        "components": {"c": {"params": {"f": null}, "content": [{"title": "T", "equation": {"tex": "{{f}}"}}]}},
        "slides": slides}));
    assert!(slide.contains("<m:sSup>"), "{slide}");
}

#[test]
fn a_formula_may_have_a_number() {
    let doc = |more: Value, content: bool| {
        let mut e = json!({"type": "equation", "tex": "a = b", "numbering": "(7)"});
        e.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let mut slide = json!({"title": "T", "elements": [e]});
        if content {
            slide = json!({"title": "T", "content": slide["elements"].clone()});
        }
        json!({"kheru": 1, "slides": [slide]})
    };
    // The places of the two, from the left, and how wide they are.
    let places = |slide: &str| -> Vec<(i64, i64)> {
        let group = &slide[slide.find("<p:grpSp>").unwrap()..];
        let group = &group[..group.find("</p:grpSp>").unwrap()];
        let shapes = group.split("<a:xfrm").skip(2);
        let found = shapes.map(|s| {
            let of = |key: &str| -> i64 {
                let at = s.find(key).unwrap() + key.len();
                s[at..at + s[at..].find('"').unwrap()].parse().unwrap()
            };
            (of("<a:off x=\""), of("<a:ext cx=\""))
        });
        found.collect()
    };
    for content in [false, true] {
        let place = json!({"x": 100, "y": 200, "width": 600, "height": 80, "name": "F"});
        let more = if content { json!({}) } else { place };
        let (out, slide) = make(&doc(more, content));
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
        assert!(slide.contains("<a:t>(7)</a:t>") && slide.contains(r#"algn="r""#));
        let p = places(&slide);
        let (formula, number) = (p[0], p[p.len() - 1]);
        assert!(formula.0 + formula.1 <= number.0, "{p:?}");
        if !content {
            // In the middle of the whole, the number at its end.
            assert!((formula.0 * 2 + formula.1 - 2 * (100 + 300) * 12700).abs() < 3);
            assert!((number.0 + number.1 - 700 * 12700).abs() < 3);
            assert!(slide.contains(r#"name="F""#));
        }
    }
    // A long one takes the room up to the number.
    let long = ["a"; 60].join("+");
    let (_, slide) = make(&doc(json!({"tex": long}), true));
    let p = places(&slide);
    assert!(p[0].0 < p[p.len() - 1].0 / 4, "{p:?}");
    let (_, slide) = make(&doc(json!({"numbering": "none"}), true));
    assert!(!slide.contains("<p:grpSp>"));
    let found = problems(&doc(json!({"numbering": "9".repeat(80)}), true));
    assert!(found[0].path.ends_with("/numbering"), "{found:?}");
}

#[test]
fn formulas_are_counted_and_referred_to() {
    let f = |more: Value| {
        let mut e = json!({"type": "equation", "tex": "a = b"});
        e.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        e
    };
    let to = |name: &str| json!({"type": "ref", "to": name});
    let doc = json!({"kheru": 1, "lang": "de", "slides": [
        {"title": "One", "content": [["Siehe ", to("late"), " und ", to("first")], f(json!({"label": "first"}))]},
        {"title": ["Two ", to("first")],
         "right": [f(json!({"numbering": "(1)"}))], "left": [f(json!({})), f(json!({"label": "own", "numbering": "(A.7)"}))]},
        {"title": "Three", "bullets": ["x"], "equation": {"tex": "c", "label": "late", "numbering": "[01]"}},
        {"title": "Four", "content": [[{"type": "ref", "to": "own", "supplement": "Formel"}, ", ",
            {"type": "ref", "to": "late", "supplement": ""}]], "notes": ["Wie ", to("late")]}
    ]});
    let out = render(
        doc.to_string().as_bytes(),
        &Assets::new(),
        &Limits::default(),
    )
    .unwrap_or_else(|f| panic!("{f}"));
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let pkg = sound(&out.pptx);
    let slide = |n: usize| text(&pkg, &format!("/ppt/slides/slide{n}.xml"));
    // "left" is read before "right".
    let one = slide(1);
    assert!(one.contains("<a:t>(1)</a:t>"));
    assert!(one.contains("<a:t>Gleichung\u{A0}04</a:t>"), "{one}");
    assert!(one.contains("<a:t>Gleichung\u{A0}1</a:t>"));
    // Only the one that stands elsewhere is a link.
    assert_eq!(one.matches("hlinksldjump").count(), 1);
    let two = slide(2);
    assert!(two.contains("<a:t>(A.7)</a:t>") && two.contains("<a:t>(3)</a:t>"));
    assert!(two.contains("hlinksldjump"));
    assert!(slide(3).contains("<a:t>[04]</a:t>"));
    let four = slide(4);
    assert!(four.contains("<a:t>Formel\u{A0}A.7</a:t>") && four.contains("<a:t>04</a:t>"));
    assert!(text(&pkg, "/ppt/notesSlides/notesSlide4.xml").contains("Gleichung\u{A0}04"));

    // A reference in a component finds its formula too, and new slides of a
    // file count among themselves.
    let mut files = Assets::new();
    files.insert("old.pptx".into(), out.pptx);
    let change = json!({"kheru": 1, "edit": "old.pptx", "changes": [
        {"add": {"title": "New", "content": [f(json!({"label": 5})), ["See ", {"type": "ref", "to": 5}]]}}]});
    let out = render(change.to_string().as_bytes(), &files, &Limits::default())
        .unwrap_or_else(|f| panic!("{f}"));
    let pkg = sound(&out.pptx);
    assert!(text(&pkg, "/ppt/slides/slide5.xml").contains("<a:t>Equation\u{A0}1</a:t>"));

    for (slide, at, part) in [
        (json!([[to("no")]]), "/0/0/to", "no formula has"),
        (
            json!([f(json!({"label": "gauss"})), [to("gaus")]]),
            "/1/0/to",
            "gaus",
        ),
        (
            json!([f(json!({"label": "a"})), f(json!({"label": "a"}))]),
            "/1/label",
            "already",
        ),
        (
            json!([f(json!({"label": "a", "numbering": "none"})), [to("a")]]),
            "/1/0/to",
            "no number",
        ),
        (json!([f(json!({"label": " "}))]), "/0/label", "characters"),
        (json!([f(json!({"label": true}))]), "/0/label", "text"),
        (json!([[{"type": "ref"}]]), "/0/0", "to"),
    ] {
        let found = problems(&json!({"kheru": 1, "slides": [{"title": "T", "content": slide}]}));
        assert!(
            found
                .iter()
                .any(|p| p.path.ends_with(at) && p.message.contains(part)),
            "{part}: {found:?}"
        );
    }
}
