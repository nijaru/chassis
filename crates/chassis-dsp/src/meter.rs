//! Sample-magnitude measurement without component or callback dependencies.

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
