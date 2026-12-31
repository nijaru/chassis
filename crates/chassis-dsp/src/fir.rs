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

/// Invalid FIR design request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesignError {
    /// The Blackman low-pass accepts odd lengths from 5 through `u32::MAX`.
    TapCount,
    /// The cutoff must lie strictly between DC and Nyquist.
    Cutoff,
    /// The fractional part of a Lagrange delay must be in `0..=1`.
    Fraction,
}

impl fmt::Display for DesignError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TapCount => "expected an odd tap count from 5 through u32::MAX",
            Self::Cutoff => "expected a cutoff strictly between 0 and 0.5 cycles per sample",
            Self::Fraction => "expected a delay fraction in 0..=1",
        })
    }
}

impl core::error::Error for DesignError {}

/// Four Lagrange taps for a fixed delay of `1 + fraction` samples at DC.
///
/// The taps weight the current input through the input three samples ago,
/// in [`Fir`] order. Fractions zero and one give exact one- and two-sample
/// delays. At half a sample the response is symmetric with a Nyquist null;
/// other interior fractions have frequency-dependent group delay. Negative
/// outer taps can cause overshoot. No history or heap allocation is needed.
///
/// # Errors
/// Returns [`DesignError::Fraction`] for non-finite fractions or values
/// outside `0..=1`.
///
/// ```
/// use chassis_dsp::fir::{Fir, lagrange_delay, sample_peak_gain};
/// let taps = lagrange_delay(0.5)?;
/// assert_eq!(sample_peak_gain(&taps)?, 1.25);
/// let mut filter = Fir::new(&taps)?;
/// let mut impulse = [1., 0., 0., 0.];
/// filter.process(&mut impulse);
/// assert_eq!(impulse, taps);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn lagrange_delay(fraction: f64) -> Result<[f64; 4], DesignError> {
    match fraction {
        0.0 => return Ok([0., 1., 0., 0.]),
        1.0 => return Ok([0., 0., 1., 0.]),
        u if !(0.0..=1.0).contains(&u) => return Err(DesignError::Fraction),
        _ => {}
    }
    // Evaluate the basis on ages 0, 1, 2, 3 at 1 + u. Keep u separate
    // so a small offset isn't lost by subtracting 1 from the delay.
    let u = fraction;
    let v = 1. - u;
    let outer = -u * v;
    let inner = (1. + u) * (1. + v) * 0.5;
    Ok([
        outer * (1. + v) / 6.,
        inner * v,
        inner * u,
        outer * (1. + u) / 6.,
    ])
}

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

/// Failure to mix, analyze or prepare a [`Fir`] or [`ComplementaryFir`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirError {
    /// A filter needs at least the current-sample coefficient.
    Empty,
    /// All coefficients must be finite.
    NonFinite,
    /// A complementary split requires an odd length for whole-sample alignment.
    EvenLength,
    /// A complementary split requires equal coefficients on either side of center.
    Asymmetric,
    /// Both linear mix gains must be finite.
    NonFiniteGain,
    /// The parallel mix output must hold exactly max(N, M) coefficients.
    MixLength,
    /// The cascade output must hold exactly N + M − 1 coefficients.
    CascadeLength,
    /// A convolved coefficient was not finite.
    CascadeOverflow,
    /// A mixed coefficient was not finite.
    MixOverflow,
    /// The computed sample peak gain was not finite.
    GainOverflow,
    /// The input history could not be reserved.
    Allocation,
}

impl fmt::Display for FirError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "expected at least one FIR coefficient",
            Self::NonFinite => "FIR coefficients must be finite",
            Self::EvenLength => "expected an odd tap count for a complementary split",
            Self::Asymmetric => "expected symmetric taps for a complementary split",
            Self::NonFiniteGain => "FIR mix gains must be finite",
            Self::MixLength => "expected as many FIR mix coefficients as the longer path",
            Self::CascadeLength => "expected N + M - 1 cascade coefficients",
            Self::CascadeOverflow => "cascaded FIR coefficient overflowed",
            Self::MixOverflow => "mixed FIR coefficient overflowed",
            Self::GainOverflow => "FIR sample peak gain overflowed",
            Self::Allocation => "could not reserve FIR history",
        })
    }
}

impl core::error::Error for FirError {}

fn validate(taps: &[f64]) -> Result<(), FirError> {
    if taps.is_empty() {
        return Err(FirError::Empty);
    }
    if !taps.iter().all(|v| v.is_finite()) {
        return Err(FirError::NonFinite);
    }
    Ok(())
}

