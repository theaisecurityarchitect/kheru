//! Whether a chart shows what the title of its slide says, as far as that
//! can be worked out: which way something goes, by how many percent, and
//! what is the largest.
//!
//! A sentence is not understood here, only words and numbers in it are
//! found, in English, German, French and Spanish. Whatever is in doubt
//! counts as right: a wrong reproach is worse than a missed one.

use crate::decode::Problem;
use crate::model::{ChartEl, ChartKind};

const UP: &[&str] = &[
    "grow",
    "grows",
    "grew",
    "grown",
    "growing",
    "growth",
    "rise",
    "rises",
    "rose",
    "risen",
    "rising",
    "increase",
    "increases",
    "increased",
    "increasing",
    "climbs",
    "climbed",
    "climbing",
    "wächst",
    "wachsen",
    "wuchs",
    "wuchsen",
    "gewachsen",
    "wachstum",
    "steigt",
    "steigen",
    "stieg",
    "stiegen",
    "gestiegen",
    "steigend",
    "zugenommen",
    "augmente",
    "augmentent",
    "augmenté",
    "progresse",
    "progressent",
    "hausse",
    "croissance",
    "crece",
    "crecen",
    "creció",
    "crecieron",
    "aumenta",
    "aumentan",
    "aumentó",
    "sube",
    "suben",
    "subió",
];
const DOWN: &[&str] = &[
    "fall",
    "falls",
    "fell",
    "fallen",
    "falling",
    "decline",
    "declines",
    "declined",
    "declining",
    "decrease",
    "decreases",
    "decreased",
    "decreasing",
    "drops",
    "dropped",
    "dropping",
    "shrink",
    "shrinks",
    "shrank",
    "shrinking",
    "sinkt",
    "sinken",
    "sank",
    "sanken",
    "gesunken",
    "fällt",
    "fiel",
    "fielen",
    "gefallen",
    "schrumpft",
    "schrumpfen",
    "abgenommen",
    "rückgang",
    "baisse",
    "baissent",
    "baissé",
    "diminue",
    "diminuent",
    "diminué",
    "recule",
    "cae",
    "caen",
    "cayó",
    "baja",
    "bajan",
    "bajó",
    "disminuye",
    "disminuyen",
    "disminuyó",
];
/// Words for more than a direction: how many times as much.
const TIMES: &[(&str, f64)] = &[
    ("double", 2.0),
    ("doubles", 2.0),
    ("doubled", 2.0),
    ("verdoppelt", 2.0),
    ("verdoppelte", 2.0),
    ("verdoppeln", 2.0),
    ("double", 2.0),
    ("doublé", 2.0),
    ("duplica", 2.0),
    ("duplicó", 2.0),
    ("triples", 3.0),
    ("tripled", 3.0),
    ("verdreifacht", 3.0),
    ("verdreifachte", 3.0),
    ("triplé", 3.0),
    ("triplica", 3.0),
    ("triplicó", 3.0),
    ("quadrupled", 4.0),
    ("vervierfacht", 4.0),
    ("halves", 0.5),
    ("halved", 0.5),
    ("halbiert", 0.5),
    ("halbierte", 0.5),
];
const MOST: &[&str] = &[
    "largest",
    "biggest",
    "highest",
    "most",
    "leads",
    "strongest",
    "größte",
    "größten",
    "grösste",
    "grössten",
    "höchste",
    "höchsten",
    "meisten",
    "stärkste",
    "stärksten",
    "führt",
];
const LEAST: &[&str] = &[
    "smallest",
    "lowest",
    "least",
    "weakest",
    "fewest",
    "kleinste",
    "kleinsten",
    "niedrigste",
    "niedrigsten",
    "wenigsten",
    "schwächste",
    "schwächsten",
];
/// What turns a sentence around, sets two things against each other, or
/// looks ahead. Such a title is left alone.
const DOUBT: &[&str] = &[
    "not",
    "no",
    "never",
    "without",
    "stop",
    "stops",
    "stopped",
    "must",
    "should",
    "could",
    "would",
    "if",
    "but",
    "while",
    "despite",
    "although",
    "than",
    "second",
    "third",
    "slower",
    "less",
    "fewer",
    "except",
    "other",
    "versus",
    "vs",
    "behind",
    "after",
    "until",
    "instead",
    "don't",
    "doesn't",
    "didn't",
    "nicht",
    "kein",
    "keine",
    "keinen",
    "nie",
    "ohne",
    "muss",
    "müssen",
    "soll",
    "sollte",
    "sollen",
    "könnte",
    "würde",
    "wenn",
    "falls",
    "aber",
    "während",
    "trotz",
    "obwohl",
    "als",
    "zweite",
    "zweiten",
    "zweitgrößte",
    "zweitgrößten",
    "dritte",
    "langsamer",
    "weniger",
    "außer",
    "andere",
    "statt",
    "hinter",
    "nach",
    "bis",
    "pas",
    "jamais",
    "sans",
    "doit",
    "si",
    "mais",
    "tandis",
    "malgré",
    "que",
    "deuxième",
    "moins",
    "no",
    "nunca",
    "sin",
    "debe",
    "pero",
    "mientras",
    "segundo",
    "segunda",
    "menos",
];
/// A number with one of these near it is not meant to the point.
const ABOUT: &[&str] = &[
    "about",
    "around",
    "almost",
    "nearly",
    "over",
    "roughly",
    "some",
    "under",
    "approximately",
    "rund",
    "etwa",
    "fast",
    "knapp",
    "über",
    "ca",
    "circa",
    "gut",
    "ungefähr",
    "environ",
    "presque",
    "près",
    "casi",
    "unos",
    "más",
    "more",
    "mehr",
    "plus",
];
const MONTHS: &[&str] = &[
    "jan", "feb", "mar", "mär", "apr", "may", "mai", "jun", "jul", "aug", "sep", "oct", "okt",
    "nov", "dec", "dez", "ene", "abr", "ago", "dic", "fév", "avr", "jui", "aoû", "déc",
];
/// More numbers than this are not set against each other.
const PAIRS: usize = 60;

