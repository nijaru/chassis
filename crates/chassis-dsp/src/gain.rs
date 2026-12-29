//! Amplitude conversions and sample-positioned gain without a component or timeline.

use core::fmt;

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
