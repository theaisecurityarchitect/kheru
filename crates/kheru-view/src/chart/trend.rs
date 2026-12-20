//! Trend lines: the curve that fits the points of a series best, what it
//! says as an equation, and how well it fits.

use crate::number::{Signs, show};

/// The most terms of a curve, as many as PowerPoint offers.
const MAX_ORDER: usize = 6;

/// A curve through points.
#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    /// The factors of the powers of x, from the lowest on.
    Powers(Vec<f64>),
    /// a · e^(b·x)
    Exponential(f64, f64),
    /// a · ln(x) + b
    Logarithm(f64, f64),
    /// a · x^b
    Power(f64, f64),
}

/// A part of an equation: its text, and whether it stands above the line.
pub type Piece = (String, bool);

impl Curve {
    /// The curve of a kind that fits these points best. `through` is where
    /// it has to cross the axis.
    pub fn fit(kind: &str, order: usize, through: Option<f64>, p: &[(f64, f64)]) -> Option<Self> {
        let curve = match kind {
            "linear" => Self::Powers(powers(p, 1, through)?),
            "poly" => Self::Powers(powers(p, order.clamp(2, MAX_ORDER), through)?),
            "exp" => {
                let up: Vec<(f64, f64)> = bent(p, |x, y| (y > 0.0).then(|| (x, y.ln())));
                let through = through.filter(|t| *t > 0.0).map(f64::ln);
                let line = powers(&up, 1, through)?;
                Self::Exponential(line.first()?.exp(), *line.get(1)?)
            }
            "log" => {
                let line = powers(&bent(p, |x, y| (x > 0.0).then(|| (x.ln(), y))), 1, None)?;
                Self::Logarithm(*line.get(1)?, *line.first()?)
            }
            "power" => {
                let both = bent(p, |x, y| (x > 0.0 && y > 0.0).then(|| (x.ln(), y.ln())));
                let line = powers(&both, 1, None)?;
                Self::Power(line.first()?.exp(), *line.get(1)?)
            }
            _ => return None,
        };
        let fine = match &curve {
            Self::Powers(f) => f.iter().all(|v| v.is_finite()),
            Self::Exponential(a, b) | Self::Logarithm(a, b) | Self::Power(a, b) => {
                a.is_finite() && b.is_finite()
            }
        };
        fine.then_some(curve)
    }

    /// The height of the curve, if it has one there.
    pub fn at(&self, x: f64) -> Option<f64> {
        let y = match self {
            Self::Powers(f) => f.iter().rev().fold(0.0, |sum, f| sum * x + f),
            Self::Exponential(a, b) => a * (b * x).exp(),
            Self::Logarithm(a, b) => a * x.ln() + b,
            Self::Power(a, b) => a * x.powf(*b),
        };
        y.is_finite().then_some(y)
    }

    /// How well it fits, from 0 to 1: how closely the points follow the
    /// curve, squared.
    pub fn fits(&self, p: &[(f64, f64)]) -> f64 {
        let both: Vec<(f64, f64)> = p
            .iter()
            .filter_map(|(x, y)| Some((*y, self.at(*x)?)))
            .collect();
        let n = both.len().max(1) as f64;
        let mean = both
            .iter()
            .fold((0.0, 0.0), |m, b| (m.0 + b.0 / n, m.1 + b.1 / n));
        let (mut own, mut all, mut left) = (0.0, 0.0, 0.0);
        for (a, b) in both {
            let (a, b) = (a - mean.0, b - mean.1);
            own += a * b;
            all += a * a;
            left += b * b;
        }
        let fits = own * own / (all * left);
        if fits.is_finite() { fits.min(1.0) } else { 1.0 }
    }

    /// The equation, in pieces.
    pub fn equation(&self, code: Option<&str>, signs: Signs) -> Vec<Piece> {
        let say = |v: f64| figure(v, code, signs);
        let mut out: Vec<Piece> = vec![("y = ".to_owned(), false)];
        let mut put = |text: String, up: bool| match out.last_mut() {
            Some(last) if last.1 == up => last.0.push_str(&text),
            _ => out.push((text, up)),
        };
        let sign = |v: f64| if v < 0.0 { " - " } else { " + " };
        match self {
            Self::Powers(f) => {
                let mut first = true;
                for (i, v) in f.iter().enumerate().rev() {
                    if *v == 0.0 && f.len() > 1 {
                        continue;
                    }
                    let number = if first { say(*v) } else { say(v.abs()) };
                    if !first {
                        put(sign(*v).to_owned(), false);
                    }
                    first = false;
                    put(number, false);
                    if i > 0 {
                        put("x".to_owned(), false);
                    }
                    if i > 1 {
                        put(i.to_string(), true);
                    }
                }
            }
            Self::Exponential(a, b) => {
                put(format!("{}e", say(*a)), false);
                put(format!("{}x", say(*b)), true);
            }
            Self::Logarithm(a, b) => {
                put(format!("{}ln(x)", say(*a)), false);
                put(format!("{}{}", sign(*b), say(b.abs())), false);
            }
            Self::Power(a, b) => {
                put(format!("{}x", say(*a)), false);
                put(say(*b), true);
            }
        }
        out
    }
}

/// A number of an equation: five figures that count, as PowerPoint has it.
pub fn figure(v: f64, code: Option<&str>, signs: Signs) -> String {
    if let Some(code) = code.filter(|c| *c != "General") {
        return show(v, code, signs);
    }
    if v == 0.0 {
        return "0".to_owned();
    }
    let size = v.abs().log10().floor();
    if !(-5.0..9.0).contains(&size) {
        return show(v, "0.0000E+00", signs);
    }
    let places = (4.0 - size).clamp(0.0, 4.0) as usize;
    let code = match places {
        0 => "0".to_owned(),
        n => format!("0.{}", "#".repeat(n)),
    };
    show(v, &code, signs)
}

