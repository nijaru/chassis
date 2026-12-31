//! Fixed high-pass and peaking filters on caller-owned samples.

use core::{
    f64::consts::{PI, TAU},
    fmt,
};

/// A setting outside the supported finite design range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EqError {
    /// The preceding constant input must be finite.
    NonFiniteLevel,
    /// High-pass cutoff must be inside (0, 0.5) with a representable stable pole.
    Cutoff,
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
            Self::NonFiniteLevel => "preceding input level must be finite",
            Self::Cutoff => "expected a stable high-pass cutoff between DC and Nyquist",
            Self::SampleRate => "sample rate must be finite and positive",
            Self::Center => "center frequency must be 0.00001..=0.49999 times the sample rate",
            Self::Q => "peaking Q must be in 0.05..=100",
            Self::Gain => "peaking gain must be in -48..=48 dB",
        })
    }
}

impl core::error::Error for EqError {}

/// First-order high-pass with unity gain at Nyquist and one channel of history.
///
/// The filter starts at rest, so an initial offset produces a decaying step
/// response. For a known steady input use [`Self::prime_constant`] instead.
/// Keep history across blocks. Cloning copies the current state.
/// There is no allocation, clipping or fixed tail cutoff.
///
/// ```
/// use chassis_dsp::eq::HighPass;
/// let mut filter = HighPass::new(20. / 48_000.)?;
/// let mut audio = [0.25; 8192];
/// filter.process(&mut audio);
/// assert!(audio[0] > 0.24);
/// assert!(audio[8191].abs() < 1e-9);
/// # Ok::<(), chassis_dsp::eq::EqError>(())
/// ```
#[derive(Clone, Debug)]
pub struct HighPass {
    pole: f64,
    feed: f64,
    previous_input: f64,
    previous_output: f64,
}

impl HighPass {
    /// Prepare a filter with a half-power cutoff in cycles per sample.
    /// Divide the desired frequency in Hz by the sample rate in Hz.
    ///
    /// # Errors
    /// Returns [`EqError::Cutoff`] for non-finite frequencies, values outside
    /// the open interval (0, 0.5) or a pole rounding to magnitude one. Pole
    /// rounding can shift the realized cutoff near either endpoint.
    pub fn new(cutoff: f64) -> Result<Self, EqError> {
        if !(cutoff > 0. && cutoff < 0.5) {
            return Err(EqError::Cutoff);
        }
        // Reflect about 0.25 to keep tan's argument away from π/2. The
        // reflected pole changes sign. Compute the distance from unity
        // directly so small cutoffs survive rounding of the denominator.
        let t = (PI * cutoff.min(0.5 - cutoff)).tan();
        let p = 1. - 2. * t / (1. + t);
        let pole = if cutoff > 0.25 { -p } else { p };
        if pole.abs() >= 1. {
            return Err(EqError::Cutoff);
        }
        Ok(Self {
            pole,
            feed: pole.midpoint(1.),
            previous_input: 0.,
            previous_output: 0.,
        })
    }

    /// Steady-state `(real, imaginary)` gain at a frequency in cycles per sample.
    ///
    /// Evaluates the stored coefficients without reading or changing history.
    /// Returns `None` outside `0..=0.5` or for a non-finite frequency. Near DC
    /// or Nyquist, pole rounding can move the realized half-power frequency.
    /// This does not predict startup transients or peak output.
    ///
    /// ```
    /// use chassis_dsp::eq::HighPass;
    /// let cutoff = 5. / 48_000.;
    /// let filter = HighPass::new(cutoff)?;
    /// assert_eq!(filter.response(0.), Some((0., 0.)));
    /// let (re, im) = filter.response(cutoff).unwrap();
    /// assert!((re - 0.5).hypot(im - 0.5) < 1e-12);
    /// # Ok::<(), chassis_dsp::eq::EqError>(())
    /// ```
    #[must_use]
    pub fn response(&self, cycles_per_sample: f64) -> Option<(f64, f64)> {
        let f = cycles_per_sample;
        if !(0.0..=0.5).contains(&f) {
            return None;
        }
        match f {
            0.0 => return Some((0., 0.)),
            0.5 => return Some((1., 0.)),
            _ => {}
        }
        // Rotate numerator and denominator by exp(iπf). Measure the half
        // angle from the nearer endpoint to retain the small component.
        let (sin, cos) = if f <= 0.25 {
            (PI * f).sin_cos()
        } else {
            let (s, c) = (PI * (0.5 - f)).sin_cos();
            (c, s)
        };
        let real = (1. - self.pole) * cos;
        let imag = (1. + self.pole) * sin;
        let scale = 2. * self.feed * sin / real.mul_add(real, imag * imag);
        Some((scale * imag, scale * real))
    }

    /// Replace history with the steady state for a constant preceding input.
    ///
    /// Sets the previous input to `level` and previous output to zero without
    /// processing samples or changing the cutoff. The next sample is still
    /// processed normally. Use [`Self::reset`] for a real onset from silence;
    /// clone or replay the filter to recover a varying signal's history.
    ///
    /// # Errors
    /// A non-finite level returns [`EqError::NonFiniteLevel`] without changing history.
    ///
    /// ```
    /// use chassis_dsp::eq::HighPass;
    /// let mut filter = HighPass::new(5. / 48_000.)?;
    /// filter.prime_constant(0.25)?;
    /// assert_eq!(filter.process_sample(0.25), 0.);
    /// assert!(filter.process_sample(0.5) > 0.24);
    /// # Ok::<(), chassis_dsp::eq::EqError>(())
    /// ```
    pub fn prime_constant(&mut self, level: f64) -> Result<(), EqError> {
        if !level.is_finite() {
            return Err(EqError::NonFiniteLevel);
        }
        self.previous_input = level;
        self.previous_output = 0.;
        Ok(())
    }

    /// Restore silence before the next input without changing the cutoff.
    pub fn reset(&mut self) {
        self.previous_input = 0.;
        self.previous_output = 0.;
    }

    /// Advance one sample. Use finite inputs with headroom for differences
    /// and output. Overflow or non-finite samples can persist until reset.
    #[inline]
    pub fn process_sample(&mut self, sample: f64) -> f64 {
        let drive = self.feed * (sample - self.previous_input);
        self.previous_input = sample;
        self.previous_output = self.pole.mul_add(self.previous_output, drive);
        self.previous_output
    }

    /// Filter one mono block in place. Empty blocks leave history unchanged.
    pub fn process(&mut self, samples: &mut [f64]) {
        for sample in samples {
            *sample = self.process_sample(*sample);
        }
    }
}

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