/// One row of numbers with its name.
struct Row<'a> {
    name: &'a str,
    values: Vec<Option<f64>>,
}

impl Row<'_> {
    fn sum(&self) -> f64 {
        self.values.iter().flatten().sum()
    }

    /// The first number, the one before the last and the last.
    fn ends(&self) -> Option<(f64, f64, f64)> {
        let v: Vec<f64> = self.values.iter().flatten().copied().collect();
        let n = v.len();
        (n >= 2).then(|| (v[0], v[n - 2], v[n - 1]))
    }
}

/// All series together in one category.
fn sum_at(rows: &[Row], column: usize) -> f64 {
    rows.iter().filter_map(|r| *r.values.get(column)?).sum()
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '\u{2013}' | '\u{2014}' | '/'))
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric() && c != '%')
                .to_lowercase()
                .replace('\u{2019}', "'")
        })
        .filter(|w| !w.is_empty())
        .collect()
}

fn has(words: &[String], list: &[&str]) -> bool {
    words.iter().any(|w| list.contains(&w.as_str()))
}

/// Whether a name stands in the title as whole words.
fn named(title: &[String], name: &str) -> bool {
    let name = words(name);
    !name.is_empty() && name.len() <= title.len() && title.windows(name.len()).any(|w| w == name)
}

/// What a number may mean: "1,200" is written by some for 1200 and by
/// others for 1.2. With it, how exactly it is given.
fn readings(text: &str) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for (group, point) in [(',', '.'), ('.', ',')] {
        let plain: String = text
            .chars()
            .filter(|c| *c != group && *c != '\'' && *c != '\u{a0}')
            .map(|c| if c == point { '.' } else { c })
            .collect();
        if let Ok(v) = plain.parse::<f64>()
            && v.is_finite()
        {
            let digits = plain.split_once('.').map_or(0, |(_, d)| d.len().min(9));
            out.push((v, 0.5 / 10f64.powi(i32::try_from(digits).unwrap_or(0))));
        }
    }
    out
}

/// A percentage as written, what it may mean as value and leeway, and
/// whether it is meant to the point.
type Percentage = (String, Vec<(f64, f64)>, bool);

