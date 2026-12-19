//! Exact conversion of signed offsets between fixed-rate media grids.
//!
//! A time base is a unit, **not a clock**. Supply offsets from corresponding
//! origins. Never infer synchronization, drift or playback direction from rates.
//! Rescale the original position each time, not an already rounded step.
//!
//! ```
//! use chassis_time::{Rounding, TimeBase};
//! let video = TimeBase::new(1001, 30000).unwrap();
//! let audio = TimeBase::new(1, 48000).unwrap();
//! assert_eq!(video.rescale(1, audio, Rounding::Floor), Some(1601));
//! assert_eq!(video.rescale(5, audio, Rounding::Floor), Some(8008));
//! ```
#![forbid(unsafe_code)]

/// Seconds per tick, stored as a reduced positive fraction.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct TimeBase {
    numerator: u32,
    denominator: u32,
}

/// Which side of an inexact boundary to select, including during preroll.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rounding {
    /// Last destination tick at or before the source position.
    Floor,
    /// First destination tick at or after the source position.
    Ceil,
}

impl TimeBase {
    /// Construct `numerator / denominator` seconds per tick. Reject zero terms.
    #[must_use]
    pub const fn new(numerator: u32, denominator: u32) -> Option<Self> {
        if numerator == 0 || denominator == 0 {
            return None;
        }
        let (mut a, mut b) = (numerator, denominator);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Some(Self {
            numerator: numerator / a,
            denominator: denominator / a,
        })
    }

    /// Reduced (numerator, denominator) in seconds per tick.
    #[must_use]
    pub const fn ratio(self) -> (u32, u32) {
        (self.numerator, self.denominator)
    }

    /// Convert a signed offset to destination ticks, rounding exactly once.
    /// Returns `None` only when the rounded result cannot fit in `i64`.
    #[must_use]
    pub fn rescale(self, ticks: i64, destination: Self, rounding: Rounding) -> Option<i64> {
        // i64 × u32 × u32 fits in i128 even at the negative extreme.
        let n =
            i128::from(ticks) * i128::from(self.numerator) * i128::from(destination.denominator);
        let d = i128::from(self.denominator) * i128::from(destination.numerator);
        let floor = n.div_euclid(d);
        let up = rounding == Rounding::Ceil && n.rem_euclid(d) != 0;
        i64::try_from(floor + i128::from(up)).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Rounding::{Ceil, Floor},
        TimeBase,
    };

    #[test]
    fn boundaries_and_reduction() {
        assert!(TimeBase::new(0, 1).is_none());
        assert!(TimeBase::new(1, 0).is_none());
        let audio = TimeBase::new(1, 48_000).unwrap();
        assert_eq!(TimeBase::new(2, 96_000), Some(audio));
        let video = TimeBase::new(1001, 30_000).unwrap();
        for (frame, lo, hi) in [
            (-5, -8008, -8008),
            (-1, -1602, -1601),
            (0, 0, 0),
            (1, 1601, 1602),
            (5, 8008, 8008),
            (30_000_000, 48_048_000_000, 48_048_000_000),
        ] {
            assert_eq!(video.rescale(frame, audio, Floor), Some(lo));
            assert_eq!(video.rescale(frame, audio, Ceil), Some(hi));
            assert_eq!(audio.rescale(lo, video, Ceil), Some(frame));
            assert_eq!(audio.rescale(hi, video, Floor), Some(frame));
        }
    }

    #[test]
    fn full_width_products_and_checked_results() {
        let slow = TimeBase::new(u32::MAX, 1).unwrap();
        let fast = TimeBase::new(1, u32::MAX).unwrap();
        let odd = TimeBase::new(u32::MAX, u32::MAX - 1).unwrap();
        for ticks in [i64::MIN, i64::MAX] {
            for mode in [Floor, Ceil] {
                assert_eq!(slow.rescale(ticks, fast, mode), None);
                assert_eq!(odd.rescale(ticks, odd, mode), Some(ticks));
            }
        }
        assert_eq!(fast.rescale(i64::MIN, slow, Floor), Some(-1));
        assert_eq!(fast.rescale(i64::MIN, slow, Ceil), Some(0));
    }
}