fn split_center(taps: &[f64]) -> Result<usize, FirError> {
    validate(taps)?;
    if taps.len().is_multiple_of(2) {
        return Err(FirError::EvenLength);
    }
    let center = taps.len() / 2;
    if !taps[..center].iter().eq(taps[center + 1..].iter().rev()) {
        return Err(FirError::Asymmetric);
    }
    Ok(center)
}

/// Write the impulse response of two fixed FIRs in series, in [`Fir`] order.
///
/// For lengths N and M, provide exactly N + M − 1 slots, including any
/// leading or trailing zeros. The combined drain is the sum of both drains.
/// This takes O(NM) work and constant extra space without allocation.
///
/// Equivalent to serial filtering in exact arithmetic. Compensated sums
/// reduce cancellation error, but products can round or underflow. Use
/// separate filters if the intermediate signal is needed or modified.
///
/// # Errors
/// Leaves `output` unchanged if either input is empty or non-finite, the
/// length is wrong, or a product or running sum overflows.
///
/// ```
/// use chassis_dsp::fir::{cascade, sample_peak_gain};
/// let mut taps = [0.; 3];
/// cascade(&[0.5, 0.5], &[1., -1.], &mut taps)?;
/// assert_eq!(taps, [0.5, 0., -0.5]);
/// assert_eq!(sample_peak_gain(&taps)?, 1.);
/// # Ok::<(), chassis_dsp::fir::FirError>(())
/// ```
pub fn cascade(first: &[f64], second: &[f64], output: &mut [f64]) -> Result<(), FirError> {
    validate(first)?;
    validate(second)?;
    if first.len().checked_add(second.len() - 1) != Some(output.len()) {
        return Err(FirError::CascadeLength);
    }
    let coefficients = (0..output.len()).map(|k| {
        // Only visit pairs whose ages sum to k.
        let start = (k + 1).saturating_sub(second.len());
        let end = (k + 1).min(first.len());
        let mut sum = Sum::default();
        for i in start..end {
            sum.add(first[i] * second[k - i]);
        }
        sum.value()
    });
    write_response(output, coefficients, FirError::CascadeOverflow)
}

fn write_response(
    output: &mut [f64],
    coefficients: impl ExactSizeIterator<Item = f64> + Clone,
    overflow: FirError,
) -> Result<(), FirError> {
    debug_assert_eq!(output.len(), coefficients.len());
    // Recompute rather than allocating a temporary response for rollback.
    if coefficients.clone().any(|x| !x.is_finite()) {
        return Err(overflow);
    }
    for (slot, coefficient) in output.iter_mut().zip(coefficients) {
        *slot = coefficient;
    }
    Ok(())
}

/// Mix two fixed FIR paths driven by the same input, in [`Fir`] order.
///
/// Gains are `[first, second]` in linear amplitude units. Weights apply at
/// equal sample ages, with zeros after the shorter response. No automatic
/// delay compensation: use `[1.]` for dry or `[0., 1.]` for dry delayed by
/// one sample. Takes linear work and constant space without allocation.
///
/// Equivalent in exact arithmetic to mixing the two filtered signals at
/// fixed gains. For changing gains, mix the signals instead. For a low
/// response and its aligned complement, see [`mix_complementary`].
///
/// # Errors
/// Leaves `output` unchanged for empty or non-finite responses, non-finite
/// gains, an output length other than `max(first.len(), second.len())`, or
/// a non-finite computed coefficient.
///
/// ```
/// use chassis_dsp::fir::mix_parallel;
/// let mut taps = [0.; 3];
/// mix_parallel(&[0., 1.], &[0.25, 0.5, 0.25], [0.5, 0.5], &mut taps)?;
/// assert_eq!(taps, [0.125, 0.75, 0.125]);
/// # Ok::<(), chassis_dsp::fir::FirError>(())
/// ```
pub fn mix_parallel(
    first: &[f64],
    second: &[f64],
    [a, b]: [f64; 2],
    output: &mut [f64],
) -> Result<(), FirError> {
    validate(first)?;
    validate(second)?;
    if !a.is_finite() || !b.is_finite() {
        return Err(FirError::NonFiniteGain);
    }
    if output.len() != first.len().max(second.len()) {
        return Err(FirError::MixLength);
    }
    let coefficients = (0..output.len()).map(|k| {
        let x = first.get(k).copied().unwrap_or(0.);
        let y = second.get(k).copied().unwrap_or(0.);
        weighted_sum(a, x, b, y)
    });
    write_response(output, coefficients, FirError::MixOverflow)
}

