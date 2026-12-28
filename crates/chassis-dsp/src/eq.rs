//! Fixed peaking equalization on caller-owned samples.

use core::{
    f64::consts::{PI, TAU},
    fmt,
};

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

    /// Complex steady-state response `(real, imaginary)` at `hz / sample_rate`.
    /// Evaluates the prepared coefficients at z = exp(i 2πf), independently
    /// of channel history. DC, Nyquist and bypass return exactly `(1, 0)`.
    /// Returns `None` outside 0..=0.5 cycles per sample or for non-finite input.
    ///
    /// ```
    /// use chassis_dsp::eq::PeakingEq;
    /// use chassis_dsp::gain::amplitude_to_db;
    /// let band = PeakingEq::new(48_000., 1_000., 2., 6.)?;
    /// let (re, im) = band.response(1_000. / 48_000.).unwrap();
    /// let gain_db = amplitude_to_db(re.hypot(im));
    /// let phase_radians = im.atan2(re);
    /// assert!((gain_db - 6.).abs() < 1e-10);
    /// assert!(phase_radians.abs() < 1e-10);
    /// # Ok::<(), chassis_dsp::eq::EqError>(())
    /// ```
    #[must_use]
    pub fn response(&self, cycles_per_sample: f64) -> Option<(f64, f64)> {
        let f = cycles_per_sample;
        if !(0.0..=0.5).contains(&f) {
            return None;
        }
        if self.feed == 0.0 || matches!(f, 0.0 | 0.5) {
            return Some((1.0, 0.0));
        }

        // Multiply the correction by z/z: numerator i·2·feed·sin(ω),
        // denominator a1 + (1+a2)cos(ω) + i·(1-a2)sin(ω).
        // Sum the cancelling terms at the nearer endpoint first and use
        // 1-cos(x) = 2 sin²(x/2) to retain narrow edge resonances.
        let (distance, polarity) = if f <= 0.25 { (f, 1.0) } else { (0.5 - f, -1.0) };
        let (s, c) = (PI * distance).sin_cos();
        let sin = 2.0 * s * c;
        let edge = (1.0 + polarity * self.a1) + self.a2;
        let real = polarity * (edge - 2.0 * s * s * (1.0 + self.a2));
        let imag = (1.0 - self.a2) * sin;
        let scale = 2.0 * self.feed * sin / (real * real + imag * imag);
        Some((1.0 + scale * imag, scale * real))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_edge_response_tracks_rounded_coefficients() {
        // Independent 60-digit decimal evaluation at the exact binary64
        // frequencies and coefficients, not the ideal design parameters.
        for (f, feed, a1, expected) in [
            (
                0.00001,
                4.959_266_599_012_641e-6,
                -1.999_999_956_407_94,
                (251.188_642_933_964_81, -0.007_202_272_480_192_336),
            ),
            (
                0.49999,
                4.959_266_599_037_421e-6,
                1.999_999_956_407_94,
                (251.188_642_935_169_27, 0.007_203_065_530_402_992),
            ),
        ] {
            let band = PeakingEq {
                feed,
                a1,
                a2: 0.999_999_960_355_781_6,
                state: [0.; 2],
            };
            let (re, im) = band.response(f).unwrap();
            assert!((re - expected.0).hypot(im - expected.1) < 1e-9);
        }
    }
}