/// The percentages of a title: as written, what they may mean, and whether
/// they are meant to the point.
fn percentages(title: &str) -> Vec<Percentage> {
    let list = words(title);
    let mut out = Vec::new();
    for (i, w) in list.iter().enumerate() {
        let is_word = matches!(w.as_str(), "%" | "percent" | "prozent" | "pour" | "ciento");
        let digits = if let Some(d) = w.strip_suffix('%').filter(|d| !d.is_empty()) {
            Some((d.to_owned(), i))
        } else if is_word && i > 0 && (w != "pour" || list.get(i + 1).is_some_and(|n| n == "cent"))
        {
            let back = if w == "ciento" { 2 } else { 1 };
            i.checked_sub(back).map(|k| (list[k].clone(), k))
        } else {
            None
        };
        let Some((digits, at)) = digits else {
            continue;
        };
        let read = readings(&digits);
        if digits.starts_with(|c: char| c.is_ascii_digit()) && !read.is_empty() {
            let near = &list[at.saturating_sub(2)..at];
            out.push((digits, read, has(near, ABOUT)));
        }
    }
    out
}

/// Every percentage the numbers of a chart give: the numbers themselves,
/// changes, shares and how far one series lies above another.
fn given(rows: &[Row]) -> Vec<f64> {
    fn change(out: &mut Vec<f64>, a: f64, b: f64) {
        if a != 0.0 {
            out.push((b - a) / a.abs() * 100.0);
            out.push(b / a * 100.0);
        }
        out.push(b - a);
        out.push((b - a) * 100.0);
    }
    let mut out: Vec<f64> = Vec::new();
    let columns = rows.iter().map(|r| r.values.len()).max().unwrap_or(0);
    let total = Row {
        name: "",
        values: (0..columns)
            .map(|c| {
                let all: Vec<f64> = rows.iter().filter_map(|r| *r.values.get(c)?).collect();
                (!all.is_empty()).then(|| all.iter().sum())
            })
            .collect(),
    };
    for r in rows.iter().chain([&total]) {
        let v: Vec<f64> = r.values.iter().flatten().copied().collect();
        for (i, a) in v.iter().enumerate() {
            for b in &v[i + 1..] {
                change(&mut out, *a, *b);
                change(&mut out, *b, *a);
            }
        }
    }
    for c in 0..columns {
        let all: Vec<f64> = rows.iter().filter_map(|r| *r.values.get(c)?).collect();
        for a in &all {
            for b in &all {
                change(&mut out, *a, *b);
            }
        }
        let sum: f64 = all.iter().sum();
        out.extend(all.iter().filter(|_| sum != 0.0).map(|v| v / sum * 100.0));
    }
    for r in rows.iter().chain([&total]) {
        let sum = r.sum();
        let mut v: Vec<f64> = r.values.iter().flatten().copied().collect();
        out.extend(v.iter().flat_map(|v| [*v, v * 100.0]));
        if sum == 0.0 {
            continue;
        }
        out.extend(v.iter().map(|v| v / sum * 100.0));
        // The first few together, in their order and by size.
        for _ in 0..2 {
            let mut part = 0.0;
            for x in &v {
                part += x;
                out.push(part / sum * 100.0);
                out.push(100.0 - part / sum * 100.0);
            }
            v.sort_by(|a, b| b.total_cmp(a));
        }
    }
    let all: f64 = rows.iter().map(Row::sum).sum();
    if all != 0.0 {
        out.extend(rows.iter().map(|r| r.sum() / all * 100.0));
    }
    out
}

/// Whether the categories follow each other in time.
fn in_time(chart: &ChartEl, names: &[String]) -> bool {
    matches!(chart.kind, ChartKind::Line | ChartKind::Area)
        || !names.is_empty()
            && names.iter().all(|n| {
                let n = n.trim().to_lowercase();
                let year = n
                    .split(|c: char| !c.is_ascii_digit())
                    .any(|d| d.len() == 4 && (d.starts_with("19") || d.starts_with("20")));
                let quarter = n
                    .strip_prefix('q')
                    .is_some_and(|r| r.starts_with(['1', '2', '3', '4']));
                year || quarter || MONTHS.iter().any(|m| n.starts_with(m))
            })
}

