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

/// A number with so many digits behind the point, half away from zero. It
/// is worked out on the digits it is written with: 2.675 is 2.68, although
/// what the machine holds is a little less.
fn exact(v: f64, places: usize) -> String {
    let short = format!("{v}");
    let (int, frac) = short.split_once('.').unwrap_or((&short, ""));
    if frac.len() <= places {
        let point = if places > 0 { "." } else { "" };
        return format!("{int}{point}{frac:0<places$}");
    }
    let up = frac.as_bytes()[places] >= b'5';
    let mut all: Vec<u8> = int.bytes().chain(frac.bytes().take(places)).collect();
    if up {
        let mut carry = true;
        for d in all.iter_mut().rev() {
            if *d == b'9' {
                *d = b'0';
            } else {
                *d += 1;
                carry = false;
                break;
            }
        }
        if carry {
            all.insert(0, b'1');
        }
    }
    let point = all.len() - places;
    let mut out: String = all.into_iter().map(char::from).collect();
    if places > 0 {
        out.insert(point, '.');
    }
    out
}

/// Rounds to at most `places` digits behind the point, half away from zero.
fn digits(v: f64, least: usize, most: usize, grouped: bool, whole: usize, signs: Signs) -> String {
    let most = most.min(15);
    // Fifteen digits are what a number holds for sure, and what Excel shows.
    let v: f64 = format!("{:.14e}", v.abs()).parse().unwrap_or(v.abs());
    let mut text = exact(v, most);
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
pub fn date(serial: f64) -> Option<(i64, i64, i64)> {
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

/// The number of days of a date. A day the month does not have is its last.
pub fn serial(day: i64, month: i64, year: i64) -> Option<f64> {
    if !(1800..10_000).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let long = match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let (y, m) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * m + 2) / 5 + day.clamp(1, long) - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((days - 719_468 + 25_569) as f64)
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

/// A piece of a format: what it shows as it stands, or a sign with a meaning.
#[derive(Debug, Clone, PartialEq)]
enum Token {
    Text(String),
    /// Digits, points and commas.
    Digits(String),
    General,
    Percent,
    /// `E+` or `E-`.
    Power(bool),
    /// A letter of a date or time, and how often it stands there.
    Time(char, usize),
    /// `AM/PM`.
    Noon,
    Slash,
}

/// A part of a format: the numbers it is for, and its pieces.
struct Part {
    when: Option<(String, f64)>,
    tokens: Vec<Token>,
}

impl Part {
    fn read(code: &str) -> Self {
        let mut when = None;
        let mut tokens: Vec<Token> = Vec::new();
        let mut rest = code;
        let text = |tokens: &mut Vec<Token>, s: &str| match tokens.last_mut() {
            Some(Token::Text(t)) => t.push_str(s),
            _ => tokens.push(Token::Text(s.to_owned())),
        };
        while let Some(c) = rest.chars().next() {
            let starts = |s: &str| {
                rest.get(..s.len())
                    .is_some_and(|r| r.eq_ignore_ascii_case(s))
            };
            let mut used = c.len_utf8();
            match c {
                '"' => {
                    let inner = &rest[1..];
                    let end = inner.find('"').unwrap_or(inner.len());
                    text(&mut tokens, &inner[..end]);
                    used = (end + 2).min(rest.len());
                }
                '\\' | '_' | '*' => {
                    let next = rest[1..].chars().next();
                    if let Some(n) = next {
                        used += n.len_utf8();
                        if c == '\\' {
                            text(&mut tokens, n.encode_utf8(&mut [0; 4]));
                        }
                    }
                }
                '[' => {
                    // A colour, a currency as in [$€-407], or a condition.
                    let inner = &rest[1..];
                    let end = inner.find(']').unwrap_or(inner.len());
                    used = (end + 2).min(rest.len());
                    let inner = &inner[..end];
                    if let Some(money) = inner.strip_prefix('$') {
                        text(&mut tokens, money.split('-').next().unwrap_or_default());
                    } else if inner.starts_with(['<', '>', '=']) {
                        let number = inner.trim_start_matches(['<', '>', '=']);
                        let sign = &inner[..inner.len() - number.len()];
                        if let Ok(n) = number.trim().parse::<f64>() {
                            when = Some((sign.to_owned(), n));
                        }
                    } else if matches!(inner, "h" | "hh" | "H" | "HH") {
                        tokens.push(Token::Time('H', inner.len()));
                    }
                }
                '0' | '#' | '?' | '.' | ',' => match tokens.last_mut() {
                    Some(Token::Digits(d)) => d.push(c),
                    _ => tokens.push(Token::Digits(c.to_string())),
                },
                '%' => tokens.push(Token::Percent),
                '/' => tokens.push(Token::Slash),
                _ if starts("general") => {
                    tokens.push(Token::General);
                    used = 7;
                }
                _ if starts("e+") || starts("e-") => {
                    tokens.push(Token::Power(starts("e+")));
                    used = 2;
                }
                _ if starts("am/pm") => {
                    tokens.push(Token::Noon);
                    used = 5;
                }
                'd' | 'D' | 'm' | 'M' | 'y' | 'Y' | 'h' | 'H' | 's' | 'S' => {
                    let low = c.to_ascii_lowercase();
                    let n = rest
                        .chars()
                        .take_while(|x| x.to_ascii_lowercase() == low)
                        .count();
                    tokens.push(Token::Time(low, n));
                    used = n;
                }
                _ => text(&mut tokens, c.encode_utf8(&mut [0; 4])),
            }
            rest = &rest[used..];
        }
        Self { when, tokens }
    }

    fn fits(&self, v: f64) -> bool {
        self.when
            .as_ref()
            .is_some_and(|(sign, n)| match sign.as_str() {
                ">" => v > *n,
                ">=" => v >= *n,
                "<" => v < *n,
                "<=" => v <= *n,
                "=" => v == *n,
                "<>" => v != *n,
                _ => false,
            })
    }

    /// Shows a number; nothing, if the format is one that is not known.
    fn show(&self, v: f64, signs: Signs) -> Option<String> {
        use Token::*;
        let has = |f: &dyn Fn(&Token) -> bool| self.tokens.iter().any(f);
        if has(&|t| matches!(t, Time(..))) {
            return self.time(v);
        }
        let places = self
            .tokens
            .iter()
            .filter(|t| matches!(t, Digits(_)))
            .count();
        let power = self.tokens.iter().position(|t| matches!(t, Power(_)));
        // Fractions, and digits in more than one place.
        if places > 0 && has(&|t| *t == Slash) || places > if power.is_some() { 2 } else { 1 } {
            return None;
        }
        let percent = self.tokens.iter().filter(|t| **t == Percent).count();
        let mut v = v * 100.0_f64.powi(percent.min(3) as i32);
        let mut ten = 0;
        if power.is_some() && v != 0.0 {
            ten = v.abs().log10().floor() as i32;
            // In two steps: the power itself may be too small to be held.
            v = v / 10.0_f64.powi(ten / 2) / 10.0_f64.powi(ten - ten / 2);
            // 9.999 is 1.00E+01, not 10.00E+00.
            let places = self.tokens.iter().find_map(|t| match t {
                Digits(d) => Some(d.split_once('.').map_or(0, |(_, f)| f.len())),
                _ => None,
            });
            let places = places.unwrap_or(0).min(15);
            if exact(v.abs(), places).starts_with("10") {
                v /= 10.0;
                ten += 1;
            }
        }
        let mut out = String::new();
        let mut after = false;
        for t in &self.tokens {
            match t {
                Text(s) => out.push_str(s),
                Percent => out.push('%'),
                Slash => out.push('/'),
                General => out.push_str(&general(v, signs)),
                Power(plus) => {
                    after = true;
                    out.push('E');
                    if ten < 0 {
                        out.push('-');
                    } else if *plus {
                        out.push('+');
                    }
                }
                Digits(d) if after => {
                    let least = d.chars().filter(|c| *c == '0').count();
                    out.push_str(&digits(f64::from(ten), 0, 0, false, least, signs));
                }
                Digits(d) => {
                    // Commas at the end show thousands, millions and so on.
                    let ends = d.trim_end_matches(',');
                    let v = v / 1000.0_f64.powi((d.len() - ends.len()).min(5) as i32);
                    let (int, frac) = ends.split_once('.').unwrap_or((ends, ""));
                    let count = |s: &str, all: bool| {
                        s.chars()
                            .filter(|c| *c == '0' || all && matches!(c, '#' | '?'))
                            .count()
                    };
                    out.push_str(&digits(
                        v,
                        count(frac, false),
                        count(frac, true),
                        int.contains(','),
                        count(int, false),
                        signs,
                    ));
                }
                Time(..) | Noon => {}
            }
        }
        Some(out)
    }

    /// Shows a number as a day and a time.
    fn time(&self, v: f64) -> Option<String> {
        use Token::*;
        let whole = v.floor();
        let mut seconds = ((v - whole) * 86_400.0).round() as i64;
        let days = whole + (seconds / 86_400) as f64;
        seconds %= 86_400;
        let dated = self
            .tokens
            .iter()
            .any(|t| matches!(t, Time('d' | 'y', _)) || matches!(t, Time('m', n) if *n > 2));
        let timed = |t: &Token| matches!(t, Time('h' | 'H' | 's', _));
        let (d, m, y) = match date(days) {
            Some(d) => d,
            None if !dated && (0.0..1.0e6).contains(&v) => (0, 1, 1900),
            None => return None,
        };
        let noon = self.tokens.contains(&Noon);
        let month = MONTHS[(m - 1).clamp(0, 11) as usize];
        let mut out = String::new();
        // What stood last, and what stands next, tells months from minutes.
        let mut last: Option<&Token> = None;
        for (i, t) in self.tokens.iter().enumerate() {
            let padded = |n: usize, v: i64| {
                if n > 1 {
                    format!("{v:02}")
                } else {
                    v.to_string()
                }
            };
            match t {
                Text(s) => out.push_str(s),
                Slash => out.push('/'),
                Digits(s) => out.push_str(s.trim_matches(['0', '#', '?'])),
                Noon => out.push_str(if seconds < 43_200 { "AM" } else { "PM" }),
                General | Percent | Power(_) => return None,
                Time('d', n @ 1..=2) => out.push_str(&padded(*n, d)),
                Time('d', n) => {
                    let names = [
                        "Saturday",
                        "Sunday",
                        "Monday",
                        "Tuesday",
                        "Wednesday",
                        "Thursday",
                        "Friday",
                    ];
                    let name = names[(days as i64).rem_euclid(7) as usize];
                    out.push_str(if *n == 3 { &name[..3] } else { name });
                }
                Time('y', n) if *n > 2 => out.push_str(&y.to_string()),
                Time('y', _) => out.push_str(&format!("{:02}", y % 100)),
                Time('H', n) => out.push_str(&padded(*n, days as i64 * 24 + seconds / 3600)),
                Time('h', n) => {
                    let h = seconds / 3600;
                    out.push_str(&padded(*n, if noon { (h + 11) % 12 + 1 } else { h }));
                }
                Time('s', n) => out.push_str(&padded(*n, seconds % 60)),
                Time(_, n) => {
                    let next = self.tokens[i + 1..].iter().find(|t| matches!(t, Time(..)));
                    let minutes = *n < 3
                        && (last.is_some_and(|t| matches!(t, Time('h' | 'H', _)))
                            || next.is_some_and(|t| timed(t) && matches!(t, Time('s', _))));
                    match n {
                        _ if minutes => out.push_str(&padded(*n, seconds / 60 % 60)),
                        1 | 2 => out.push_str(&padded(*n, m)),
                        3 => out.push_str(&month[..3]),
                        _ => out.push_str(month),
                    }
                }
            }
            if matches!(t, Time(..)) {
                last = Some(t);
            }
        }
        Some(out)
    }
}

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
    let parts: Vec<Part> = parts.iter().take(4).map(|p| Part::read(p)).collect();
    let (part, signed) = if parts.iter().any(|p| p.when.is_some()) {
        // The first part whose condition holds, or the one without.
        let found = parts
            .iter()
            .take(3)
            .find(|p| p.fits(v))
            .or_else(|| parts.iter().take(3).find(|p| p.when.is_none()));
        match found {
            Some(p) => (p, v < 0.0),
            None => return general(v, signs),
        }
    } else if v < 0.0 && parts.len() > 1 {
        (&parts[1], false)
    } else if v == 0.0 && parts.len() > 2 {
        (&parts[2], false)
    } else {
        (&parts[0], v < 0.0)
    };
    let Some(text) = part.show(v.abs(), signs) else {
        return general(v, signs);
    };
    let minus = signed && text.chars().any(|c| ('1'..='9').contains(&c));
    format!("{}{text}", if minus { "-" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_dates_fit() {
        for (day, month, year, n) in [
            (1, 3, 1900, 61.0),
            (29, 2, 2024, 45_351.0),
            (1, 1, 2026, 46_023.0),
            (31, 12, 9999, 2_958_465.0),
        ] {
            assert_eq!(serial(day, month, year), Some(n));
            assert_eq!(date(n), Some((day, month, year)));
        }
        // A day the month does not have is its last.
        assert_eq!(serial(31, 2, 2025), serial(28, 2, 2025));
        assert_eq!(serial(1, 13, 2025), None);
        assert_eq!(serial(1, 1, i64::MAX), None);
    }

    #[test]
    fn digits_are_those_that_were_written() {
        let en = Signs::of("en-GB");
        for (v, code, want) in [
            (1.0e16, "#,##0", "10,000,000,000,000,000"),
            (1.0e15, "0.0", "1000000000000000.0"),
            (2.675, "0.00", "2.68"),
            (1.005, "0.00", "1.01"),
            (0.995, "0.00", "1.00"),
            (9.96, "0.0", "10.0"),
            (0.5, "0", "1"),
            (0.04, "0.0", "0.0"),
            (0.1 + 0.2, "0.###############", "0.3"),
            (1.0e-310, "0.00E+00", "1.00E-310"),
        ] {
            assert_eq!(show(v, code, en), want, "{v} as {code}");
        }
    }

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
            (12.0, "General \"kg\"", "12 kg"),
            (12_345.0, "0.00E+00", "1.23E+04"),
            (9.999, "0.00E+00", "1.00E+01"),
            (-99_999.0, "0.00E+00", "-1.00E+05"),
            (0.099_99, "0.0E+00", "1.0E-01"),
            (9.99, "0.00E+00", "9.99E+00"),
            (0.00012, "0.0E+0", "1.2E-4"),
            (2.5, "# ?/?", "2.5"),
            (12.0, "[>=20]\"big\";\"small\"", "small"),
            (20.0, "[>=20]\"big\";\"small\"", "big"),
            (-7.0, "[Red]0;[Blue]-0", "-7"),
            (0.5, "h:mm", "12:00"),
            (0.75, "h:mm AM/PM", "6:00 PM"),
            (1.25, "[h]:mm:ss", "30:00:00"),
            (46_000.5, "dd/mm/yyyy hh:mm", "09/12/2025 12:00"),
            (46_000.0, "dddd", "Tuesday"),
            (5.0, "0\"st\"", "5st"),
        ] {
            assert_eq!(show(v, code, en), want, "{v} {code}");
        }
        assert_eq!(show(1234.5, "#,##0.0", Signs::of("de-DE")), "1.234,5");
        for code in [
            "\"",
            "\\",
            "[",
            "0.0.0",
            ";;;",
            "%%%%%%",
            "_",
            "dddddd",
            "e+",
            "[",
            "[>",
            "[>]0",
            "h",
            "0E+0",
            "/",
            "*",
            "\u{1F600}",
            "generaL",
        ] {
            for v in [f64::MAX, -1.0, 0.0, 1.0e-300] {
                let _ = show(v, code, en);
            }
        }
    }
}
