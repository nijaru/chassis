//! Dynamics processing on caller-owned PCM.

use crate::gain::{amplitude_to_db, db_to_amplitude};
use core::fmt;

/// Unsupported compressor setting. Values are rejected, never clamped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompressorError {
    /// Sample rate outside 1–768 kHz.
    SampleRate,
    /// Threshold outside −120 to +24 dBFS.
    Threshold,
    /// Ratio outside 1:1 to 100:1.
    Ratio,
    /// Attack outside 0–60,000 ms.
    Attack,
    /// Release outside 0–60,000 ms.
    Release,
}

impl fmt::Display for CompressorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SampleRate => "sample rate must be 1000..=768000 Hz",
            Self::Threshold => "threshold must be -120..=24 dBFS",
            Self::Ratio => "ratio must be 1..=100",
            Self::Attack => "attack must be 0..=60000 ms",
            Self::Release => "release must be 0..=60000 ms",
        })
    }
}

impl core::error::Error for CompressorError {}

/// A planar stereo block must have one sample per channel for every frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StereoLengthMismatch {
    /// Number of left-channel samples supplied.
    pub left: usize,
    /// Number of right-channel samples supplied.
    pub right: usize,
}

impl fmt::Display for StereoLengthMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "stereo channel lengths differ: left {}, right {}",
            self.left, self.right
        )
    }
}

impl core::error::Error for StereoLengthMismatch {}

/// Feed-forward, hard-knee peak compressor with no lookahead or makeup gain.
///
/// Use one instance per independent detector. For an external key, use
/// [`next_gain`](Self::next_gain) or [`next_stereo_gain`](Self::next_stereo_gain)
/// instead of processing the program directly. Cloning copies the current
/// gain history. Feed finite PCM; this is not a peak limiter.
///
/// ```
/// use chassis_dsp::dynamics::Compressor;
/// let mut compressor = Compressor::new(48_000., -12., 2., 0., 100.)?;
/// let [left, right] = compressor.process_stereo([1., -0.25]);
/// assert!((20. * left.log10() + 6.).abs() < 1e-10);
/// assert_eq!(right, -0.25 * left);
/// # Ok::<(), chassis_dsp::dynamics::CompressorError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Compressor {
    sample_rate: f64,
    threshold_db: f64,
    slope: f64,
    attack: f64,
    release: f64,
    reduction_db: f64,
}

impl Compressor {
    /// Prepare the compressor. Threshold is relative to unit amplitude. A ratio
    /// of 1 starts at unity gain. Attack and release are time constants for gain
    /// reduction in dB: one time constant closes 1 − 1/e of the remaining gap.
    /// Zero means immediate. Fractional sample rates are accepted from 1,000
    /// through 768,000 Hz inclusive.
    ///
    /// # Errors
    /// Returns [`CompressorError`] for non-finite or out-of-range settings.
    pub fn new(
        sample_rate: f64,
        threshold_db: f64,
        ratio: f64,
        attack_ms: f64,
        release_ms: f64,
    ) -> Result<Self, CompressorError> {
        if !(1000.0..=768_000.0).contains(&sample_rate) {
            return Err(CompressorError::SampleRate);
        }
        Self::validate_threshold(threshold_db)?;
        let slope = Self::slope_for_ratio(ratio)?;
        Ok(Self {
            sample_rate,
            threshold_db,
            slope,
            attack: Self::step(sample_rate, attack_ms).ok_or(CompressorError::Attack)?,
            release: Self::step(sample_rate, release_ms).ok_or(CompressorError::Release)?,
            reduction_db: 0.0,
        })
    }

    fn step(sample_rate: f64, ms: f64) -> Option<f64> {
        if !(0.0..=60_000.0).contains(&ms) {
            return None;
        }
        Some(if ms == 0.0 {
            1.0
        } else {
            -(-1000.0 / (ms * sample_rate)).exp_m1()
        })
    }

    fn slope_for_ratio(ratio: f64) -> Result<f64, CompressorError> {
        if !(1.0..=100.0).contains(&ratio) {
            return Err(CompressorError::Ratio);
        }
        Ok(1.0 - ratio.recip())
    }

    fn validate_threshold(db: f64) -> Result<(), CompressorError> {
        if (-120.0..=24.0).contains(&db) {
            Ok(())
        } else {
            Err(CompressorError::Threshold)
        }
    }

