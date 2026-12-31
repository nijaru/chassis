//! Explicit smoothing for live scalar control targets.

use core::{fmt, ops::RangeInclusive};

pub(crate) const SAMPLE_RATES: RangeInclusive<f64> = 1_000.0..=768_000.0;

// Shared with compressor attack and release. The rate is validated at setup.
pub(crate) fn step(sample_rate: f64, ms: f64) -> Option<f64> {
    if !(0.0..=60_000.0).contains(&ms) {
        return None;
    }
    Some(if ms == 0.0 {
        1.0
    } else {
        -(-1000.0 / (ms * sample_rate)).exp_m1()
    })
}

/// Invalid smoother setting or control value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmoothError {
    /// Sample rate outside 1,000–768,000 Hz.
    SampleRate,
    /// Time constant outside 0–60,000 milliseconds.
    TimeConstant,
    /// An initial value, reset value or target was not finite.
    NonFiniteValue,
}

impl fmt::Display for SmoothError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SampleRate => "sample rate must be 1000..=768000 Hz",
            Self::TimeConstant => "time constant must be 0..=60000 ms",
            Self::NonFiniteValue => "control value must be finite",
        })
    }
}

impl core::error::Error for SmoothError {}

/// A live linear transition that reaches the supplied target after exactly
/// the requested number of frame updates, then holds it. No allocation.
///
/// Unlike [`OnePole`], the duration counts frames, not time constants.
/// Advance once per frame and share that value across linked channels.
///
/// ```
/// use chassis_dsp::smooth::LinearRamp;
/// let mut gain = LinearRamp::new(1.)?;
/// gain.set_target(0., 4)?;
/// assert_eq!(gain.advance(), 0.75);
/// assert_eq!(gain.advance_by(2), 0.25);
/// assert_eq!(gain.advance(), 0.);
/// assert_eq!(gain.remaining(), 0);
/// # Ok::<(), chassis_dsp::smooth::SmoothError>(())
/// ```
#[derive(Clone, Debug)]
pub struct LinearRamp {
    start: f64,
    target: f64,
    duration: u64,
    remaining: u64,
}

impl LinearRamp {
    /// Hold `initial` until the first edit.
    ///
    /// # Errors
    /// Returns [`SmoothError::NonFiniteValue`] for a non-finite initial value.
    pub fn new(initial: f64) -> Result<Self, SmoothError> {
        if !initial.is_finite() {
            return Err(SmoothError::NonFiniteValue);
        }
        Ok(Self {
            start: initial,
            target: initial,
            duration: 0,
            remaining: 0,
        })
    }

    /// Replace any pending transition, starting at the current value.
    /// Zero frames jumps immediately. Otherwise the first step is on the
    /// next [`advance`](Self::advance), even for a one-frame transition.
    ///
    /// # Errors
    /// A non-finite target leaves the current transition untouched.
    pub fn set_target(&mut self, target: f64, frames: u64) -> Result<(), SmoothError> {
        if !target.is_finite() {
            return Err(SmoothError::NonFiniteValue);
        }
        self.start = self.value();
        self.target = target;
        self.duration = frames;
        self.remaining = frames;
        Ok(())
    }

    /// Updates until completion, even if rounding already gives the target value.
    #[must_use]
    pub const fn remaining(&self) -> u64 {
        self.remaining
    }

