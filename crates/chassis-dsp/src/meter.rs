//! Signal-level measurements without component or callback dependencies.

mod centered;
pub use centered::{CenteredLevel, CenteredMeter, centered_level};
mod true_peak;
pub use true_peak::{TruePeakMeter, estimated_true_peak};

/// Unadjusted difference between aligned sample slices. See [`difference`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Difference {
    /// Largest absolute sample difference, in linear amplitude units.
    pub peak: f64,
    /// RMS of the differences, including frames that agree.
    pub rms: f64,
    /// Zero-based index of the first peak, or `None` for a numerical null.
    pub peak_index: Option<usize>,
}

/// Accumulate differences over successive aligned blocks, without storing samples.
///
/// The caller pairs the slices and handles latency. Indices count samples from
/// the first accepted block after construction or reset, not from each block.
///
/// ```
/// use chassis_dsp::meter::DifferenceMeter;
/// let mut meter = DifferenceMeter::new();
/// meter.observe(&[1., 0.], &[1., 0.]).unwrap();
/// let error = meter.observe(&[0., 0.], &[0.5, 0.]).unwrap();
/// assert_eq!(error.peak_index, Some(2));
/// assert_eq!(error.rms, 0.25);
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct DifferenceMeter {
    count: usize,
    peak: f64,
    peak_index: Option<usize>,
    rms: RmsMeter,
}

impl DifferenceMeter {
    /// Start an empty comparison.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Discard all previous pairs and restart indexing at zero.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Include a block and return the cumulative reading. Empty pairs are a no-op.
    ///
    /// Returns `None` without accepting any of the block on invalid data (see
    /// [`difference`]) or if the cumulative count exceeds `usize::MAX` or 2⁵³,
    /// the exact counting limit of the RMS accumulator.
    pub fn observe<A: Copy + Into<f64>, B: Copy + Into<f64>>(
        &mut self,
        reference: &[A],
        render: &[B],
    ) -> Option<Difference> {
        let count = self.count.checked_add(reference.len())?;
        if reference.len() != render.len() || count as u64 > 1 << 53 {
            return None;
        }
        let mut next = *self;
        for (index, (&a, &b)) in reference.iter().zip(render).enumerate() {
            let error = (b.into() - a.into()).abs();
            if !error.is_finite() {
                return None;
            }
            if error > next.peak {
                next.peak = error;
                next.peak_index = Some(self.count + index);
            }
            next.rms.observe_sample(error);
        }
        next.count = count;
        *self = next;
        Some(self.reading())
    }

    /// Return the current comparison without consuming it.
    #[must_use]
    pub fn reading(&self) -> Difference {
        Difference {
            peak: self.peak,
            rms: self.rms.rms(),
            peak_index: self.peak_index,
        }
    }
}

/// Compare aligned renders without adjusting gain, polarity or delay.
///
/// Samples are widened to f64 before subtraction. Compare one channel at a
/// time for a frame index. Equal samples (including opposite signed zeros)
/// and two empty slices give zero peak and RMS with no peak index. This
/// tests numerical agreement, not bitwise identity.
///
/// Returns `None` for unequal lengths, non-finite samples or subtraction
/// overflow, or more than 2⁵³ samples. Uses one pass and constant storage
/// without a difference buffer. For successive blocks use [`DifferenceMeter`].
///
/// ```
/// use chassis_dsp::meter::difference;
/// let error = difference(&[0_f32; 4], &[0., 0., -0.5, 0.]).unwrap();
/// assert_eq!(error.peak_index, Some(2));
/// assert_eq!(error.peak, 0.5);
/// assert_eq!(error.rms, 0.25);
/// ```
#[must_use]
pub fn difference<A: Copy + Into<f64>, B: Copy + Into<f64>>(
    reference: &[A],
    render: &[B],
) -> Option<Difference> {
    DifferenceMeter::new().observe(reference, render)
}

/// Streaming sample-peak meter.
///
/// The meter tracks the maximum absolute sample magnitude across every observed
/// sample. It does not distinguish channels or frames; keep one meter per
/// channel when channel-specific peaks are needed. Empty input contributes zero.
///
/// Any NaN sample makes [`peak`](Self::peak) return NaN until [`reset`](Self::reset)
/// is called. Infinities contribute an infinite peak. f32 samples are widened to
/// f64 exactly before comparison.
///
/// The meter performs no allocation and does not depend on the component runtime.
/// It measures sample peak, not inter-sample true peak.
///
/// ```
/// use chassis_dsp::meter::{PeakMeter, sample_peak};
///
/// let block = [0.25f32, -0.75, 0.5];
/// assert_eq!(sample_peak(&block), 0.75);
///
/// let mut meter = PeakMeter::new();
/// meter.observe(&block[..1]);
/// meter.observe(&block[1..]);
/// assert_eq!(meter.peak(), 0.75);
/// meter.reset();
/// assert_eq!(meter.peak(), 0.0);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PeakMeter {
    peak: f64,
    nan_seen: bool,
}

impl PeakMeter {
    /// Construct a meter with zero peak and no history.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            peak: 0.0,
            nan_seen: false,
        }
    }

    /// Discard accumulated peak and NaN state.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Observe one f64 sample.
    pub fn observe_sample(&mut self, sample: f64) {
        if sample.is_nan() {
            self.nan_seen = true;
            return;
        }
        let magnitude = sample.abs();
        if magnitude > self.peak {
            self.peak = magnitude;
        }
    }

    /// Observe every sample in a block.
    ///
    /// Arbitrary block partitions produce the same result as [`sample_peak`]
    /// over the concatenated samples. `f32` and `f64` inputs are supported.
    pub fn observe<S>(&mut self, samples: &[S])
    where
        S: Copy + Into<f64>,
    {
        for sample in samples {
            self.observe_sample((*sample).into());
        }
    }

    /// Return the maximum absolute sample magnitude, or NaN after a NaN input.
    #[must_use]
    pub fn peak(&self) -> f64 {
        if self.nan_seen { f64::NAN } else { self.peak }
    }
}