    /// Change the threshold in dBFS for the next detector frame.
    ///
    /// Existing reduction in dB is preserved. Attack and release govern the
    /// response to the new target; zero times can produce a gain step.
    /// [Reset](Self::reset) keeps the edit.
    ///
    /// # Errors
    /// Returns [`CompressorError::Threshold`] without changing settings or history
    /// for non-finite values or values outside −120 through +24 dBFS.
    ///
    /// ```
    /// use chassis_dsp::dynamics::Compressor;
    /// let mut c = Compressor::new(48_000., -20., 2., 0., 10.)?;
    /// let mut audio = [[0.05, -1.], [0.01, -0.005]];
    /// c.process_stereo_block(&mut audio[..1]);
    /// c.set_threshold_db(-30.)?;
    /// c.process_stereo_block(&mut audio[1..]);
    /// assert!(audio[1][0] < 0.01); // Still releasing from the right-channel peak.
    /// # Ok::<(), chassis_dsp::dynamics::CompressorError>(())
    /// ```
    pub fn set_threshold_db(&mut self, threshold_db: f64) -> Result<(), CompressorError> {
        Self::validate_threshold(threshold_db)?;
        self.threshold_db = threshold_db;
        Ok(())
    }

    /// Change the compression ratio for the next detector frame without
    /// changing the current reduction. At 1:1, existing reduction releases
    /// toward zero even on loud input. [Reset](Self::reset) keeps the ratio.
    ///
    /// # Errors
    /// Returns [`CompressorError::Ratio`] without changing settings or history
    /// for non-finite values or ratios outside 1 through 100 inclusive.
    ///
    /// ```
    /// use chassis_dsp::dynamics::Compressor;
    /// let mut c = Compressor::new(48_000., -20., 2., 0., 10.)?;
    /// let compressed = c.next_gain(1.);
    /// c.set_ratio(1.)?;
    /// let releasing = c.next_gain(1.);
    /// assert!(compressed < releasing && releasing < 1.);
    /// # Ok::<(), chassis_dsp::dynamics::CompressorError>(())
    /// ```
    pub fn set_ratio(&mut self, ratio: f64) -> Result<(), CompressorError> {
        self.slope = Self::slope_for_ratio(ratio)?;
        Ok(())
    }

    /// Change the attack time constant at the prepared sample rate. The next
    /// increase in reduction uses this time, starting from the current value.
    /// Zero means immediate. Release is unchanged. [Reset](Self::reset) keeps the edit.
    ///
    /// # Errors
    /// Returns [`CompressorError::Attack`] without mutation unless the time is
    /// finite and in `0..=60_000` milliseconds.
    pub fn set_attack_ms(&mut self, ms: f64) -> Result<(), CompressorError> {
        self.attack = Self::step(self.sample_rate, ms).ok_or(CompressorError::Attack)?;
        Ok(())
    }

    /// Change the release time constant at the prepared sample rate. The next
    /// decrease in reduction uses this time, starting from the current value.
    /// Zero means immediate. Attack is unchanged. [Reset](Self::reset) keeps the edit.
    ///
    /// # Errors
    /// Returns [`CompressorError::Release`] without mutation unless the time is
    /// finite and in `0..=60_000` milliseconds.
    ///
    /// ```
    /// use chassis_dsp::dynamics::Compressor;
    /// let mut c = Compressor::new(48_000., -20., 2., 10., 100.)?;
    /// c.set_attack_ms(0.)?;
    /// assert!(c.next_gain(1.) < 1.);
    /// c.set_release_ms(0.)?;
    /// assert_eq!(c.gain_reduction_db(), 10.); // No detector step yet.
    /// assert_eq!(c.next_gain(0.), 1.);
    /// # Ok::<(), chassis_dsp::dynamics::CompressorError>(())
    /// ```
    pub fn set_release_ms(&mut self, ms: f64) -> Result<(), CompressorError> {
        self.release = Self::step(self.sample_rate, ms).ok_or(CompressorError::Release)?;
        Ok(())
    }

    /// Static gain reduction in dB for a detector level in dBFS.
    ///
    /// Uses the current threshold and ratio without reading or advancing the
    /// envelope. Subtract the reduction from the input level to plot the
    /// self-keyed output curve before mixing. For actual smoothed reduction,
    /// use [`gain_reduction_db`](Self::gain_reduction_db).
    ///
    /// Accepts any finite level. Negative infinity (silence) targets zero;
    /// NaN and positive infinity return `None`.
    ///
    /// ```
    /// use chassis_dsp::dynamics::Compressor;
    /// let c = Compressor::new(48_000., -24., 4., 10., 50.)?;
    /// // 12 dB above threshold becomes 3 dB above it.
    /// assert_eq!(c.target_reduction_db(-12.), Some(9.));
    /// assert_eq!(c.gain_reduction_db(), 0.);
    /// # Ok::<(), chassis_dsp::dynamics::CompressorError>(())
    /// ```
    #[must_use]
    pub fn target_reduction_db(&self, level_dbfs: f64) -> Option<f64> {
        (level_dbfs < f64::INFINITY).then(|| self.static_reduction(level_dbfs))
    }

    fn static_reduction(&self, level_dbfs: f64) -> f64 {
        (level_dbfs - self.threshold_db).max(0.0) * self.slope
    }

