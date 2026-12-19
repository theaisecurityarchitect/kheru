//! Numbers as a format code of a chart shows them.

/// The signs between digits: for decimals and for thousands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Signs {
    pub decimal: char,
    pub group: char,
}

impl Signs {
    pub fn of(lang: &str) -> Self {
        let (decimal, group) = match lang.get(..2).unwrap_or_default() {
            "de" | "es" | "it" | "nl" | "pt" | "da" | "id" | "tr" | "el" => (',', '.'),
            "fr" | "pl" | "cs" | "sv" | "nb" | "nn" | "fi" | "ru" | "uk" | "sk" | "hu" | "bg" => {
                (',', '\u{a0}')
            }
            _ => ('.', ','),
        };
        Self { decimal, group }
    }
}

/// Rounds to at most `places` digits behind the point, half away from zero.
fn digits(v: f64, least: usize, most: usize, grouped: bool, whole: usize, signs: Signs) -> String {
    let most = most.min(15);
    let mut text = format!("{:.*}", most, v.abs() * (1.0 + 1.0e-15));
    if most > 0 {
        let point = text.find('.').unwrap_or(text.len());
        while text.len() > point + 1 + least && text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    let (mut int, frac) = match text.split_once('.') {
        Some((a, b)) => (a.to_owned(), b.to_owned()),
        None => (text, String::new()),
    };
    if whole == 0 && int == "0" && !frac.is_empty() {
        int.clear();
    }
    while int.len() < whole.min(30) {
        int.insert(0, '0');
    }
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if grouped && i > 0 && (int.len() - i).is_multiple_of(3) {
            out.push(signs.group);
        }
        out.push(c);
    }
    if !frac.is_empty() {
        out.push(signs.decimal);
        out.push_str(&frac);
    }
    out
}

/// A number without a format.
pub fn general(v: f64, signs: Signs) -> String {
    if v != 0.0 && !(1.0e-9..1.0e15).contains(&v.abs()) {
        return format!("{v:.3E}");
    }
    let most = (9 - v.abs().max(1.0).log10() as i32).clamp(0, 9) as usize;
    let text = digits(v, 0, most, false, 1, signs);
    if v < 0.0 && text.chars().any(|c| c.is_ascii_digit() && c != '0') {
        format!("-{text}")
    } else {
        text
    }
}

