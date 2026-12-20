//! Axes of time: every day, month or year has its place on them, whether
//! there is a value for it or not.

use kheru_ooxml::Element;

use super::{Axis, MAX_TICKS, Series, num, val};
use crate::number::{Signs, date, serial, show};

/// What is counted along the axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Unit {
    Days,
    Months,
    Years,
}

impl Unit {
    fn of(name: Option<&str>) -> Option<Self> {
        match name? {
            "days" => Some(Self::Days),
            "months" => Some(Self::Months),
            "years" => Some(Self::Years),
            _ => None,
        }
    }

    /// The number of the day, month or year a date lies in.
    fn count(self, v: f64) -> Option<i64> {
        let (_, month, year) = date(v)?;
        Some(match self {
            Self::Days => v.floor() as i64,
            Self::Months => year * 12 + month - 1,
            Self::Years => year,
        })
    }
}

/// The date so many days, months or years later.
fn later(v: f64, by: i64, unit: Unit) -> Option<f64> {
    let (day, month, year) = date(v)?;
    let months = match unit {
        Unit::Days => return Some(v.floor() + by as f64),
        Unit::Months => by,
        Unit::Years => by * 12,
    };
    let all = year * 12 + month - 1 + months;
    serial(day, all.rem_euclid(12) + 1, all.div_euclid(12))
}

/// An axis of time and where the points of a chart stand on it.
#[derive(Debug, Clone, PartialEq)]
pub struct Dates {
    unit: Unit,
    /// The date it begins with, and the number of its place.
    first: f64,
    low: i64,
    /// How many places it has.
    pub count: usize,
    /// The place of each point, counted from zero, if it is on the axis.
    places: Vec<Option<f64>>,
    /// The points in the order of their dates.
    pub order: Vec<usize>,
    /// How far it is from one label to the next, if the file says so.
    step: Option<(i64, Unit)>,
}

impl Dates {
    /// Reads an axis, if it is one of time and the points have dates.
    pub fn of(axis: &Element, series: &[&Series], count: usize) -> Option<Self> {
        if axis.local() != "dateAx" {
            return None;
        }
        // The dates are those of the first series that has any.
        let dates: Vec<Option<f64>> = series
            .iter()
            .map(|s| &s.xs)
            .find(|x| x.iter().flatten().next().is_some())?
            .iter()
            .map(|v| v.filter(|v| date(*v).is_some()))
            .collect();
        let mut sorted: Vec<f64> = dates.iter().flatten().copied().collect();
        sorted.sort_by(f64::total_cmp);
        let unit = Unit::of(val(axis, "baseTimeUnit")).unwrap_or_else(|| usual(&sorted));
        let side = |n: &str| {
            let scaling = super::c(axis, "scaling")?;
            num(scaling, n).filter(|v| date(*v).is_some())
        };
        let first = side("min").or(sorted.first().copied())?;
        let last = side("max").or(sorted.last().copied())?.max(first);
        let low = unit.count(first)?;
        let many = usize::try_from(unit.count(last)? - low).ok()? + 1;
        let places: Vec<Option<f64>> = (0..count)
            .map(|i| {
                let at = unit.count(dates.get(i).copied().flatten()?)? - low;
                (0..many as i64).contains(&at).then_some(at as f64)
            })
            .collect();
        let mut order: Vec<usize> = (0..count).collect();
        order.sort_by(|a, b| {
            let of = |i: &usize| dates.get(*i).copied().flatten().unwrap_or(0.0);
            of(a).total_cmp(&of(b))
        });
        let step = num(axis, "majorUnit")
            .filter(|v| (1.0..1.0e5).contains(v))
            .map(|v| {
                let unit = Unit::of(val(axis, "majorTimeUnit")).unwrap_or(unit);
                (v.round() as i64, unit)
            });
        Some(Self {
            unit,
            first,
            low,
            count: many,
            places,
            order,
            step,
        })
    }

    pub fn place(&self, i: usize) -> Option<f64> {
        self.places.get(i).copied().flatten()
    }

    /// The place of any date, also between two days.
    pub fn place_of(&self, v: f64) -> f64 {
        let whole = self.unit.count(v).map_or(0.0, |n| (n - self.low) as f64);
        let (day, month, _) = date(v).unwrap_or((1, 1, 0));
        whole
            + match self.unit {
                Unit::Days => v - v.floor(),
                Unit::Months => (day - 1) as f64 / 31.0,
                Unit::Years => (month - 1) as f64 / 12.0,
            }
    }

    /// The places with a label and what that says. Where the file does not
    /// tell how far they are apart, there are as many as fit: `fits` is asked
    /// with the labels and the share of the axis between two.
    pub fn ticks(
        &self,
        code: &str,
        signs: Signs,
        fits: impl Fn(&[(f64, String)], f64) -> bool,
    ) -> Vec<(f64, String)> {
        const DAYS: [(i64, Unit); 4] = [
            (1, Unit::Days),
            (2, Unit::Days),
            (7, Unit::Days),
            (14, Unit::Days),
        ];
        const MONTHS: [(i64, Unit); 4] = [
            (1, Unit::Months),
            (2, Unit::Months),
            (3, Unit::Months),
            (6, Unit::Months),
        ];
        const YEARS: [i64; 10] = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000];
        if let Some((n, unit)) = self.step {
            return self.every(n, unit.max(self.unit), code, signs);
        }
        let all = DAYS
            .into_iter()
            .chain(MONTHS)
            .chain(YEARS.map(|n| (n, Unit::Years)))
            .filter(|(_, unit)| *unit >= self.unit);
        let mut found = Vec::new();
        for (n, unit) in all {
            let days = match unit {
                Unit::Days => 1.0,
                Unit::Months => 30.4,
                Unit::Years => 365.0,
            } * n as f64;
            let own = match self.unit {
                Unit::Days => 1.0,
                Unit::Months => 30.4,
                Unit::Years => 365.0,
            };
            let share = days / own / self.count as f64;
            if share * (MAX_TICKS as f64) < 1.0 {
                continue;
            }
            found = self.every(n, unit, code, signs);
            if found.len() < 2 || fits(&found, share) {
                break;
            }
        }
        found
    }

    fn every(&self, n: i64, unit: Unit, code: &str, signs: Signs) -> Vec<(f64, String)> {
        (0..MAX_TICKS as i64)
            .map_while(|k| {
                let v = later(self.first, k * n, unit)?;
                let at = self.unit.count(v)? - self.low;
                (at < self.count as i64).then(|| (at as f64, show(v, code, signs)))
            })
            .collect()
    }
}

/// The unit PowerPoint takes by itself: the largest one in which no two dates
/// fall together.
fn usual(sorted: &[f64]) -> Unit {
    [Unit::Years, Unit::Months]
        .into_iter()
        .find(|unit| {
            sorted.len() > 1
                && sorted.windows(2).all(|w| {
                    let next = later(w[0], 1, *unit);
                    next.is_some_and(|n| w[1].floor() >= n.floor())
                })
        })
        .unwrap_or(Unit::Days)
}

/// The format of the labels of an axis of time.
pub fn code_of(axis: &Axis, usual: &str) -> String {
    match super::c(axis.el, "numFmt") {
        Some(f) if crate::style::yes(f, "sourceLinked") != Some(true) => {
            f.attr("formatCode").unwrap_or("General").to_owned()
        }
        _ => usual.to_owned(),
    }
}