/// Measure the maximum absolute sample magnitude in one block.
///
/// Returns `0.0` for an empty slice. NaN, infinity, reset and channel semantics
/// match [`PeakMeter`].
#[must_use]
pub fn sample_peak<S>(samples: &[S]) -> f64
where
    S: Copy + Into<f64>,
{
    let mut meter = PeakMeter::new();
    meter.observe(samples);
    meter.peak()
}

/// Streaming root-mean-square (RMS) meter.
///
/// RMS is computed across every observed sample without distinguishing channels
/// or frames. Keep one meter per channel for channel-specific measurements.
/// Empty input has RMS `0.0`. Squared contributions are normalized by the largest
/// observed magnitude and accumulated in `f64` with compensated summation, so
/// finite samples across the full `f64` range do not overflow or underflow merely
/// from squaring. Observing arbitrary partial blocks in order produces the same
/// result as [`rms`] over the concatenated samples.
///
/// Any NaN sample makes [`rms`](Self::rms) return NaN until [`reset`](Self::reset)
/// is called. Otherwise any infinite sample makes the result infinite. The meter
/// performs no allocation and is not loudness or true-peak measurement.
///
/// ```
/// use chassis_dsp::meter::{RmsMeter, rms};
///
/// let block = [0.5f32, -0.5];
/// assert!((rms(&block) - 0.5).abs() < 1e-12);
///
/// let mut meter = RmsMeter::new();
/// meter.observe(&block[..1]);
/// meter.observe(&block[1..]);
/// assert_eq!(meter.rms(), rms(&block));
/// meter.reset();
/// assert_eq!(meter.rms(), 0.0);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RmsMeter {
    scale: f64,
    sum_squares: f64,
    compensation: f64,
    count: f64,
    nan_seen: bool,
    infinite_seen: bool,
}

impl RmsMeter {
    /// Construct a meter with no samples observed.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            scale: 0.0,
            sum_squares: 0.0,
            compensation: 0.0,
            count: 0.0,
            nan_seen: false,
            infinite_seen: false,
        }
    }

    /// Discard accumulated energy, count and non-finite state.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Observe one f64 sample.
    pub fn observe_sample(&mut self, sample: f64) {
        if sample.is_nan() {
            self.nan_seen = true;
            return;
        }
        if self.nan_seen {
            return;
        }
        if sample.is_infinite() {
            self.infinite_seen = true;
            return;
        }
        if self.infinite_seen {
            return;
        }
        let magnitude = sample.abs();
        if magnitude == 0.0 {
            self.count += 1.0;
            return;
        }
        if self.scale == 0.0 {
            self.scale = magnitude;
            self.sum_squares = 1.0;
            self.compensation = 0.0;
            self.count += 1.0;
            return;
        }
        if magnitude > self.scale {
            let ratio = self.scale / magnitude;
            let factor = ratio * ratio;
            self.sum_squares *= factor;
            self.compensation *= factor;
            self.scale = magnitude;
            self.add_normalized(1.0);
        } else {
            let ratio = magnitude / self.scale;
            self.add_normalized(ratio * ratio);
        }
        self.count += 1.0;
    }

    fn add_normalized(&mut self, square: f64) {
        let total = self.sum_squares + square;
        if self.sum_squares >= square {
            self.compensation += (self.sum_squares - total) + square;
        } else {
            self.compensation += (square - total) + self.sum_squares;
        }
        self.sum_squares = total;
    }

    /// Observe every sample in a block.
    ///
    /// `f32` and `f64` inputs are supported. Partial blocks may be observed in
    /// sequence and are equivalent to [`rms`] over the concatenated samples.
    pub fn observe<S>(&mut self, samples: &[S])
    where
        S: Copy + Into<f64>,
    {
        for sample in samples {
            self.observe_sample((*sample).into());
        }
    }

    /// Return the RMS value, `0.0` when empty, or NaN after a NaN input.
    #[must_use]
    pub fn rms(&self) -> f64 {
        if self.nan_seen {
            return f64::NAN;
        }
        if self.infinite_seen {
            return f64::INFINITY;
        }
        if self.count > 0.0 {
            self.scale * ((self.sum_squares + self.compensation) / self.count).sqrt()
        } else {
            0.0
        }
    }
}

/// Measure the root-mean-square value of one block.
///
/// Returns `0.0` for an empty slice. Precision, non-finite and accumulation
/// semantics match [`RmsMeter`].
#[must_use]
pub fn rms<S>(samples: &[S]) -> f64
where
    S: Copy + Into<f64>,
{
    let mut meter = RmsMeter::new();
    meter.observe(samples);
    meter.rms()
}

#[cfg(test)]
mod tests {
    use super::DifferenceMeter;

    #[test]
    fn cumulative_limit_accepts_the_last_sample_but_not_one_more() {
        let limit = usize::try_from(1_u64 << 53).unwrap_or(usize::MAX);
        let mut meter = DifferenceMeter {
            count: limit - 1,
            ..DifferenceMeter::new()
        };
        let last = meter.observe(&[0.], &[1.]).unwrap();
        assert_eq!(last.peak_index, Some(limit - 1));
        assert_eq!(meter.observe(&[0.], &[2.]), None);
        assert_eq!(meter.observe::<f64, f64>(&[], &[]), Some(last));
    }
}
