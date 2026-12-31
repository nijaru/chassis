//! Amplitude conversions, block mixing, crossfades and sample-positioned gain.

use crate::{fourier::Sum, meter::RmsMeter};
use core::{
    f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2},
    fmt,
};

/// Gain law for two aligned sources. The caller controls timing and headroom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crossfade {
    /// Gains sum to one. Identical inputs keep their level.
    Linear,
    /// Cosine and sine gains. Their squares sum to one in exact arithmetic.
    /// Identical inputs gain about 3 dB at the midpoint.
    EqualPower,
}

impl Crossfade {
    /// Return `[outgoing, incoming]` linear gains, or `None` outside `0..=1`
    /// or for a non-finite position. Endpoints select one source exactly.
    /// At halfway both gains are 0.5 for linear or 1/√2 for equal power.
    ///
    /// Compute one pair per frame and reuse it across linked channels.
    /// Equal power preserves mean square for equal-level orthogonal inputs
    /// at a fixed position; it does not guarantee loudness or peak level.
    ///
    /// ```
    /// use chassis_dsp::{gain::Crossfade, smooth::LinearRamp};
    /// let mut position = LinearRamp::new(0.)?;
    /// position.set_target(1., 4)?;
    /// let [a, b] = Crossfade::Linear.gains(position.advance()).unwrap();
    /// assert_eq!(a * 0.5 + b * -0.5, 0.25);
    /// # Ok::<(), chassis_dsp::smooth::SmoothError>(())
    /// ```
    #[must_use]
    pub fn gains(self, position: f64) -> Option<[f64; 2]> {
        if !(0.0..=1.0).contains(&position) {
            return None;
        }
        if position == 0.0 {
            return Some([1., 0.]);
        }
        Some(match self {
            Self::Linear => [1. - position, position],
            Self::EqualPower => match position {
                // Use the same rounded weight on both paths for an exact null.
                0.5 => [FRAC_1_SQRT_2; 2],
                // Measure from the nearer endpoint to preserve the quiet path.
                p if p < 0.5 => {
                    let (sin, cos) = (FRAC_PI_2 * p).sin_cos();
                    [cos, sin]
                }
                p => {
                    let (sin, cos) = (FRAC_PI_2 * (1. - p)).sin_cos();
                    [sin, cos]
                }
            },
        })
    }
}

/// An audio block or per-frame gain schedule has the wrong length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixLengthMismatch {
    /// The two audio blocks must cover the same frames.
    Audio {
        /// Frame count of the block being overwritten.
        first: usize,
        /// Frame count of the other source.
        second: usize,
    },
    /// Each audio frame needs one gain pair.
    Gains {
        /// Frame count shared by both audio blocks.
        frames: usize,
        /// Number of available gain pairs.
        pairs: usize,
    },
}

impl fmt::Display for MixLengthMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Audio { first, second } => {
                write!(f, "mix block lengths differ: {first} and {second}")
            }
            Self::Gains { frames, pairs } => {
                write!(f, "expected {frames} mix gain pairs, got {pairs}")
            }
        }
    }
}

impl core::error::Error for MixLengthMismatch {}

/// Mix two aligned mono blocks into `first` with fixed linear gains `[a, b]`.
///
/// Each sample becomes `a * first[i] + b * second[i]`. Supply finite samples
/// and gains with headroom for both products and their sum. No clipping,
/// normalization, numerical validation or allocation. See [`mix_per_frame`]
/// for moving gains.
///
/// # Errors
/// Unequal lengths leave `first` unchanged. Two empty blocks are valid.
///
/// ```
/// use chassis_dsp::gain::mix;
/// let mut dry = [1., -0.5];
/// mix(&mut dry, &[0., 0.5], [0.25, 0.75])?;
/// assert_eq!(dry, [0.25, 0.25]);
/// # Ok::<(), chassis_dsp::gain::MixLengthMismatch>(())
/// ```
pub fn mix(first: &mut [f64], second: &[f64], gains: [f64; 2]) -> Result<(), MixLengthMismatch> {
    mix_pairs(first, second, core::iter::repeat_n(gains, first.len()))
}

