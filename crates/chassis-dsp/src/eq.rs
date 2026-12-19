//! Fixed peaking equalization on caller-owned samples.

use core::{f64::consts::TAU, fmt};

/// A setting outside the supported finite design range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EqError {
    /// Sample rate must be positive and finite.
    SampleRate,
    /// The center must be separated from DC and Nyquist by at least 0.00001 cycles/sample.
    Center,
    /// Cookbook peaking Q must be in 0.05..=100.
    Q,
    /// Center gain must be in -48..=48 dB.
    Gain,
}

impl fmt::Display for EqError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SampleRate => "sample rate must be finite and positive",
            Self::Center => "center frequency must be 0.00001..=0.49999 times the sample rate",
            Self::Q => "peaking Q must be in 0.05..=100",
            Self::Gain => "peaking gain must be in -48..=48 dB",
        })
    }
}

impl core::error::Error for EqError {}

/// One fixed peaking band with one channel of history. Cloning copies history;
/// clone a fresh filter for independent channels. No allocation or clipping.
///
/// ```
/// use chassis_dsp::eq::PeakingEq;
/// let mut band = PeakingEq::new(48_000.0, 1_000.0, 0.7, -3.0)?;
/// let mut samples = [1.0, 0.0, 0.0];
/// band.process(&mut samples);
/// assert!(samples[0] < 1.0);
/// # Ok::<(), chassis_dsp::eq::EqError>(())
/// ```
#[derive(Clone, Debug)]
pub struct PeakingEq {
    feed: f64,
    a1: f64,
    a2: f64,
    state: [f64; 2],
}

impl PeakingEq {
    /// Prepare a silent filter. Frequencies are in Hz. Uses the Audio EQ
    /// Cookbook peaking Q convention: opposite gains at equal Q cancel.
    ///
    /// # Errors
    /// Rejects non-finite settings and values outside the ranges in [`EqError`].
    pub fn new(sample_rate: f64, center: f64, q: f64, gain_db: f64) -> Result<Self, EqError> {
        if !sample_rate.is_finite() || sample_rate <= 0.0 {
            return Err(EqError::SampleRate);
        }
        let cycles = center / sample_rate;
        if !(0.00001..=0.49999).contains(&cycles) {
            return Err(EqError::Center);
        }
        if !(0.05..=100.0).contains(&q) {
            return Err(EqError::Q);
        }
        if !(-48.0..=48.0).contains(&gain_db) {
            return Err(EqError::Gain);
        }
        let (sin, cos) = (TAU * cycles).sin_cos();
        let amplitude = 10_f64.powf(gain_db / 40.0);
        let alpha = sin / (2.0 * q);
        let damping = alpha / amplitude;
        let divisor = 1.0 + damping;
        // Filter only H(z) - 1. Its numerator is feed * (1 - z^-2).
        Ok(Self {
            feed: (alpha * amplitude - damping) / divisor,
            a1: -2.0 * cos / divisor,
            a2: (1.0 - damping) / divisor,
            state: [0.0; 2],
        })
    }

    /// Discard history without changing the band settings.
    pub fn reset(&mut self) {
        self.state = [0.0; 2];
    }

    /// Advance one channel by one sample. Use finite audio with headroom;
    /// non-finite values can persist until reset. Zero gain bypasses bit for bit.
    #[inline]
    pub fn process_sample(&mut self, sample: f64) -> f64 {
        if self.feed == 0.0 {
            return sample;
        }
        let drive = self.feed * sample;
        let correction = drive + self.state[0];
        self.state = [
            self.state[1] - self.a1 * correction,
            -drive - self.a2 * correction,
        ];
        sample + correction
    }

    /// Apply [`Self::process_sample`] to a mono block in place. Empty slices
    /// leave history unchanged.
    pub fn process(&mut self, samples: &mut [f64]) {
        for sample in samples {
            *sample = self.process_sample(*sample);
        }
    }
}
