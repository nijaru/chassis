use core::f64::consts::PI;

use super::PeakMeter;

use std::sync::LazyLock;

const RADIUS: u32 = 32;
const FACTOR: u32 = 8;
const TAPS: usize = 2 * RADIUS as usize;
// Seven fractional phases plus a zero column for a full vector row.
const LANES: usize = FACTOR as usize;
type Weights = [[f64; LANES]; TAPS];

// Force initialization during construction, never in the sample loop.
static WEIGHTS: LazyLock<Weights> = LazyLock::new(|| {
    let mut weights = [[0.0; LANES]; TAPS];
    for (phase, fraction) in (1..FACTOR)
        .map(|i| f64::from(i) / f64::from(FACTOR))
        .enumerate()
    {
        let mut sum = 0.0;
        for (tap, row) in (0..2 * RADIUS).zip(&mut weights) {
            // Oldest to newest: samples -31 through +32 around the interval.
            let x = PI * (f64::from(tap) - f64::from(RADIUS - 1) - fraction);
            let angle = x / f64::from(RADIUS);
            let window = 0.42 + 0.5 * angle.cos() + 0.08 * (2.0 * angle).cos();
            row[phase] = window * (x.sin() / x);
            sum += row[phase];
        }
        for row in &mut weights {
            row[phase] /= sum;
        }
    }
    weights
});

/// Streaming 8× true-peak estimate for **one** PCM channel, in linear amplitude.
/// Not a claim of standards conformance. Intended for audio at 44.1 kHz or
/// higher with content up to 20 kHz. Oversampling is relative to the input rate.
///
/// Construct outside the callback. Processing, reset and finalization use fixed
/// storage. Keep one meter per channel; do not feed interleaved channel samples.
///
/// ```
/// use chassis_dsp::meter::TruePeakMeter;
/// let mut meter = TruePeakMeter::new();
/// meter.observe(&[1.0_f32]);
/// meter.observe(&[1.0_f32]);
/// assert!(meter.finish_and_reset() > 1.2);
/// assert_eq!(meter.peak(), 0.0);
/// ```
pub struct TruePeakMeter {
    weights: &'static Weights,
    history: [f64; TAPS],
    peak: PeakMeter,
}

impl Default for TruePeakMeter {
    fn default() -> Self {
        Self::new()
    }
}

impl TruePeakMeter {
    /// Prepare the shared table of seven fractional phases of a Blackman-windowed sinc. The eighth
    /// (integer) phase uses the input samples directly.
    #[must_use]
    pub fn new() -> Self {
        Self {
            weights: LazyLock::force(&WEIGHTS),
            history: [0.0; TAPS],
            peak: PeakMeter::new(),
        }
    }

    /// Forget all history and measurements, retaining the prepared filter.
    pub fn reset(&mut self) {
        self.history.fill(0.0);
        self.peak.reset();
    }

    /// Observe one sample. NaN dominates infinity; both persist until reset.
    /// Use ordinary finite PCM with headroom for intermediate sums.
    pub fn observe_sample(&mut self, sample: f64) {
        self.peak.observe_sample(sample);
        self.history.copy_within(1.., 0);
        self.history[TAPS - 1] = if sample.is_finite() { sample } else { 0.0 };
        let mut interpolated = [0.0; LANES];
        for (&value, row) in self.history.iter().zip(self.weights) {
            for (out, weight) in interpolated.iter_mut().zip(row) {
                *out += value * weight;
            }
        }
        // History is finite, so the zero column cannot raise the peak.
        // Reducing the full row lets the compiler vectorize the last pair.
        self.peak.observe(&interpolated);
    }

    /// Observe consecutive samples without padding between blocks.
    pub fn observe<S: Copy + Into<f64>>(&mut self, samples: &[S]) {
        for &sample in samples {
            self.observe_sample(sample.into());
        }
    }

    /// Running maximum including input samples immediately. Fractional peaks
    /// between frames n and n+1 are available after receiving frame n+32.
    #[must_use]
    pub fn peak(&self) -> f64 {
        self.peak.peak()
    }

    /// Include the complete zero-extended filter response, then start a fresh
    /// stream. Costs 63 additional input steps. Do not call between blocks.
    #[must_use]
    pub fn finish_and_reset(&mut self) -> f64 {
        for _ in 1..TAPS {
            self.observe_sample(0.0);
        }
        let peak = self.peak();
        self.reset();
        peak
    }
}

/// Estimate the linear true peak of one complete, zero-extended PCM channel.
/// Includes filter setup. For repeated use, keep a [`TruePeakMeter`].
#[must_use]
pub fn estimated_true_peak<S: Copy + Into<f64>>(samples: &[S]) -> f64 {
    let mut meter = TruePeakMeter::new();
    meter.observe(samples);
    meter.finish_and_reset()
}