/// Like [`mix`], with one `[first, second]` linear gain pair per frame.
///
/// Generate gains once per block and reuse them across linked channels.
/// Only lengths are checked. Mixing takes one pass and no allocation.
///
/// # Errors
/// All three slices must have the same length, otherwise `first` is unchanged.
///
/// ```
/// use chassis_dsp::{gain::{Crossfade, mix_per_frame}, smooth::LinearRamp};
/// let mut ramp = LinearRamp::new(0.)?;
/// ramp.set_target(1., 4)?;
/// let mut gains = [[0.; 2]; 4];
/// for pair in &mut gains {
///     *pair = Crossfade::Linear.gains(ramp.advance()).unwrap();
/// }
/// let mut left = [1.; 4];
/// let mut right = [-1.; 4];
/// mix_per_frame(&mut left, &[0.; 4], &gains)?;
/// mix_per_frame(&mut right, &[0.; 4], &gains)?;
/// assert_eq!(left, [0.75, 0.5, 0.25, 0.]);
/// assert_eq!(right, [-0.75, -0.5, -0.25, 0.]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn mix_per_frame(
    first: &mut [f64],
    second: &[f64],
    gains: &[[f64; 2]],
) -> Result<(), MixLengthMismatch> {
    mix_pairs(first, second, gains.iter().copied())
}

fn mix_pairs(
    first: &mut [f64],
    second: &[f64],
    gains: impl ExactSizeIterator<Item = [f64; 2]>,
) -> Result<(), MixLengthMismatch> {
    let frames = first.len();
    if second.len() != frames {
        return Err(MixLengthMismatch::Audio {
            first: frames,
            second: second.len(),
        });
    }
    if gains.len() != frames {
        return Err(MixLengthMismatch::Gains {
            frames,
            pairs: gains.len(),
        });
    }
    for ((x, &y), [a, b]) in first.iter_mut().zip(second).zip(gains) {
        *x = a * *x + b * y;
    }
    Ok(())
}

/// Convert decibels to a linear amplitude ratio: `10^(db / 20)`.
///
/// No floor or clipping. Negative infinity maps to zero, positive infinity
/// to infinity, and NaN to NaN. Extreme finite levels can underflow to zero
/// or overflow to infinity. [`GainEnvelope`] requires finite positive ratios.
///
/// ```
/// use chassis_dsp::gain::db_to_amplitude;
/// let attenuated = -0.5 * db_to_amplitude(-20.);
/// assert!((attenuated + 0.05).abs() < 1e-15);
/// ```
#[must_use]
#[inline]
pub fn db_to_amplitude(db: f64) -> f64 {
    10_f64.powf(db / 20.)
}

/// Convert a linear amplitude ratio to decibels: `20 * log10(amplitude)`.
///
/// Pass a magnitude, not signed PCM or a power ratio. Either signed zero
/// gives negative infinity. Negative values and NaN give NaN; positive
/// infinity gives positive infinity. No reference level or floor is applied.
///
/// ```
/// use chassis_dsp::gain::amplitude_to_db;
/// let sample = -0.5_f64;
/// assert!((amplitude_to_db(sample.abs()) + 6.0206).abs() < 1e-5);
/// ```
#[must_use]
#[inline]
pub fn amplitude_to_db(amplitude: f64) -> f64 {
    20.0 * amplitude.log10()
}