fn short(v: f64) -> String {
    let text = format!("{v:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Sets the title of a slide against its only chart.
pub(crate) fn look(
    title: &str,
    chart: &ChartEl,
    categories: &[String],
    at: &str,
) -> Option<Problem> {
    use ChartKind as K;
    if !matches!(
        chart.kind,
        K::Column | K::Bar | K::Line | K::Area | K::Pie | K::Doughnut
    ) || title.len() > 1000
    {
        return None;
    }
    let rows: Vec<Row> = chart
        .series
        .iter()
        .map(|s| Row {
            name: &s.name,
            values: s
                .values
                .iter()
                .map(|v| v.filter(|v| v.is_finite()))
                .collect(),
        })
        .collect();
    let columns = rows.iter().map(|r| r.values.len()).max().unwrap_or(0);
    if rows.is_empty() || columns == 0 || rows.len() * columns > PAIRS * 4 || columns > PAIRS {
        return None;
    }
    let list = words(title);
    let about: Vec<&Row> = rows.iter().filter(|r| named(&list, r.name)).collect();
    let meant: Vec<&Row> = if about.is_empty() {
        rows.iter().collect()
    } else {
        about.clone()
    };
    let (up, down) = (has(&list, UP), has(&list, DOWN));
    let doubt = has(&list, DOUBT) || title.contains('?');
    let place = categories.iter().any(|c| named(&list, c));
    let wrong = |message: String| {
        Some(Problem::new(at, message).hint(
            "set the title right, or show the numbers it is about; whoever checks one figure and finds it wrong doubts the others",
        ))
    };

    // Which way it goes.
    if up != down && !doubt && !place && in_time(chart, categories) {
        let against = |r: &&Row| {
            r.ends().is_some_and(|(first, before, last)| {
                if up {
                    last <= first && last <= before
                } else {
                    last >= first && last >= before
                }
            })
        };
        if meant.iter().all(against)
            && let Some((first, _, last)) = meant[0].ends()
        {
            let way = if up { "more" } else { "less" };
            return wrong(format!(
                "the title speaks of {way}, but the chart goes from {} to {}",
                short(first),
                short(last)
            ));
        }
    }

    // How many times as much.
    let times = list
        .iter()
        .find_map(|w| TIMES.iter().find(|(t, _)| t == w).map(|(_, n)| *n));
    if let Some(n) = times.filter(|_| !doubt && !place && in_time(chart, categories)) {
        // Generous, as nobody says "1.9 times".
        let near = |a: f64, b: f64| a != 0.0 && (b / a / n - 1.0).abs() <= 0.15;
        let sums: Vec<f64> = (0..columns).map(|c| sum_at(&rows, c)).collect();
        let found = rows
            .iter()
            .map(|r| r.values.iter().flatten().copied().collect())
            .chain([sums])
            .any(|v: Vec<f64>| {
                v.iter()
                    .enumerate()
                    .any(|(i, a)| v[i + 1..].iter().any(|b| near(*a, *b)))
            });
        if !found {
            return wrong(format!(
                "the title speaks of {} times as much, which no numbers of the chart give",
                short(n)
            ));
        }
    }

    // Percentages.
    let all = given(&rows);
    for (text, read, rough) in percentages(title) {
        let fits = read.iter().any(|(n, exact)| {
            let room = if rough {
                n.abs() * 0.1 + exact
            } else {
                exact + 1e-6
            };
            all.iter().any(|v| (v.abs() - n).abs() <= room)
        });
        if !fits {
            return wrong(format!(
                "the title says {text} %, which the numbers of the chart do not give"
            ));
        }
    }

    // What is the largest or the smallest.
    let (most, least) = (has(&list, MOST), has(&list, LEAST));
    if most != least && !doubt && !up && !down {
        let better = |a: f64, b: f64| if most { a >= b } else { a <= b };
        let cats: Vec<usize> = (0..categories.len().min(columns))
            .filter(|c| named(&list, &categories[*c]))
            .collect();
        let of = |c: usize| sum_at(&rows, c);
        if let ([c], true) = (cats.as_slice(), about.len() <= 1) {
            let first_in = |r: &&Row| {
                r.values
                    .get(*c)
                    .copied()
                    .flatten()
                    .is_some_and(|v| r.values.iter().flatten().all(|o| better(v, *o)))
            };
            if !meant.iter().any(first_in) && !(0..columns).all(|o| better(of(*c), of(o))) {
                return wrong(format!(
                    "the title sets \"{}\" above or below all others, but the chart does not",
                    categories[*c].trim()
                ));
            }
        } else if let (true, [r]) = (cats.is_empty() && rows.len() > 1, about.as_slice()) {
            let wins = (0..columns).any(|c| {
                r.values.get(c).copied().flatten().is_some_and(|v| {
                    rows.iter()
                        .filter_map(|o| *o.values.get(c)?)
                        .all(|o| better(v, o))
                })
            });
            if !wins && !rows.iter().all(|o| better(r.sum(), o.sum())) {
                return wrong(format!(
                    "the title sets \"{}\" above or below all others, but the chart does not",
                    r.name.trim()
                ));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SeriesSpec;

    fn said(
        title: &str,
        kind: ChartKind,
        names: &[&str],
        rows: &[(&str, &[f64])],
    ) -> Option<String> {
        let chart = ChartEl {
            kind,
            series: rows
                .iter()
                .map(|(n, v)| SeriesSpec {
                    name: (*n).into(),
                    values: v.iter().map(|v| Some(*v)).collect(),
                    ..SeriesSpec::default()
                })
                .collect(),
            ..ChartEl::default()
        };
        let names: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
        look(title, &chart, &names, "/title").map(|p| p.message)
    }

    const Q: &[&str] = &["Q1", "Q2", "Q3"];

    #[test]
    fn a_title_that_goes_the_other_way_is_told() {
        let one = |t: &str, v: &[f64]| said(t, ChartKind::Column, Q, &[("Revenue", v)]);
        assert!(one("Revenue grows every quarter", &[5.0, 4.0, 3.0]).is_some());
        assert!(one("Der Umsatz sinkt seit dem Frühjahr", &[3.0, 4.0, 5.0]).is_some());
        for (title, v) in [
            ("Revenue grows every quarter", [3.0, 4.0, 5.0]),
            ("Revenue grew again", [5.0, 3.0, 4.0]),
            ("Revenue no longer grows", [5.0, 4.0, 3.0]),
            ("Revenue falls, and costs rise", [5.0, 4.0, 5.0]),
            ("Must revenue grow?", [5.0, 4.0, 3.0]),
            ("Revenue rose in Q1", [5.0, 4.0, 3.0]),
        ] {
            assert_eq!(one(title, &v), None, "{title}");
        }
        // Not in time: nothing goes anywhere.
        let places = ["North", "South", "West"];
        let v: &[f64] = &[5.0, 4.0, 3.0];
        assert_eq!(
            said("Sales grow", ChartKind::Bar, &places, &[("s", v)]),
            None
        );
        // The series that is named counts.
        let rows: &[(&str, &[f64])] = &[("Costs", &[1.0, 2.0, 3.0]), ("Sales", &[3.0, 2.0, 1.0])];
        assert!(said("Costs fall", ChartKind::Line, Q, rows).is_some());
        assert_eq!(said("Sales fall", ChartKind::Line, Q, rows), None);
        assert_eq!(said("Everything falls", ChartKind::Line, Q, rows), None);
    }

    #[test]
    fn a_percentage_has_to_come_from_the_numbers() {
        let one = |t: &str| said(t, ChartKind::Column, Q, &[("Revenue", &[40.0, 42.0, 47.0])]);
        for good in [
            "Revenue grew by 12 % in a quarter",
            "Revenue grew by 17.5% since the start",
            "Umsatz wächst um 17,5 Prozent",
            "Umsatz wächst um rund 18 %",
        ] {
            assert_eq!(one(good), None, "{good}");
        }
        assert!(
            one("Revenue grew by 25 % this year")
                .unwrap()
                .contains("25 %")
        );
        assert!(one("Revenue doubled").is_some());
        let shares: &[f64] = &[60.0, 30.0, 10.0];
        let pie = |t: &str| said(t, ChartKind::Pie, &["A", "B", "C"], &[("s", shares)]);
        assert_eq!(pie("Two customers bring 90 % of sales"), None);
        assert!(pie("Two customers bring 80 % of sales").is_some());
    }

    #[test]
    fn the_largest_has_to_be_the_largest() {
        let names = ["North", "South", "West"];
        let one = |t: &str| said(t, ChartKind::Bar, &names, &[("Sales", &[5.0, 9.0, 3.0])]);
        assert!(one("North is our largest market").is_some());
        assert_eq!(one("South is our largest market"), None);
        assert_eq!(one("North is the second largest market"), None);
        assert!(one("Im South sind die Preise am niedrigsten").is_some());
        assert_eq!(one("West is the weakest region"), None);
    }

    #[test]
    fn odd_numbers_do_no_harm() {
        for v in [
            &[][..],
            &[0.0, 0.0][..],
            &[f64::MAX, f64::MAX, -f64::MAX][..],
            &[f64::NAN, 1.0][..],
        ] {
            said(
                "It grew by 5 % and is the largest",
                ChartKind::Line,
                Q,
                &[("a", v), ("", v)],
            );
        }
        assert!(percentages("% %% 1,2,3 % ... 5 per cent % -3%").len() <= 3);
    }
}