    /// Current value without advancing. Observations are evaluated directly
    /// from the endpoints, not by accumulating rounded per-frame increments.
    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        reason = "only interpolation weights round, not the frame countdown"
    )]
    pub fn value(&self) -> f64 {
        if self.remaining == 0 {
            return self.target;
        }
        let elapsed = self.duration - self.remaining;
        if elapsed == 0 {
            return self.start;
        }
        // Compute the distance in integer frames before converting to f64.
        // A fade to zero keeps its last interior step even beyond 2^53 frames.
        let (near, far, distance) = if elapsed <= self.remaining {
            (self.start, self.target, elapsed)
        } else {
            (self.target, self.start, self.remaining)
        };
        let weight = distance as f64 / self.duration as f64;
        let delta = far - near;
        if delta.is_finite() {
            weight.mul_add(delta, near)
        } else {
            // The endpoint difference overflowed, but the interpolation cannot.
            weight.mul_add(far, (1. - weight) * near)
        }
    }

    /// Advance one frame and return its value. Holds the target after arrival.
    pub fn advance(&mut self) -> f64 {
        self.advance_by(1)
    }

    /// Advance in constant work, returning the last value. Zero reads the
    /// current value; overshooting the end leaves the ramp at its target.
    pub fn advance_by(&mut self, frames: u64) -> f64 {
        self.remaining = self.remaining.saturating_sub(frames);
        self.value()
    }
}

/// One-pole exponential smoothing in caller-selected units.
///
/// Supply one target per frame, even when it has not changed. The first call
/// takes one step from the initial value. After one time constant about 63.2%
/// of a fixed change has been applied, not 100%. No allocation or lookahead.
///
/// ```
/// use chassis_dsp::smooth::OnePole;
/// let mut gain = OnePole::new(48_000., 10., 1.)?;
/// let mut stereo = [[0.5, -0.5]; 480];
/// for [left, right] in &mut stereo {
///     let g = gain.advance(0.)?; // one linear gain for both channels
///     *left *= g;
///     *right *= g;
/// }
/// assert!((gain.value() - (-1_f64).exp()).abs() < 1e-14);
/// # Ok::<(), chassis_dsp::smooth::SmoothError>(())
/// ```
#[derive(Clone, Debug)]
pub struct OnePole {
    step: f64,
    value: f64,
}

impl OnePole {
    /// Start at `initial` without a transition. Zero milliseconds is immediate.
    ///
    /// # Errors
    /// Rejects non-finite arguments and settings outside [`SmoothError`]'s ranges.
    pub fn new(sample_rate: f64, time_ms: f64, initial: f64) -> Result<Self, SmoothError> {
        if !SAMPLE_RATES.contains(&sample_rate) {
            return Err(SmoothError::SampleRate);
        }
        let step = step(sample_rate, time_ms).ok_or(SmoothError::TimeConstant)?;
        if !initial.is_finite() {
            return Err(SmoothError::NonFiniteValue);
        }
        Ok(Self {
            step,
            value: initial,
        })
    }

    /// Current value, without advancing time.
    #[must_use]
    pub const fn value(&self) -> f64 {
        self.value
    }

    /// Jump to a new value without changing the time constant.
    ///
    /// # Errors
    /// A non-finite value leaves the smoother unchanged.
    pub fn reset(&mut self, value: f64) -> Result<(), SmoothError> {
        if !value.is_finite() {
            return Err(SmoothError::NonFiniteValue);
        }
        self.value = value;
        Ok(())
    }

    /// Take one frame's step toward `target` and return the updated value.
    /// A new target starts from the current value. Very short time constants
    /// can round to an immediate step; tiny updates can round away.
    ///
    /// # Errors
    /// A non-finite target leaves the smoother unchanged and consumes no frame.
    #[inline]
    pub fn advance(&mut self, target: f64) -> Result<f64, SmoothError> {
        if !target.is_finite() {
            return Err(SmoothError::NonFiniteValue);
        }
        let delta = target - self.value;
        self.value = if self.step >= 1. {
            target
        } else if !delta.is_finite() {
            // Opposite extremes: the weighted terms cannot overflow their sum.
            self.step.mul_add(target, (1. - self.step) * self.value)
        } else if self.step <= 0.5 {
            self.step.mul_add(delta, self.value)
        } else {
            // Interpolate from the nearer endpoint to avoid cancellation.
            (self.step - 1.).mul_add(delta, target)
        };
        Ok(self.value)
    }
}