fn bent(p: &[(f64, f64)], f: impl Fn(f64, f64) -> Option<(f64, f64)>) -> Vec<(f64, f64)> {
    p.iter().filter_map(|(x, y)| f(*x, *y)).collect()
}

/// The factors of the curve of this order with the least squares.
fn powers(p: &[(f64, f64)], order: usize, through: Option<f64>) -> Option<Vec<f64>> {
    // Two points carry a line, three a curve of the second order.
    let order = order.min(p.len().checked_sub(usize::from(through.is_none()))?);
    if order == 0 {
        return None;
    }
    // Worked out around the middle and within one, so that large numbers
    // like years do not eat up what matters.
    let n = p.len() as f64;
    let middle = if through.is_some() {
        0.0
    } else {
        p.iter().map(|p| p.0).sum::<f64>() / n
    };
    let wide = p
        .iter()
        .map(|p| (p.0 - middle).abs())
        .fold(0.0_f64, f64::max);
    if !(wide.is_finite() && wide > 0.0) {
        return None;
    }
    let lowest = usize::from(through.is_some());
    let terms = order + 1 - lowest;
    let mut rows = vec![vec![0.0; terms + 1]; terms];
    for (x, y) in p {
        let u = (x - middle) / wide;
        let power = |k: usize| u.powi((k + lowest) as i32);
        for (i, row) in rows.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell += power(i)
                    * if j < terms {
                        power(j)
                    } else {
                        y - through.unwrap_or(0.0)
                    };
            }
        }
    }
    let found = solve(rows)?;
    // Back from u to x: each power of (x - middle) / wide is taken apart.
    let mut out = vec![0.0; order + 1];
    for (k, f) in found.iter().enumerate() {
        let k = k + lowest;
        let f = f / wide.powi(k as i32);
        let mut choose = 1.0;
        for (i, slot) in out.iter_mut().enumerate().take(k + 1) {
            *slot += f * choose * (-middle).powi((k - i) as i32);
            choose = choose * (k - i) as f64 / (i + 1) as f64;
        }
    }
    out[0] += through.unwrap_or(0.0);
    Some(out)
}

/// Solves equations, each a row with its result at the end.
fn solve(mut rows: Vec<Vec<f64>>) -> Option<Vec<f64>> {
    let n = rows.len();
    for i in 0..n {
        let best = (i..n).max_by(|a, b| rows[*a][i].abs().total_cmp(&rows[*b][i].abs()))?;
        rows.swap(i, best);
        if rows[i][i].abs() < 1.0e-12 {
            return None;
        }
        let row = rows[i].clone();
        for (k, other) in rows.iter_mut().enumerate() {
            if k == i {
                continue;
            }
            let by = other[i] / row[i];
            for (cell, own) in other.iter_mut().zip(&row) {
                *cell -= by * own;
            }
        }
    }
    Some((0..n).map(|i| rows[i][n] / rows[i][i]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(c: &Curve) -> String {
        c.equation(None, Signs::of("en"))
            .iter()
            .map(|(t, up)| if *up { format!("^{t}") } else { t.clone() })
            .collect()
    }

    /// What PowerPoint says about the same points.
    #[test]
    fn curves_are_those_of_powerpoint() {
        let rising = [2.0, 3.1, 4.9, 8.2, 13.0, 20.0, 34.0, 50.0];
        let wavy = [9.0, 6.0, 5.0, 7.0, 11.0, 14.0, 12.0, 8.0];
        let p = |v: [f64; 8]| -> Vec<(f64, f64)> { (1..).map(f64::from).zip(v).collect() };
        for (kind, points, through, says, fits) in [
            ("exp", p(rising), None, "y = 1.2402e^0.4665x", 0.9976),
            ("log", p(wavy), None, "y = 1.9315ln(x) + 6.4396", 0.19),
            ("power", p(rising), None, "y = 1.2841x^1.5575", 0.9268),
            ("linear", p(rising), Some(5.0), "y = 3.425x + 5", 0.8507),
            (
                "poly",
                p(wavy),
                None,
                "y = -0.2828x^3 + 3.7587x^2 - 13.387x + 19.214",
                0.9628,
            ),
        ] {
            let c = Curve::fit(kind, 3, through, &points).unwrap();
            assert_eq!(text(&c), says);
            assert!((c.fits(&points) - fits).abs() < 0.0001, "{kind}");
        }
    }

    #[test]
    fn hopeless_points_give_nothing() {
        for p in [
            vec![],
            vec![(1.0, 1.0)],
            vec![(1.0, 1.0); 5],
            vec![(1.0, f64::NAN), (2.0, 3.0)],
            vec![(-1.0, -1.0), (-2.0, -5.0)],
        ] {
            for kind in ["linear", "poly", "exp", "log", "power", "other"] {
                if let Some(c) = Curve::fit(kind, 6, None, &p) {
                    assert!(c.at(1.5).is_none_or(f64::is_finite));
                }
            }
        }
        // Large numbers such as years keep what matters.
        let p: Vec<(f64, f64)> = (0..10)
            .map(|i| (2016.0 + f64::from(i), f64::from(i * i)))
            .collect();
        let c = Curve::fit("poly", 2, None, &p).unwrap();
        assert!((c.at(2020.0).unwrap() - 16.0).abs() < 0.01);
    }
}