fn weighted_sum(a: f64, x: f64, b: f64, y: f64) -> f64 {
    // Recover the rounded product's residual when cancellation exposes it.
    // Fuse the other product so it need not fit before addition.
    let ax = a * x;
    if ax.is_finite() {
        return b.mul_add(y, ax) + a.mul_add(x, -ax);
    }
    let by = b * y;
    if by.is_finite() {
        return a.mul_add(x, by) + b.mul_add(y, -by);
    }
    // Both products overflowed, so all four factors exceed one in magnitude.
    // Scaling each by 2^-512 is exact and brings both products into range.
    let down = 2_f64.powi(-512);
    let up = 2_f64.powi(512);
    let (a, x, b, y) = (a * down, x * down, b * down, y * down);
    let ax = a * x;
    (b.mul_add(y, ax) + a.mul_add(x, -ax)) * up * up
}

/// Replace a symmetric response with the fixed linear mix of its two bands.
///
/// Gains are `[low, high]` in [`ComplementaryFir`] output order. Returns the
/// unchanged alignment delay D. The result is `(low - high) * taps` plus
/// `high` at D. Equal gains give a scaled delay. Use [`Fir`] to process the
/// result or [`sample_peak_gain`] to inspect it. This takes linear work and
/// constant space without allocation.
///
/// The mix is equivalent in exact arithmetic, not necessarily bitwise. Near
/// cancellation, rounding can be large relative to the remaining signal.
/// Use separate bands for time-varying gains or other band processing.
///
/// # Errors
/// Leaves the slice unchanged for empty, non-finite, even-length or asymmetric
/// taps, non-finite gains or a non-finite computed coefficient.
///
/// ```
/// use chassis_dsp::fir::{mix_complementary, sample_peak_gain};
/// let mut taps = [0.25, 0.5, 0.25];
/// let delay = mix_complementary(&mut taps, [1., 0.5])?;
/// assert_eq!(delay, 1);
/// assert_eq!(taps, [0.125, 0.75, 0.125]);
/// assert_eq!(sample_peak_gain(&taps)?, 1.);
/// # Ok::<(), chassis_dsp::fir::FirError>(())
/// ```
pub fn mix_complementary(taps: &mut [f64], [low, high]: [f64; 2]) -> Result<usize, FirError> {
    let center = split_center(taps)?;
    if !low.is_finite() || !high.is_finite() {
        return Err(FirError::NonFiniteGain);
    }
    // Opposite finite gains can overflow their difference even when all
    // weighted taps fit. Scale both down only in that case.
    let (low, high, scale) = if (low - high).is_finite() {
        (low, high, 1.)
    } else {
        (low * 0.5, high * 0.5, 2.)
    };
    // Recover the rounding error in the difference before cancellation
    // against the aligned high gain can expose it at the center tap.
    let delta = low - high;
    let residual = if low.abs() >= high.abs() {
        (low - delta) - high
    } else {
        (-high - delta) + low
    };
    let t = taps[center];
    let middle = residual.mul_add(t, delta.mul_add(t, high)) * scale;
    let side = |x: f64| (x * delta) * scale;
    if !middle.is_finite() || taps[..center].iter().any(|&x| !side(x).is_finite()) {
        return Err(FirError::MixOverflow);
    }
    taps[center] = middle;
    let (left, rest) = taps.split_at_mut(center);
    for (a, b) in left.iter_mut().zip(rest[1..].iter_mut().rev()) {
        *a = side(*a);
        *b = *a;
    }
    Ok(center)
}

fn magnitude_sum(terms: impl Iterator<Item = f64>) -> Result<f64, FirError> {
    let mut sum = Sum::default();
    for term in terms {
        sum.add(term.abs());
    }
    let gain = sum.value();
    if gain.is_finite() {
        Ok(gain)
    } else {
        Err(FirError::GainOverflow)
    }
}

/// Worst-case linear output sample magnitude for inputs bounded by one.
///
/// In exact arithmetic this is the sum of absolute tap values: choose each
/// input's sign to match its tap at one output instant. This is not sinusoidal
/// gain or an intersample peak. The compensated f64 result is an estimate,
/// not an upward-rounded safety margin. Takes linear work and no allocation.
///
/// # Errors
/// Rejects empty or non-finite taps and a non-finite computed sum.
///
/// ```
/// use chassis_dsp::fir::sample_peak_gain;
/// // Zero DC gain, but a transition from -1 to +1 produces +2.
/// assert_eq!(sample_peak_gain(&[1., -1.])?, 2.);
/// # Ok::<(), chassis_dsp::fir::FirError>(())
/// ```
pub fn sample_peak_gain(taps: &[f64]) -> Result<f64, FirError> {
    validate(taps)?;
    magnitude_sum(taps.iter().copied())
}

