//! Wrapping phase for periodic control or signal generation.
//!
//! Read the phase for the current frame, then advance once for all linked
//! channels. Changing the step does not restart the cycle. For an indexed
//! measurement stimulus see [`crate::tone::CoherentTone`] instead.
//!
//! ```
//! use chassis_dsp::phase::{Phase, Step};
//! let mut phase = Phase::new(0.75)?;
//! let forward = Step::new(0.125)?;
//! let mut turns = [0.; 3];
//! for value in &mut turns {
//!     *value = phase.turns();
//!     phase.advance(forward);
//! }
//! assert_eq!(turns, [0.75, 0.875, 0.]);
//! phase.advance(Step::new(-0.125)?);
//! assert_eq!(phase.turns(), 0.);
//! # Ok::<(), chassis_dsp::phase::PhaseError>(())
//! ```

use core::fmt;

const TICKS: f64 = 18_446_744_073_709_551_616.; // 2^64 ticks per turn
const QUARTER: u64 = 1 << 62;

/// Invalid phase or rate. No update is performed on error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseError {
    /// Initial or reset phase is not finite.
    NonFinitePhase,
    /// Rate is non-finite or outside −0.5 through +0.5 cycles per frame.
    InvalidRate,
    /// A nonzero rate rounded to zero ticks per frame.
    RateTooSmall,
}

impl fmt::Display for PhaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NonFinitePhase => "expected a finite phase in turns",
            Self::InvalidRate => "expected a rate in -0.5..=0.5 cycles per frame",
            Self::RateTooSmall => "nonzero phase step rounds to zero ticks",
        })
    }
}

impl core::error::Error for PhaseError {}

// Convert magnitude before applying the sign so tiny reverse steps survive.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "rounded magnitude is an integer in [0, 2^64)"
)]
fn ticks(turns: f64) -> u64 {
    let magnitude = (turns.abs() * TICKS).round() as u64;
    if turns.is_sign_negative() {
        magnitude.wrapping_neg()
    } else {
        magnitude
    }
}

/// A prepared signed increment, stored modulo one turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step(u64);

impl Step {
    /// Set the rate in cycles per frame, e.g. `frequency_hz / sample_rate`.
    /// Negative runs backwards, zero holds, and ±0.5 give the same sequence.
    /// Rounds to the nearest 2⁻⁶⁴ turns, with ties away from zero.
    ///
    /// # Errors
    /// Rejects non-finite rates, magnitudes above 0.5 and nonzero magnitudes
    /// below 2⁻⁶⁵. For slower motion use a lower control update rate.
    pub fn new(cycles_per_frame: f64) -> Result<Self, PhaseError> {
        if !(-0.5..=0.5).contains(&cycles_per_frame) {
            return Err(PhaseError::InvalidRate);
        }
        let step = ticks(cycles_per_frame);
        if step == 0 && cycles_per_frame != 0. {
            return Err(PhaseError::RateTooSmall);
        }
        Ok(Self(step))
    }
}

/// A wrapping 64-bit position. All operations take constant work and no heap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Phase(u64);

impl Phase {
    /// Discard whole turns and round the signed fraction to the nearest tick,
    /// with ties away from zero.
    ///
    /// # Errors
    /// Rejects non-finite phases.
    pub fn new(turns: f64) -> Result<Self, PhaseError> {
        if !turns.is_finite() {
            return Err(PhaseError::NonFinitePhase);
        }
        Ok(Self(ticks(turns.fract())))
    }

    /// Set the phase as in [`Self::new`].
    ///
    /// # Errors
    /// A non-finite phase leaves the current position unchanged.
    pub fn reset(&mut self, turns: f64) -> Result<(), PhaseError> {
        *self = Self::new(turns)?;
        Ok(())
    }

    /// Current position in `[0, 1)` turns. Adjacent ticks can round to the
    /// same value. Readings that round to one use the largest f64 below one.
    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        reason = "only the readout rounds, not the stored phase"
    )]
    pub fn turns(self) -> f64 {
        (self.0 as f64 / TICKS).min(1_f64.next_down())
    }

    /// Read `(sine, cosine)` at the stored position without advancing.
    ///
    /// Zero turns gives `(0, 1)`. Quarter-turn axes are exact. Measuring
    /// the offset in ticks preserves small values that would be lost by
    /// converting the whole phase to radians via [`Self::turns`].
    ///
    /// ```
    /// use chassis_dsp::phase::{Phase, Step};
    /// let mut phase = Phase::new(0.25)?;
    /// assert_eq!(phase.sin_cos(), (1., 0.));
    /// phase.advance(Step::new(2_f64.powi(-64))?);
    /// assert_eq!(phase.turns(), 0.25);
    /// assert!(phase.sin_cos().1 < 0.);
    /// # Ok::<(), chassis_dsp::phase::PhaseError>(())
    /// ```
    #[must_use]
    #[allow(clippy::cast_precision_loss, reason = "only the reduced offset rounds")]
    pub fn sin_cos(self) -> (f64, f64) {
        const EIGHTH: u64 = QUARTER / 2;
        // Bias by half a quadrant so the top bits select the nearest axis.
        // The remaining bits locate the phase within ±1/8 turn of that axis.
        let biased = self.0.wrapping_add(EIGHTH);
        let offset = (biased % QUARTER).wrapping_sub(EIGHTH).cast_signed();
        let (s, c) = (core::f64::consts::TAU * (offset as f64 / TICKS)).sin_cos();
        match biased / QUARTER {
            0 => (s, c),
            1 => (c, -s),
            2 => (-s, -c),
            _ => (-c, s),
        }
    }

    /// Read a bipolar triangle without advancing. At successive quarter
    /// turns the values are 0, 1, 0, −1, then 0 again at wrap.
    ///
    /// The slope is constant between peaks. Use `0.5 + 0.5 * triangle`
    /// for a control in `0..=1`. This waveform is not band-limited.
    ///
    /// ```
    /// use chassis_dsp::phase::{Phase, Step};
    /// let mut phase = Phase::new(0.75)?;
    /// let step = Step::new(0.125)?;
    /// let mut sweep = [0.; 5];
    /// for value in &mut sweep {
    ///     *value = 0.5 + 0.5 * phase.triangle();
    ///     phase.advance(step);
    /// }
    /// assert_eq!(sweep, [0., 0.25, 0.5, 0.75, 1.]);
    /// # Ok::<(), chassis_dsp::phase::PhaseError>(())
    /// ```
    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        reason = "only the folded amplitude rounds"
    )]
    pub fn triangle(self) -> f64 {
        // Rising around wrap, falling around half a turn. Fold before
        // conversion to retain even a single tick beside either zero.
        let height = match self.0 / QUARTER {
            0 | 3 => self.0.cast_signed(),
            _ => (2 * QUARTER).wrapping_sub(self.0).cast_signed(),
        };
        height as f64 / (TICKS / 4.)
    }

    /// Advance one frame, wrapping in either direction.
    pub fn advance(&mut self, step: Step) {
        self.0 = self.0.wrapping_add(step.0);
    }

    /// Skip `frames` at one fixed rate, exactly as if advancing individually.
    pub fn advance_by(&mut self, step: Step, frames: u64) {
        self.0 = self.0.wrapping_add(step.0.wrapping_mul(frames));
    }
}