/// The day, month and year of a number of days as Excel counts them.
fn date(serial: f64) -> Option<(i64, i64, i64)> {
    if !(1.0..3.0e6).contains(&serial) {
        return None;
    }
    // Days since 1970-01-01; after Henry Richards' calendar formula.
    let z = serial as i64 - 25_569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    Some((d, m, yoe + era * 400 + i64::from(m <= 2)))
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Shows a number in a format such as `#,##0.0 "kg"` or `0%`.
pub fn show(v: f64, code: &str, signs: Signs) -> String {
    let code = code.trim();
    if code.is_empty() || code.eq_ignore_ascii_case("general") || code == "@" || code.len() > 200 {
        return general(v, signs);
    }
    // Parts for numbers above, below and at zero.
    let mut parts = vec![String::new()];
    let mut quoted = false;
    let mut escaped = false;
    for c in code.chars() {
        if !quoted && !escaped && c == ';' {
            parts.push(String::new());
            continue;
        }
        if c == '"' && !escaped {
            quoted = !quoted;
        }
        escaped = c == '\\' && !escaped;
        if let Some(last) = parts.last_mut() {
            last.push(c);
        }
    }
    let (part, signed) = if v < 0.0 && parts.len() > 1 {
        (&parts[1], false)
    } else if v == 0.0 && parts.len() > 2 {
        (&parts[2], false)
    } else {
        (&parts[0], v < 0.0)
    };

    // What is text, and what stands for digits.
    let mut before = String::new();
    let mut after = String::new();
    let mut body = String::new();
    let mut percent = 0;
    let mut chars = part.chars().peekable();
    let mut dates = String::new();
    while let Some(c) = chars.next() {
        let out = if body.is_empty() {
            &mut before
        } else {
            &mut after
        };
        match c {
            '"' => {
                for c in chars.by_ref().take_while(|c| *c != '"') {
                    out.push(c);
                }
            }
            '\\' => out.extend(chars.next()),
            '_' => {
                chars.next();
            }
            '*' => {
                chars.next();
            }
            '[' => {
                // A colour or a currency, as in [$€-407].
                let inner: String = chars.by_ref().take_while(|c| *c != ']').collect();
                if let Some(money) = inner.strip_prefix('$') {
                    out.push_str(money.split('-').next().unwrap_or_default());
                }
            }
            '0' | '#' | '?' | '.' | ',' => {
                if !after.is_empty() && !dates.is_empty() {
                    after.push(c);
                } else if !dates.is_empty() {
                    dates.push(c);
                } else {
                    body.push(c);
                }
            }
            '%' => {
                percent += 1;
                out.push('%');
            }
            'd' | 'D' | 'm' | 'M' | 'y' | 'Y' => dates.push(c.to_ascii_lowercase()),
            c if !dates.is_empty() => dates.push(c),
            c => out.push(c),
        }
    }
    if dates.chars().any(|c| matches!(c, 'd' | 'm' | 'y')) && body.is_empty() {
        let Some((d, m, y)) = date(v) else {
            return general(v, signs);
        };
        let month = MONTHS[(m - 1).clamp(0, 11) as usize];
        let mut out = before;
        let mut rest = dates.as_str();
        while let Some(c) = rest.chars().next() {
            let n = rest.chars().take_while(|x| *x == c).count();
            match c {
                'd' if n > 1 => out.push_str(&format!("{d:02}")),
                'd' => out.push_str(&d.to_string()),
                'm' if n > 3 => out.push_str(month),
                'm' if n == 3 => out.push_str(&month[..3]),
                'm' if n == 2 => out.push_str(&format!("{m:02}")),
                'm' => out.push_str(&m.to_string()),
                'y' if n > 2 => out.push_str(&y.to_string()),
                'y' => out.push_str(&format!("{:02}", y % 100)),
                c => out.extend(std::iter::repeat_n(c, n)),
            }
            rest = &rest[n * c.len_utf8()..];
        }
        return out;
    }
    if body.is_empty() {
        return format!("{before}{after}");
    }
    let mut v = v * 100.0_f64.powi(percent.min(3));
    // Commas at the end show thousands, millions and so on.
    let ends = body.trim_end_matches(',');
    v /= 1000.0_f64.powi((body.len() - ends.len()).min(5) as i32);
    let (int, frac) = ends.split_once('.').unwrap_or((ends, ""));
    let least = frac.chars().filter(|c| *c == '0').count();
    let most = frac
        .chars()
        .filter(|c| matches!(c, '0' | '#' | '?'))
        .count();
    let whole = int.chars().filter(|c| *c == '0').count();
    let text = digits(v, least, most, int.contains(','), whole, signs);
    let minus = signed && text.chars().any(|c| ('1'..='9').contains(&c));
    format!("{}{before}{text}{after}", if minus { "-" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_followed() {
        let en = Signs::of("en-GB");
        for (v, code, want) in [
            (1234.5, "General", "1234.5"),
            (0.1 + 0.2, "General", "0.3"),
            (1234.5, "#,##0", "1,235"),
            (0.125, "0.0%", "12.5%"),
            (-3.0, "0.0", "-3.0"),
            (-3.0, "0;(0)", "(3)"),
            (-0.001, "0.0", "0.0"),
            (2_500_000.0, "0.0,,\" Mio.\"", "2.5 Mio."),
            (12.0, "[$€-407] #,##0.00", "€ 12.00"),
            (46_000.0, "dd.mm.yyyy", "09.12.2025"),
            (46_000.0, "mmm yy", "Dec 25"),
        ] {
            assert_eq!(show(v, code, en), want, "{v} {code}");
        }
        assert_eq!(show(1234.5, "#,##0.0", Signs::of("de-DE")), "1.234,5");
        for code in ["\"", "\\", "[", "0.0.0", ";;;", "%%%%%%", "_", "dddddd"] {
            for v in [f64::MAX, -1.0, 0.0, 1.0e-300] {
                let _ = show(v, code, en);
            }
        }
    }
}