/// Measure signed gain reduction from an aligned input and output sample.
///
/// Returns `20 log10(|input| / |output|)`: positive for attenuation, negative
/// for boost. Polarity is ignored. This measures applied gain only when the
/// output sample is the corresponding input multiplied by a gain.
///
/// Silent input or either sample non-finite returns `None`. Silent output
/// from nonzero input gives positive infinity (no measurement floor).
///
/// ```
/// use chassis_dsp::gain::reduction_db;
/// assert!((reduction_db(-0.5_f32, -0.05).unwrap() - 20.).abs() < 1e-12);
/// assert_eq!(reduction_db(0., 0.), None);
/// ```
#[must_use]
pub fn reduction_db(input: impl Into<f64>, output: impl Into<f64>) -> Option<f64> {
    let input = input.into().abs();
    let output = output.into().abs();
    if !input.is_finite() || !output.is_finite() || input == 0.0 {
        return None;
    }
    if output == 0.0 {
        return Some(f64::INFINITY);
    }

    let low = input.min(output);
    let high = input.max(output);
    let delta = high - low;
    let db = if delta <= low {
        // Within a factor of two the subtraction is exact. Preserve even
        // adjacent magnitudes whose separate logarithms round identically.
        (20.0 * core::f64::consts::LOG10_E) * (delta / low).ln_1p()
    } else {
        // The ratio itself need not fit in f64.
        amplitude_to_db(high) - amplitude_to_db(low)
    };
    Some(if input < output { -db } else { db })
}

/// Constant-gain fit to an aligned capture. See [`fit`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GainFit {
    /// Signed linear multiplier from input to output. Negative means inversion.
    pub gain: f64,
    /// RMS of output minus scaled input, in linear output units.
    pub residual_rms: f64,
}

/// Fit one gain through the origin to equal-length, aligned samples.
///
/// Minimizes the sum of squared errors without removing DC. Silent input
/// frames still contribute to the residual. An entirely silent output gives
/// zero gain and zero residual for a nonsilent input.
///
/// Returns `None` for empty or mismatched slices, silent input, non-finite
/// samples, or overflow of the gain or an individual residual. Tiny terms
/// can round to zero. Uses linear work and constant space.
///
/// ```
/// use chassis_dsp::gain::fit;
/// let result = fit(&[1_f32, 0., -1., 0.], &[-0.5, 0.25, 0.5, 0.]).unwrap();
/// assert_eq!(result.gain, -0.5);
/// assert_eq!(result.residual_rms, 0.125);
/// ```
#[must_use]
pub fn fit<I: Copy + Into<f64>, O: Copy + Into<f64>>(input: &[I], output: &[O]) -> Option<GainFit> {
    if input.len() != output.len() {
        return None;
    }
    let pairs = || {
        input
            .iter()
            .zip(output)
            .map(|(&x, &y)| (x.into(), y.into()))
    };
    let mut input_peak = 0_f64;
    let mut output_peak = 0_f64;
    for (x, y) in pairs() {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        if x != 0.0 {
            input_peak = input_peak.max(x.abs());
            // Output at an input zero affects only the residual. Exclude
            // it from scaling so it cannot bury the correlated signal.
            output_peak = output_peak.max(y.abs());
        }
    }
    if input_peak == 0.0 {
        return None;
    }
    let gain = if output_peak == 0.0 {
        0.0
    } else {
        let mut dot = Sum::default();
        let mut energy = Sum::default();
        for (x, y) in pairs() {
            if x != 0.0 {
                let scaled = x / input_peak;
                dot.add(scaled * (y / output_peak));
                energy.add(scaled * scaled);
            }
        }
        restore_ratio(dot.value() / energy.value(), output_peak, input_peak)
    };
    if !gain.is_finite() {
        return None;
    }
    let mut residual = RmsMeter::new();
    for (x, y) in pairs() {
        residual.observe_sample((-gain).mul_add(x, y));
    }
    let residual_rms = residual.rms();
    residual_rms
        .is_finite()
        .then_some(GainFit { gain, residual_rms })
}

// Restore a ratio measured after independently scaling two captures.
// Apply the compensating factor first if the peak ratio itself is out of range.
pub(crate) fn restore_ratio(value: f64, output_peak: f64, input_peak: f64) -> f64 {
    let ratio = output_peak / input_peak;
    if ratio.is_normal() {
        return value * ratio;
    }
    let divided = value / input_peak;
    if divided.is_finite() {
        divided * output_peak
    } else {
        value * output_peak / input_peak
    }
}

/// A gain offset in decibels at an absolute frame in the caller's coordinate system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GainPoint {
    /// Frame where this point's level applies exactly.
    pub frame: u64,
    /// Offset added to the envelope trim, in dB.
    pub db: f64,
}

