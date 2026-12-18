//! Lengths, angles and percentages as OOXML stores them.

/// A length in English Metric Units: 914 400 to the inch, 12 700 to the point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Emu(pub i64);

impl Emu {
    /// EMU in a point.
    pub const PER_PT: f64 = 12_700.0;
    /// EMU in an inch.
    pub const PER_IN: f64 = 914_400.0;
    /// EMU in a centimetre.
    pub const PER_CM: f64 = 360_000.0;
    /// The largest coordinate the formats allow.
    pub const MAX: i64 = 27_273_042_316_900;

    /// From points. Values that are not finite give zero; large ones are clamped.
    pub fn from_pt(pt: f64) -> Self {
        let v = pt * Self::PER_PT;
        if v.is_finite() {
            Self((v.round() as i64).clamp(-Self::MAX, Self::MAX))
        } else {
            Self(0)
        }
    }

    /// From centimetres.
    pub fn from_cm(cm: f64) -> Self {
        Self::from_pt(cm * Self::PER_CM / Self::PER_PT)
    }

    /// From inches.
    pub fn from_in(inches: f64) -> Self {
        Self::from_pt(inches * 72.0)
    }

    /// In points.
    pub fn pt(self) -> f64 {
        self.0 as f64 / Self::PER_PT
    }
}

impl std::fmt::Display for Emu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// An angle in degrees as the 60 000ths of a degree DrawingML stores,
/// brought into the range of one turn.
pub fn angle(degrees: f64) -> i32 {
    if !degrees.is_finite() {
        return 0;
    }
    (degrees.rem_euclid(360.0) * 60_000.0).round() as i32 % 21_600_000
}

/// A fraction (1.0 is all) as the 1000ths of a percent DrawingML stores,
/// clamped to the range from `min` to `max`.
pub fn fraction(value: f64, min: f64, max: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    (value.clamp(min, max) * 100_000.0).round() as i32
}

/// A font size in points as the 100ths of a point DrawingML stores,
/// within the range the format allows (1 to 4000 points).
pub fn font_size(pt: f64) -> i32 {
    if !pt.is_finite() {
        return 1800;
    }
    (pt.clamp(1.0, 4000.0) * 100.0).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions() {
        assert_eq!(Emu::from_pt(1.0), Emu(12_700));
        assert_eq!(Emu::from_cm(2.54), Emu(914_400));
        assert_eq!(Emu::from_in(1.0), Emu(914_400));
        assert_eq!(Emu::from_pt(f64::NAN), Emu(0));
        assert_eq!(Emu::from_pt(1e300), Emu(Emu::MAX));
        assert_eq!(angle(-90.0), 16_200_000);
        assert_eq!(angle(360.0), 0);
        assert_eq!(fraction(0.5, 0.0, 1.0), 50_000);
        assert_eq!(fraction(7.0, 0.0, 1.0), 100_000);
        assert_eq!(font_size(18.0), 1800);
        assert_eq!(font_size(0.0), 100);
    }
}