/// Return separate `[low, high]` [sample peak gains](sample_peak_gain) for
/// a [`ComplementaryFir`]. Each maximum may require a different input.
/// Only the center tap changes magnitude in the complement. Takes linear
/// work without storing a second response or allocating filter history.
///
/// # Errors
/// Rejects empty, non-finite, even-length or asymmetric taps and non-finite
/// computed gains.
///
/// ```
/// use chassis_dsp::fir::complementary_sample_peak_gains;
/// let gains = complementary_sample_peak_gains(&[0.25, 0.375, 0.25])?;
/// assert_eq!(gains, [0.875, 1.125]);
/// # Ok::<(), chassis_dsp::fir::FirError>(())
/// ```
pub fn complementary_sample_peak_gains(taps: &[f64]) -> Result<[f64; 2], FirError> {
    let center = split_center(taps)?;
    let low = magnitude_sum(taps.iter().copied())?;
    // Form the center directly: subtracting its magnitude from the rounded
    // low gain would lose small side taps near an identity response.
    let high = magnitude_sum(
        taps.iter()
            .enumerate()
            .map(|(i, &tap)| if i == center { 1. - tap } else { -tap }),
    )?;
    Ok([low, high])
}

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

const GROUP: usize = 4;

impl<'a> Fir<'a> {
    /// Borrow a slice or take ownership of a `Vec<f64>` without copying it.
    /// For N coefficients, reserve N − 1 samples of input history.
    ///
    /// # Errors
    /// Rejects empty or non-finite coefficients and history allocation failure.
    pub fn new(coefficients: impl Into<Cow<'a, [f64]>>) -> Result<Self, FirError> {
        let coefficients = coefficients.into();
        validate(&coefficients)?;
        Self::from_validated(coefficients)
    }

    fn from_validated(coefficients: Cow<'a, [f64]>) -> Result<Self, FirError> {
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

    /// Replace history with the last N − 1 inputs before the next sample,
    /// oldest first. Missing older inputs are zero. Takes linear work in N
    /// without convolution or allocation. A single tap needs no history.
    ///
    /// ```
    /// use chassis_dsp::fir::Fir;
    /// let mut filter = Fir::new(&[0.5, 0.25, -0.125])?;
    /// let source = [1., 2., 3., 4.];
    /// filter.prime(&source[..3]);
    /// assert_eq!(filter.process_sample(source[3]), 2.5);
    /// # Ok::<(), chassis_dsp::fir::FirError>(())
    /// ```
    pub fn prime(&mut self, preceding: &[f64]) {
        self.history.prime(preceding);
    }

    /// Like [`prime`](Self::prime), with `silent` zero inputs after the slice.
    /// Resume partway through a drain without scratch or discarded convolution.
    /// At or beyond [`drain_samples`](Self::drain_samples), history is silent.
    pub fn prime_with_trailing_silence(&mut self, preceding: &[f64], silent: usize) {
        self.history.prime_with_trailing_silence(preceding, silent);
    }

    /// Discard pending output without changing coefficients or reallocating.
    pub fn reset(&mut self) {
        self.history.reset();
    }

    /// Advance the filter by one input and return the corresponding output.
    #[must_use]
    pub fn process_sample(&mut self, input: f64) -> f64 {
        self.process_group([input])[0]
    }

    // At tap k, lane i needs input n + i - k. Shift in one older
    // sample per tap, preserving the scalar summation order in every lane.
    fn process_group<const N: usize>(&mut self, inputs: [f64; N]) -> [f64; N] {
        let mut sums = inputs.map(|x| {
            let mut sum = Sum::default();
            sum.add(self.coefficients[0] * x);
            sum
        });
        let mut window = inputs;
        for (&tap, sample) in self.coefficients[1..]
            .iter()
            .zip(self.history.newest_first())
        {
            window.rotate_right(1);
            window[0] = sample;
            for (sum, x) in sums.iter_mut().zip(window) {
                sum.add(tap * x);
            }
        }
        for x in inputs {
            let _ = self.history.process_sample(x);
        }
        sums.map(|sum| sum.value())
    }

    /// Filter a block in place. Empty blocks leave the history untouched.
    pub fn process(&mut self, samples: &mut [f64]) {
        let (groups, tail) = samples.as_chunks_mut::<GROUP>();
        for group in groups {
            *group = self.process_group(*group);
        }
        for sample in tail {
            *sample = self.process_sample(*sample);
        }
    }
}

/// A split block must provide an output for each input sample in both bands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BandLengthMismatch {
    /// Input and low-band length.
    pub low: usize,
    /// High-band destination length.
    pub high: usize,
}