/// Invalid envelope configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GainError {
    /// Frames must be strictly increasing.
    Order,
    /// Trim or combined gain does not yield a finite positive multiplier.
    Level,
}

impl fmt::Display for GainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Order => "gain point frames must increase strictly",
            Self::Level => "gain must convert to a finite positive multiplier",
        })
    }
}

impl core::error::Error for GainError {}

/// A borrowed, piecewise-linear dB envelope. Returns **linear amplitude**.
///
/// Outside the points the nearest level holds. No points means trim alone.
/// Sequential evaluation is constant work per frame. Arbitrary jumps take at
/// most a binary search; neither construction nor evaluation allocates.
/// Caller-defined point conversions must be deterministic and allocation-free.
///
/// ```
/// use chassis_dsp::gain::{GainEnvelope, GainPoint};
/// let points = [GainPoint { frame: 10, db: -20. }, GainPoint { frame: 20, db: 0. }];
/// let mut gain = GainEnvelope::new(0., &points).unwrap();
/// assert_eq!(gain.at(20), 1.);
/// assert!((gain.at(15) - 10_f64.powf(-0.5)).abs() < 1e-14);
/// ```
#[derive(Clone, Debug)]
pub struct GainEnvelope<'a, P = GainPoint> {
    points: &'a [P],
    trim_db: f64,
    // Index of first point after the current frame. Cache the amplitude
    // before the first point, on flat segments and after the last point.
    next: usize,
    held: f64,
}

impl<'a, P: Copy + Into<GainPoint>> GainEnvelope<'a, P> {
    /// Validate the trim and points once. A caller's native point type can
    /// implement `Into<GainPoint>` to avoid copying the envelope.
    ///
    /// # Errors
    /// Returns [`GainError`] for unordered frames or unrepresentable levels.
    pub fn new(trim_db: f64, points: &'a [P]) -> Result<Self, GainError> {
        let checked = |db| {
            let gain = db_to_amplitude(db);
            if gain.is_finite() && gain > 0. {
                Ok(gain)
            } else {
                Err(GainError::Level)
            }
        };
        let mut held = checked(trim_db)?;
        let mut previous = None;
        for &point in points {
            let point = point.into();
            if previous.is_some_and(|frame| frame >= point.frame) {
                return Err(GainError::Order);
            }
            let gain = checked(trim_db + point.db)?;
            if previous.is_none() {
                held = gain;
            }
            previous = Some(point.frame);
        }
        Ok(Self {
            points,
            trim_db,
            next: 0,
            held,
        })
    }

    /// Evaluate at the original frame position, once per frame for linked channels.
    #[must_use]
    pub fn at(&mut self, frame: u64) -> f64 {
        let points = self.points;
        if points.len() < 2 {
            return self.held;
        }
        let i = self.next;
        let backwards = i > 0 && frame < points[i - 1].into().frame;
        let advance = i < points.len() && frame >= points[i].into().frame;
        if backwards || advance {
            self.next = if advance && (i + 1 == points.len() || frame < points[i + 1].into().frame)
            {
                i + 1
            } else {
                points.partition_point(|&p| p.into().frame <= frame)
            };
            let anchor = points[self.next.saturating_sub(1)].into();
            self.held = db_to_amplitude(self.trim_db + anchor.db);
        }
        let i = self.next;
        if i == 0 || i == points.len() {
            return self.held;
        }
        let a = points[i - 1].into();
        let b = points[i].into();
        // Only exactly equal levels are a hold, even for shallow ramps.
        #[allow(clippy::float_cmp)]
        if a.db == b.db || frame == a.frame {
            return self.held;
        }
        // Subtract before conversion: even near u64::MAX a short ramp keeps
        // its original spacing. Clamp rounding at extreme gain boundaries.
        #[allow(clippy::cast_precision_loss)]
        let db = a.db + (b.db - a.db) * (frame - a.frame) as f64 / (b.frame - a.frame) as f64;
        db_to_amplitude(self.trim_db + db.clamp(a.db.min(b.db), a.db.max(b.db)))
    }
}