    /// Nonnegative, smoothed gain reduction in dB from the last detector
    /// frame, before any caller-provided wet/dry mix.
    ///
    /// Starts at zero and returns to zero on [reset](Self::reset). Processing
    /// a silent key advances release; reads, empty blocks and setting edits leave
    /// the value unchanged. This is neither the target nor a block maximum.
    #[must_use]
    pub const fn gain_reduction_db(&self) -> f64 {
        self.reduction_db
    }

    /// Restore unity gain without changing settings.
    pub fn reset(&mut self) {
        self.reduction_db = 0.0;
    }

    fn gain(&mut self, peak: f64) -> f64 {
        let target = if self.slope == 0.0 || peak == 0.0 {
            if self.reduction_db == 0.0 {
                return 1.0;
            }
            0.0
        } else {
            self.static_reduction(amplitude_to_db(peak))
        };
        let delta = target - self.reduction_db;
        let step = if delta > 0.0 {
            self.attack
        } else {
            self.release
        };
        self.reduction_db = if step < 1.0 {
            self.reduction_db + step * delta
        } else {
            target
        };
        // Below this point the multiplier rounds to unity. Avoid subnormal decay.
        if target == 0.0 && self.reduction_db < f64::EPSILON {
            self.reduction_db = 0.0;
        }
        db_to_amplitude(-self.reduction_db)
    }

    /// Advance the detector by one finite mono key sample and return the
    /// smoothed linear gain for this frame. Key polarity does not matter.
    ///
    /// Call once per frame, even when the program is silent. Apply the result
    /// to every linked program channel. All processing methods share history:
    /// calling [`process_sample`](Self::process_sample) would advance it again.
    ///
    /// ```
    /// use chassis_dsp::dynamics::Compressor;
    /// let mut duck = Compressor::new(48_000., -20., 2., 0., 10.)?;
    /// let gain = duck.next_gain(-1.); // 10 dB reduction from a mono key
    /// let output = [0.5, -0.25].map(|sample| sample * gain);
    /// assert!((output[0] - 0.5 * 10_f64.powf(-0.5)).abs() < 1e-12);
    /// # Ok::<(), chassis_dsp::dynamics::CompressorError>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn next_gain(&mut self, key: f64) -> f64 {
        self.gain(key.abs())
    }

    /// Like [`next_gain`](Self::next_gain), but advance once using the larger
    /// absolute sample of a finite stereo key. Returns one linear multiplier,
    /// regardless of how many program channels share it.
    #[must_use]
    #[inline]
    pub fn next_stereo_gain(&mut self, [left, right]: [f64; 2]) -> f64 {
        self.gain(left.abs().max(right.abs()))
    }

    /// Advance one mono sample, applying the updated gain immediately.
    #[inline]
    pub fn process_sample(&mut self, sample: f64) -> f64 {
        sample * self.next_gain(sample)
    }

    /// Advance one stereo frame, linking both gains to the larger magnitude.
    #[inline]
    pub fn process_stereo(&mut self, frame: [f64; 2]) -> [f64; 2] {
        let gain = self.next_stereo_gain(frame);
        frame.map(|sample| sample * gain)
    }

    /// Process a mono block in place. Empty input leaves history unchanged.
    pub fn process(&mut self, samples: &mut [f64]) {
        for sample in samples {
            *sample = self.process_sample(*sample);
        }
    }

    /// Process two channels in place without packing them into frames.
    /// Like [`process_stereo_block`](Self::process_stereo_block), advances the
    /// linked detector once per pair. Two empty slices leave history unchanged.
    ///
    /// # Errors
    /// Unequal lengths return [`StereoLengthMismatch`] before changing either
    /// channel or the detector. Correct the slices and retry the same block.
    ///
    /// ```
    /// use chassis_dsp::dynamics::Compressor;
    /// let mut c = Compressor::new(48_000., -20., 2., 0., 10.).unwrap();
    /// let mut left = [0.1, 0.01];
    /// let mut right = [-1., 0.];
    /// c.process_stereo_planar(&mut left, &mut right)?;
    /// assert!(left[0] < 0.1 && left[1] < 0.01);
    /// # Ok::<(), chassis_dsp::dynamics::StereoLengthMismatch>(())
    /// ```
    pub fn process_stereo_planar(
        &mut self,
        left: &mut [f64],
        right: &mut [f64],
    ) -> Result<(), StereoLengthMismatch> {
        if left.len() != right.len() {
            return Err(StereoLengthMismatch {
                left: left.len(),
                right: right.len(),
            });
        }
        for (l, r) in left.iter_mut().zip(right) {
            [*l, *r] = self.process_stereo([*l, *r]);
        }
        Ok(())
    }

    /// Process complete linked stereo frames in place.
    pub fn process_stereo_block(&mut self, frames: &mut [[f64; 2]]) {
        for frame in frames {
            *frame = self.process_stereo(*frame);
        }
    }
}
