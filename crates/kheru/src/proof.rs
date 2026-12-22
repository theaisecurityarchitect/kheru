//! Whether a chart shows what the title of its slide says, as far as that
//! can be worked out: which way something goes, by how many percent, and
//! what is the largest.
//!
//! A sentence is not understood here, only words and numbers in it are
//! found, in English, German, French and Spanish. Whatever is in doubt
//! counts as right: a wrong reproach is worse than a missed one.

use crate::decode::Problem;
use crate::model::{ChartEl, ChartKind};

// Nouns such as "growth" say nothing: growth may slow, stop or be what the
// chart shows.
const UP: &[&str] = &[
    "grow",
    "grows",
    "grew",
    "grown",
    "growing",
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
/// Words of these that are nouns behind one of [`ARTICLES`], or at the start:
/// "the rise of", "Fall brings".
const EITHER: &[&str] = &[
    "rise",
    "fall",
    "increase",
    "decrease",
    "decline",
    "shrinking",
    "rising",
    "falling",
    "growing",
    "declining",
    "increasing",
    "decreasing",
    "dropping",
    "climbing",
    "steigen",
    "sinken",
    "wachsen",
    "schrumpfen",
    "baisse",
];
/// Other verbs that make a sentence of a few words, by language. Those that
/// are nouns as well, such as "needs" or "leads", are not among them.
const VERBS: [(&str, &[&str]); 4] = [
    (
        "en",
        &[
            "is",
            "are",
            "was",
            "were",
            "has",
            "have",
            "had",
            "will",
            "can",
            "must",
            "won",
            "wins",
            "lost",
            "loses",
            "beats",
            "remains",
            "stays",
            "stayed",
            "saves",
            "saved",
            "holds",
            "reached",
            "missed",
            "exceeded",
            "exceeds",
            "pays",
            "paid",
            "became",
            "becomes",
            "succeeded",
            "failed",
        ],
    ),
    (
        "de",
        &[
            "ist",
            "sind",
            "war",
            "waren",
            "wird",
            "werden",
            "wurde",
            "wurden",
            "hat",
            "haben",
            "hatte",
            "kann",
            "können",
            "muss",
            "müssen",
            "soll",
            "sollen",
            "darf",
            "bleibt",
            "bleiben",
            "blieb",
            "kommt",
            "kommen",
            "geht",
            "gehen",
            "liegt",
            "liegen",
            "steht",
            "stehen",
            "hält",
            "halten",
            "führt",
            "führen",
            "braucht",
            "brauchen",
            "lohnt",
            "gewinnt",
            "gewinnen",
            "gewann",
            "verliert",
            "verlieren",
            "verlor",
            "schafft",
            "schaffen",
            "macht",
            "machen",
            "spart",
            "sparen",
            "kostet",
            "läuft",
            "laufen",
            "erreicht",
            "erreichen",
            "trägt",
            "tragen",
            "bringt",
            "bringen",
            "zeigt",
            "zeigen",
            "wirkt",
            "fehlt",
            "fehlen",
            "reicht",
            "startet",
            "beginnt",
            "endet",
        ],
    ),
    (
        "fr",
        &[
            "est", "sont", "était", "ont", "reste", "restent", "gagne", "gagnent", "perd",
        ],
    ),
    (
        "es",
        &[
            "es", "son", "está", "están", "ha", "han", "sigue", "siguen", "gana", "ganan", "pierde",
        ],
    ),
];
/// Those that mean something else in another of these languages: they count
/// only where the language is known.
const ELSEWHERE: &[&str] = &["war", "hat", "son", "es", "est", "ha", "han"];
/// Verbs that are nouns where they end a title: "Free will".
const NOT_LAST: &[&str] = &["will", "can", "must"];
/// Who does something: behind them stands a verb.
const WHO: &[&str] = &[
    "we", "they", "you", "wir", "ich", "nous", "vous", "ils", "elles", "je", "nosotros", "ellos",
];
/// Verbs of German that are nouns or something else in other languages.
const GERMAN_VERBS: &[&str] = &["steigen", "sinken", "wachsen", "schrumpfen"];
/// Words that begin a title in German.
const GERMAN: &[&str] = &[
    "der", "die", "das", "den", "dem", "ein", "eine", "einen", "unser", "unsere", "wir", "ich",
    "und", "mit", "für", "im", "zum", "zur",
];
/// Words in small letters that end a German title without a verb.
const NO_VERBS: &[&str] = &[
    "kompakt",
    "insgesamt",
    "direkt",
    "exakt",
    "perfekt",
    "oben",
    "unten",
    "neben",
    "gegen",
    "wegen",
    "zusammen",
    "zwischen",
    "gut",
    "schlecht",
    "leicht",
    "nicht",
    "statt",
    "seit",
    "mit",
    "heute",
    "gestern",
    "morgen",
    "jetzt",
    "kurz",
    "aktuell",
    "intern",
    "extern",
    "gesamt",
    "neu",
    "allgemein",
    "konkret",
    "weltweit",
    "bundesweit",
    "regional",
    "national",
    "international",
    "digital",
    "netto",
    "brutto",
    "vorab",
    "danach",
    "davor",
    "vorher",
    "nachher",
    "später",
    "online",
    "offline",
    "mobil",
    "plus",
    "etc",
    "usw",
    "und",
    "oder",
    "von",
    "bis",
    "ab",
    "pro",
    "je",
    "gmbh",
    "kg",
    "mbh",
];

/// Whether a title of a few words is a sentence, such as "Der Umsatz
/// wächst", and not the name of a topic. `lang` is the language the document
/// says it is in.
pub(crate) fn is_sentence(title: &str, lang: Option<&str>) -> bool {
    let words: Vec<&str> = title
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .collect();
    let small: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let is_small = |w: &str| w.chars().next().is_some_and(char::is_lowercase);
    let said = lang.map(|l| {
        let l = l.to_lowercase();
        l.split(['-', '_']).next().unwrap_or_default().to_owned()
    });
    let german = match &said {
        Some(l) => l == "de",
        None => {
            small.first().is_some_and(|w| GERMAN.contains(&w.as_str()))
                || title.contains(['ä', 'ö', 'ü', 'ß', 'Ä', 'Ö', 'Ü'])
        }
    };
    // A verb stands behind what it is about. In German a noun begins with a
    // capital letter: "Das Wachsen" is one.
    let known = |w: &str| {
        VERBS.iter().any(|(l, verbs)| {
            verbs.contains(&w)
                && match (said.as_deref(), german) {
                    (_, true) => *l == "de",
                    (Some(said), _) => said == *l,
                    (None, _) => !ELSEWHERE.contains(&w),
                }
        })
    };
    let last = small.len().saturating_sub(1);
    let verb = small
        .iter()
        .zip(&words)
        .enumerate()
        .skip(1)
        .any(|(i, (w, written))| {
            let w = w.as_str();
            let moves = UP.contains(&w) || DOWN.contains(&w);
            let times = TIMES.iter().any(|t| t.0 == w);
            if is_small(written) && GERMAN_VERBS.contains(&w) && (german || said.is_none()) {
                return true;
            }
            if german {
                return is_small(written) && (known(w) || moves || times);
            }
            // English titles may have capitals everywhere: "Revenue Grows".
            let verb = known(w)
                && (is_small(written) || i < last)
                && !(i == last && NOT_LAST.contains(&w));
            verb || !EITHER.contains(&w) && (moves || w != "double" && times)
        });
    // "We need help", "Customers love us".
    let who = words.len() > 1 && small.first().is_some_and(|w| WHO.contains(&w.as_str()))
        || matches!(small.as_slice(), [_, does, whom] if ["us", "them", "uns"].contains(&whom.as_str())
            && !["about", "with", "for", "to", "behind", "über", "mit", "für", "zu", "von", "bei", "hinter", "and", "und"]
                .contains(&does.as_str()));
    // The name of a topic ends in a noun; what ends in a small word with the
    // ending of a verb says something about one: "Ziele übertroffen".
    let ends_small = || {
        words.len() > 1
            && words.last().is_some_and(|w| is_small(w))
            && small.last().is_some_and(|w| {
                (w.ends_with('t') || w.ends_with("en"))
                    && !w.ends_with("weit")
                    && !NO_VERBS.contains(&w.as_str())
            })
            && words[..words.len() - 1]
                .iter()
                .any(|w| w.chars().next().is_some_and(char::is_uppercase))
    };
    verb || who || german && ends_small()
}

const ARTICLES: &[&str] = &[
    "the", "a", "an", "this", "that", "its", "our", "their", "any", "every", "each", "of", "in",
    "from", "by", "for", "with", "to", "das", "ein", "im", "am", "beim", "vom", "zum", "la", "une",
    "cette", "sa", "leur", "en", "de",
];
/// What a superlative is about if it is not the level that is shown.
const CHANGES: &[&str] = &[
    "drop",
    "drops",
    "jump",
    "jumps",
    "gain",
    "gains",
    "fall",
    "falls",
    "rise",
    "rises",
    "leap",
    "step",
    "loss",
    "losses",
    "change",
    "changes",
    "swing",
    "increase",
    "increases",
    "decrease",
    "decline",
    "growth",
    "slump",
    "surge",
    "difference",
    "gap",
    "sprung",
    "rückgang",
    "anstieg",
    "zuwachs",
    "zunahme",
    "abnahme",
    "einbruch",
    "wachstum",
    "verlust",
    "verluste",
    "veränderung",
    "unterschied",
    "abstand",
    "hausse",
    "baisse",
    "chute",
    "saut",
    "croissance",
    "écart",
    "perte",
    "subida",
    "caída",
    "salto",
    "aumento",
    "crecimiento",
    "pérdida",
    "diferencia",
];
/// A number with one of these near it is a bound, not a number of the chart.
const BOUNDS: &[&str] = &[
    "over",
    "under",
    "above",
    "below",
    "more",
    "least",
    "most",
    "exceeds",
    "exceed",
    "exceeded",
    "up",
    "least",
    "minimum",
    "maximum",
    "mehr",
    "über",
    "unter",
    "mindestens",
    "höchstens",
    "maximal",
    "minimal",
    "übersteigt",
    "überschreitet",
    "unterschreitet",
    "unterhalb",
    "oberhalb",
    "plus",
    "sous",
    "dessus",
    "dessous",
    "maximum",
    "más",
    "menos",
    "bajo",
    "encima",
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
    "slow",
    "slows",
    "slowed",
    "slowing",
    "slowdown",
    "cool",
    "cools",
    "cooled",
    "cooling",
    "weaken",
    "weakens",
    "weakened",
    "weakening",
    "ease",
    "eases",
    "eased",
    "easing",
    "flatten",
    "flattens",
    "flattened",
    "flattening",
    "flat",
    "fade",
    "fades",
    "faded",
    "short",
    "halt",
    "halts",
    "halted",
    "pause",
    "pauses",
    "paused",
    "end",
    "ends",
    "ended",
    "peak",
    "peaks",
    "peaked",
    "recover",
    "recovers",
    "recovered",
    "before",
    "verlangsamt",
    "verlangsamen",
    "langsam",
    "gebremst",
    "bremst",
    "gestoppt",
    "stoppt",
    "stoppen",
    "abgeschwächt",
    "schwächt",
    "schwächer",
    "flacht",
    "abgeflacht",
    "gebrochen",
    "vorbei",
    "beendet",
    "endet",
    "ende",
    "stagniert",
    "erholt",
    "erholen",
    "vor",
    "ralentit",
    "ralentissent",
    "freine",
    "stoppé",
    "stoppée",
    "frena",
    "frenan",
    "desacelera",
    "detiene",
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
    "roughly",
    "some",
    "approximately",
    "rund",
    "etwa",
    "fast",
    "knapp",
    "ca",
    "circa",
    "gut",
    "ungefähr",
    "environ",
    "presque",
    "près",
    "casi",
    "unos",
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

/// Whether the title says that something moves this way: verbs only, as far
/// as that can be told.
fn moves(words: &[String], list: &[&str]) -> bool {
    words.iter().enumerate().any(|(i, w)| {
        let w = w.as_str();
        let noun = || {
            let before = i.checked_sub(1).map(|k| words[k].as_str());
            before.is_none_or(|b| ARTICLES.contains(&b))
                || words
                    .get(i + 1)
                    .is_some_and(|n| matches!(n.as_str(), "of" | "von"))
        };
        list.contains(&w) && !(EITHER.contains(&w) && noun())
    })
}

/// Whether the title calls something the largest or the smallest.
fn tops(words: &[String], list: &[&str]) -> bool {
    words.iter().enumerate().any(|(i, w)| {
        let before = i.checked_sub(1).map(|k| words[k].as_str());
        let next = words.get(i + 1).map(String::as_str);
        // "At least", and "leads to".
        list.contains(&w.as_str())
            && before != Some("at")
            && !(matches!(w.as_str(), "leads" | "führt")
                && matches!(
                    next,
                    Some("to" | "into" | "zu" | "dazu" | "zur" | "zum" | "ein")
                ))
    })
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
/// whether it is meant to the point. Bounds are left out.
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
            let near = &list[at.saturating_sub(3)..at];
            let behind = list.get(i + 1).map(String::as_str);
            if has(near, BOUNDS) || matches!(behind, Some("mark" | "marke" | "target" | "ziel")) {
                continue;
            }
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
            for (k, b) in v[i + 1..].iter().enumerate() {
                change(&mut out, *a, *b);
                change(&mut out, *b, *a);
                // So much in each step, on average.
                if k > 0 && *a > 0.0 && *b > 0.0 {
                    out.push(((b / a).powf(1.0 / (k + 1) as f64) - 1.0) * 100.0);
                }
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
    let (up, down) = (moves(&list, UP), moves(&list, DOWN));
    // Losses that grow go down.
    let below = rows
        .iter()
        .any(|r| r.values.iter().flatten().any(|v| *v < 0.0));
    let doubt = has(&list, DOUBT) || title.contains('?');
    let place = categories.iter().any(|c| named(&list, c));
    let wrong = |message: String| {
        Some(Problem::new(at, message).hint(
            "set the title right, or show the numbers it is about; whoever checks one figure and finds it wrong doubts the others",
        ))
    };

    // Which way it goes.
    if up != down && !doubt && !below && !place && in_time(chart, categories) {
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
        .enumerate()
        .filter(|(i, _)| {
            !matches!(
                list.get(i + 1).map(String::as_str),
                Some("digit" | "digits")
            )
        })
        .find_map(|(_, w)| TIMES.iter().find(|(t, _)| t == w).map(|(_, n)| *n));
    if let Some(n) = times.filter(|_| !doubt && !below && !place && in_time(chart, categories)) {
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
    for (text, read, rough) in percentages(title).into_iter().filter(|_| !doubt) {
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
    let (most, least) = (tops(&list, MOST), tops(&list, LEAST));
    let moving = up || down || has(&list, CHANGES);
    if most != least && !doubt && !moving {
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

    #[test]
    fn short_sentences_are_told_from_topics() {
        for (title, lang) in [
            ("Der Umsatz wächst", None),
            ("Der Umsatz wächst", Some("de-DE")),
            ("Umsatz wächst", Some("de")),
            ("Umsatz und Gewinn steigen", Some("de")),
            ("Alle Ziele übertroffen", Some("de")),
            ("Köln liegt vorn", None),
            ("Costs fell sharply", None),
            ("Revenue Grows", Some("en")),
            ("We won", None),
            ("Las ventas crecen", Some("es")),
            ("Les coûts baissent", Some("fr")),
            ("Kosten sinken", None),
            ("We need help", None),
            ("Customers love us", Some("en")),
            ("Nous sommes prêts", Some("fr")),
            ("Das war knapp", None),
        ] {
            assert!(is_sentence(title, lang), "{title}");
        }
        for (title, lang) in [
            ("Unser Umsatz", None),
            ("Unser neues Team", Some("de")),
            ("Umsatz nach Regionen", Some("de")),
            ("Das Wachsen", Some("de")),
            ("Stand heute", Some("de")),
            ("Umsatz 2026", Some("de")),
            ("Müller und Söhne", None),
            ("Our goals", None),
            ("Price increase", Some("en")),
            ("Our growing team", None),
            ("Falling prices", None),
            ("Overview", None),
            ("The Cold War", None),
            ("Trade war", Some("en")),
            ("Red Hat overview", None),
            ("Free will", None),
            ("Trash can", None),
            ("South Korean Won", None),
            ("Father and son", None),
            ("Région Est", Some("fr")),
            ("Marché Est", None),
            ("Status quo", Some("de")),
            ("Zahlen kompakt", Some("de")),
            ("Kosten insgesamt", Some("de")),
            ("Umsatz europaweit", Some("de")),
            ("Umsatz monatlich", Some("de")),
            ("About us", None),
            ("Über uns", Some("de")),
            ("Nuestros objetivos", Some("es")),
            ("", None),
        ] {
            assert!(!is_sentence(title, lang), "{title}");
        }
    }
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
    fn what_is_in_doubt_counts_as_right() {
        const Y: &[&str] = &["2021", "2022", "2023", "2024"];
        const PLACES: &[&str] = &["North", "South", "West", "East"];
        let rising: &[f64] = &[100.0, 130.0, 160.0, 190.0];
        let falling: &[f64] = &[12.0, 10.0, 8.0, 5.0];
        let sales: &[f64] = &[5.0, 9.0, 7.0, 6.0];
        for (title, names, v) in [
            ("Growth slows to 5 %", Y, falling),
            ("Revenue growth is cooling", Y, falling),
            ("Das Wachstum verlangsamt sich", Y, falling),
            ("Losses grow every year", Y, &[-2.0, -4.0, -7.0, -9.0]),
            ("Rückgang gestoppt", Y, &[100.0, 90.0, 85.0, 101.0]),
            ("Sales fall short of plan", Y, rising),
            ("Fall brings record sales", Y, rising),
            ("The rise of mobile: desktop loses", Y, falling),
            ("South sells at least 8 million", PLACES, sales),
            (
                "Every region sells at least 5 million, West included",
                PLACES,
                sales,
            ),
            ("2023 saw the biggest drop", Y, &[90.0, 95.0, 50.0, 48.0]),
            (
                "2023 brought the biggest jump",
                Y,
                &[10.0, 11.0, 18.0, 19.0],
            ),
            ("Our price cut leads to more orders in 2022", Y, rising),
            ("Revenue grew by more than 10 % in 2024", Y, rising),
            ("Umsatz wächst um mehr als 10 %", Y, rising),
            ("Revenue grew by over 50 % since 2021", Y, rising),
            ("Churn stays below 3 %", Y, &[2.1, 2.4, 2.2, 2.0]),
            ("Revenue rises while 80 % of sales stay online", Y, rising),
            ("Revenue grows 24 % a year", Y, rising),
            ("Double digit growth since 2021", Y, rising),
        ] {
            let found = said(title, ChartKind::Column, names, &[("Row", v)]);
            assert_eq!(found, None, "{title}");
        }
        // What is plain is still told.
        for (title, v) in [
            ("Sales fall every year", rising),
            ("Sales grow every year", falling),
            ("2021 was the biggest year", rising),
            ("Sales grew by 12 % a year", rising),
        ] {
            let found = said(title, ChartKind::Column, Y, &[("Row", v)]);
            assert!(found.is_some(), "{title}");
        }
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