impl fmt::Display for BandLengthMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "band lengths differ: low {}, high {}",
            self.low, self.high
        )
    }
}

impl core::error::Error for BandLengthMismatch {}

/// Split one channel into a filtered signal and its delayed complement.
///
/// With a low-pass response the outputs are low and high bands. Their sum
/// reconstructs the input delayed by [`delay`](Self::delay), up to rounding.
/// This is amplitude complementarity, not constant power. Supply finite input
/// with headroom for filtering and subtraction. Each channel needs its own
/// history; cloning copies it. Prepare, clone and drop outside processing.
///
/// ```
/// use chassis_dsp::fir::{blackman_low_pass, ComplementaryFir};
/// let mut taps = [0.; 65];
/// blackman_low_pass(0.125, &mut taps)?;
/// let mut split = ComplementaryFir::new(&taps)?;
/// let mut low = [0.; 65];
/// low[0] = 1.;
/// let mut high = [0.; 65];
/// split.process(&mut low, &mut high)?;
/// let center = split.delay();
/// assert!((low[center] + high[center] - 1.).abs() < 1e-15);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct ComplementaryFir<'a> {
    filter: Fir<'a>,
}

impl<'a> ComplementaryFir<'a> {
    /// Borrow or own an odd, symmetric response such as [`blackman_low_pass`].
    /// No frequency shape or normalization is inferred or enforced.
    ///
    /// # Errors
    /// In addition to [`Fir::new`] errors, rejects even lengths and coefficients
    /// that are not exactly symmetric. A single tap gives zero delay.
    pub fn new(coefficients: impl Into<Cow<'a, [f64]>>) -> Result<Self, FirError> {
        let coefficients = coefficients.into();
        split_center(&coefficients)?;
        let filter = Fir::from_validated(coefficients)?;
        Ok(Self { filter })
    }

    /// Alignment delay of the sum, in samples.
    #[must_use]
    pub fn delay(&self) -> usize {
        self.filter.drain_samples() / 2
    }

    /// Number of zero inputs sufficient to drain both bands.
    #[must_use]
    pub fn drain_samples(&self) -> usize {
        self.filter.drain_samples()
    }

    /// Replace both bands' shared history as in [`Fir::prime`]. Pass the
    /// original inputs before the next sample, not either band's output.
    /// The sum still lags the input by [`delay`](Self::delay) samples.
    pub fn prime(&mut self, preceding: &[f64]) {
        self.filter.prime(preceding);
    }

    /// Like [`prime`](Self::prime), with `silent` zero inputs after the slice.
    /// Resume partway through a drain without scratch or discarded convolution.
    /// At or beyond [`drain_samples`](Self::drain_samples), history is silent.
    pub fn prime_with_trailing_silence(&mut self, preceding: &[f64], silent: usize) {
        self.filter.prime_with_trailing_silence(preceding, silent);
    }

    /// Clear both bands' shared history in place.
    pub fn reset(&mut self) {
        self.filter.reset();
    }

    /// Return `[low, high]` using one convolution and one history advance.
    #[must_use]
    pub fn process_sample(&mut self, input: f64) -> [f64; 2] {
        // The only center outside the past inputs is age zero (one tap).
        let aligned = self.filter.history.tap(self.delay()).unwrap_or(input);
        let low = self.filter.process_sample(input);
        [low, aligned - low]
    }

    /// Replace the input in `low` with the low band and overwrite `high`.
    /// Empty blocks leave history unchanged.
    ///
    /// # Errors
    /// Unequal lengths leave both slices and history unchanged.
    pub fn process(&mut self, low: &mut [f64], high: &mut [f64]) -> Result<(), BandLengthMismatch> {
        if low.len() != high.len() {
            return Err(BandLengthMismatch {
                low: low.len(),
                high: high.len(),
            });
        }
        // Without a full group, avoid the extra passes over the high band.
        if low.len() < GROUP {
            for (l, h) in low.iter_mut().zip(high) {
                [*l, *h] = self.process_sample(*l);
            }
            return Ok(());
        }
        // Stage the aligned input before filtering overwrites the block.
        let delay = self.delay();
        let (past, current) = high.split_at_mut(delay.min(high.len()));
        // The prefix needs ages delay through delay - past.len() + 1.
        let history = self.filter.history.newest_first().skip(delay - past.len());
        for (sample, x) in past.iter_mut().rev().zip(history) {
            *sample = x;
        }
        current.copy_from_slice(&low[..current.len()]);
        self.filter.process(low);
        for (h, l) in high.iter_mut().zip(low) {
            *h -= *l;
        }
        Ok(())
    }
}
