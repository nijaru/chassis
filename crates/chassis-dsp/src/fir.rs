//! Direct convolution with a short, fixed impulse response.

use crate::{delay::DelayLine, fourier::Sum};
use core::fmt;
use std::borrow::Cow;

/// Failure to prepare a [`Fir`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirError {
    /// A filter needs at least the current-sample coefficient.
    Empty,
    /// All coefficients must be finite.
    NonFinite,
    /// The input history could not be reserved.
    Allocation,
}

impl fmt::Display for FirError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "expected at least one FIR coefficient",
            Self::NonFinite => "FIR coefficients must be finite",
            Self::Allocation => "could not reserve FIR history",
        })
    }
}

impl core::error::Error for FirError {}

/// One channel of causal finite impulse response filtering.
///
/// Coefficient `k` multiplies the input from `k` samples ago. Inputs before
/// the start are zero. Each output uses one product per coefficient, with
/// compensated summation. Supply finite samples and leave headroom for
/// products and partial sums. There is no normalization or clipping.
///
/// Prepare, clone and destroy outside processing. Cloning copies history
/// and any owned coefficients. Independent channels can borrow the same
/// coefficients and keep separate histories.
///
/// ```
/// use chassis_dsp::fir::Fir;
/// let taps = [0.5, 0.25, -0.125];
/// let mut filter = Fir::new(&taps)?;
/// let mut audio = [1., 2.];
/// filter.process(&mut audio);
/// assert_eq!(audio, [0.5, 1.25]);
/// let mut tail = [0.; 2];
/// filter.process(&mut tail);
/// assert_eq!(tail, [0.375, -0.25]);
/// # Ok::<(), chassis_dsp::fir::FirError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Fir<'a> {
    coefficients: Cow<'a, [f64]>,
    history: DelayLine<f64>,
}

impl<'a> Fir<'a> {
    /// Borrow a slice or take ownership of a `Vec<f64>` without copying it.
    /// For N coefficients, reserve N − 1 samples of input history.
    ///
    /// # Errors
    /// Rejects empty or non-finite coefficients and history allocation failure.
    pub fn new(coefficients: impl Into<Cow<'a, [f64]>>) -> Result<Self, FirError> {
        let coefficients = coefficients.into();
        if coefficients.is_empty() {
            return Err(FirError::Empty);
        }
        if !coefficients.iter().all(|v| v.is_finite()) {
            return Err(FirError::NonFinite);
        }
        let history = DelayLine::new(coefficients.len() - 1).map_err(|_| FirError::Allocation)?;
        Ok(Self {
            coefficients,
            history,
        })
    }

    /// Impulse response in processing order, suitable for
    /// [`from_impulse`](crate::response::from_impulse).
    #[must_use]
    pub fn coefficients(&self) -> &[f64] {
        &self.coefficients
    }

    /// Number of zeros sufficient to emit all pending output. This is not
    /// a latency or group delay. Trailing zero coefficients still count.
    #[must_use]
    pub fn drain_samples(&self) -> usize {
        self.history.delay()
    }

    /// Discard pending output without changing coefficients or reallocating.
    pub fn reset(&mut self) {
        self.history.reset();
    }

    /// Advance the filter by one input and return the corresponding output.
    #[must_use]
    pub fn process_sample(&mut self, input: f64) -> f64 {
        let mut sum = Sum::default();
        sum.add(self.coefficients[0] * input);
        for (&tap, sample) in self.coefficients[1..]
            .iter()
            .zip(self.history.newest_first())
        {
            sum.add(tap * sample);
        }
        let _ = self.history.process_sample(input);
        sum.value()
    }

    /// Filter a block in place. Empty blocks leave the history untouched.
    pub fn process(&mut self, samples: &mut [f64]) {
        for sample in samples {
            *sample = self.process_sample(*sample);
        }
    }
}
