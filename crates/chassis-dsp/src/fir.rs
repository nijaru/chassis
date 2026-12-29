//! Short FIR design and direct convolution.

use crate::{
    delay::DelayLine,
    fourier::{Sum, phase},
};
use core::{
    f64::consts::{PI, TAU},
    fmt,
};
use std::borrow::Cow;

/// Invalid linear-phase low-pass design request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesignError {
    /// This design accepts odd lengths from 5 through `u32::MAX`.
    TapCount,
    /// The cutoff must lie strictly between DC and Nyquist.
    Cutoff,
}

impl fmt::Display for DesignError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TapCount => "expected an odd tap count from 5 through u32::MAX",
            Self::Cutoff => "expected a cutoff strictly between 0 and 0.5 cycles per sample",
        })
    }
}

impl core::error::Error for DesignError {}

/// Write an odd-length Blackman-windowed low-pass impulse response.
///
/// Returns the group delay in samples, `(taps.len() - 1) / 2`, away from
/// response nulls. Cutoff is the ideal sinc edge in cycles per sample, not
/// a guaranteed −3 dB point. Coefficients are symmetric and normalized for
/// unity DC. Design takes linear work, no heap storage and no filter state.
///
/// # Errors
/// Leaves the destination unchanged unless the length is odd and in
/// `5..=u32::MAX` and the cutoff is finite and strictly between 0 and 0.5.
///
/// ```
/// use chassis_dsp::{fir::{blackman_low_pass, Fir}, response::from_impulse};
/// let mut taps = [0.; 65];
/// let delay = blackman_low_pass(6_000. / 48_000., &mut taps)?;
/// assert_eq!(delay, 32);
/// let (re, im) = from_impulse(&taps, 12_000. / 48_000.).unwrap();
/// assert!(re.hypot(im) < 0.0001);
/// let mut filter = Fir::new(&taps)?;
/// filter.process(&mut [1., 0., 0.]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn blackman_low_pass(cutoff: f64, taps: &mut [f64]) -> Result<usize, DesignError> {
    let n = u32::try_from(taps.len()).map_err(|_| DesignError::TapCount)?;
    if n < 5 || n.is_multiple_of(2) {
        return Err(DesignError::TapCount);
    }
    if !(cutoff > 0.0 && cutoff < 0.5) {
        return Err(DesignError::Cutoff);
    }
    let center = taps.len() / 2;
    let mut dc = Sum::default();
    // Divide out the common 2*cutoff before normalization so even a
    // subnormal cutoff approaches the normalized window without underflow.
    dc.add(1.0);
    for (i, tap) in (0..n / 2).zip(&mut taps[..center]) {
        // Equivalent to 0.42 - 0.5 cos(2a) + 0.08 cos(4a), without
        // cancellation near the endpoints.
        let s = (PI * f64::from(i) / f64::from(n - 1)).sin();
        let square = s * s;
        let window = square * (0.36 + 0.64 * square);
        let distance = f64::from(n / 2 - i);
        let sinc = phase(cutoff, distance).0 / (TAU * (cutoff * distance));
        *tap = window * sinc;
        dc.add(2.0 * *tap);
    }
    let scale = dc.value().recip();
    taps[center] = scale;
    let (left, rest) = taps.split_at_mut(center);
    for (a, b) in left.iter_mut().zip(rest[1..].iter_mut().rev()) {
        *a *= scale;
        *b = *a;
    }
    Ok(center)
}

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
