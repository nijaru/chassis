use crate::fourier::Sum;

/// Signed mean and RMS about that mean in linear sample units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CenteredLevel {
    /// Arithmetic mean over the selected samples, including zeros.
    pub mean: f64,
    /// Population standard deviation: `sqrt(sum((x - mean)²) / count)`.
    pub centered_rms: f64,
}

/// Accumulate a [`CenteredLevel`] over consecutive blocks without storing audio.
///
/// Readings include all accepted samples since construction or reset. The
/// caller chooses the interval and channel. This does not filter the audio.
///
/// ```
/// use chassis_dsp::meter::CenteredMeter;
/// let mut meter = CenteredMeter::new();
/// meter.observe(&[0.75_f32]).unwrap();
/// meter.observe(&[1.25]).unwrap();
/// let level = meter.reading().unwrap();
/// assert_eq!(level.mean, 1.);
/// assert_eq!(level.centered_rms, 0.25);
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct CenteredMeter {
    count: f64,
    scale: f64,
    sum: Sum,
    deviations: Sum,
}

const COUNT_LIMIT: f64 = 9_007_199_254_740_992.; // 2^53

impl CenteredMeter {
    /// Start an empty interval.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Discard the previous interval.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Accept the whole block or return `None` without changing the meter
    /// on non-finite input or more than 2⁵³ cumulative samples. Empty blocks
    /// succeed without changing the reading. One pass, no allocation.
    pub fn observe<S: Copy + Into<f64>>(&mut self, samples: &[S]) -> Option<()> {
        let mut next = *self;
        for &sample in samples {
            let x = sample.into();
            if !x.is_finite() || next.count >= COUNT_LIMIT {
                return None;
            }
            next.push(x);
        }
        *self = next;
        Some(())
    }

    fn push(&mut self, x: f64) {
        // A power of two preserves adjacent input values during normalization.
        // Even the smallest subnormal becomes 2^-52 at the minimum scale.
        let scale = f64::from_bits(x.to_bits() & f64::INFINITY.to_bits()).max(f64::MIN_POSITIVE);
        if scale > self.scale {
            let ratio = self.scale / scale;
            self.sum.scale(ratio);
            self.deviations.scale(ratio * ratio);
            self.scale = scale;
        }
        let value = x / self.scale;
        let n = self.count;
        if n > 0. {
            // Welford increment n/(n+1) * (value - old_mean)^2. Form the
            // numerator before dividing: the mean can lie between two floats.
            let residual = self.sum.product_minus_sum(n, value);
            self.deviations.add(residual * residual / (n * (n + 1.)));
        }
        self.sum.add(value);
        self.count += 1.;
    }

    /// Return the cumulative result, or `None` before the first sample.
    #[must_use]
    pub fn reading(&self) -> Option<CenteredLevel> {
        if self.count == 0. {
            return None;
        }
        // Both statistics are bounded by the largest finite input magnitude
        // in exact arithmetic. Rounding at the top exponent can exceed MAX.
        // Correct division using both parts of the sum. Rounding the sum
        // first can move even the mean of three identical samples by one ulp.
        let estimate = self.sum.value() / self.count;
        let residual = self.sum.product_minus_sum(self.count, estimate);
        let mean = ((estimate - residual / self.count) * self.scale).clamp(-f64::MAX, f64::MAX);
        let centered_rms =
            ((self.deviations.value() / self.count).sqrt() * self.scale).min(f64::MAX);
        Some(CenteredLevel { mean, centered_rms })
    }
}

/// Measure signed DC offset and RMS of deviations over one interval.
///
/// Uses population normalization, not a sample variance estimate. Constant
/// input has zero centered RMS. The mean need not represent a persistent bias.
/// Returns `None` for empty, non-finite or longer than 2⁵³-sample input.
/// One pass, constant space. Uses the same sample order as [`CenteredMeter`].
///
/// ```
/// use chassis_dsp::meter::centered_level;
/// let level = centered_level(&[-3., -1.]).unwrap();
/// assert_eq!(level.mean, -2.);
/// assert_eq!(level.centered_rms, 1.);
/// ```
#[must_use]
pub fn centered_level<S: Copy + Into<f64>>(samples: &[S]) -> Option<CenteredLevel> {
    let mut meter = CenteredMeter::new();
    meter.observe(samples)?;
    meter.reading()
}

#[cfg(test)]
mod tests {
    use super::{COUNT_LIMIT, CenteredMeter};

    #[test]
    fn count_limit_rejects_the_entire_block() {
        let mut meter = CenteredMeter {
            count: COUNT_LIMIT - 1.,
            ..CenteredMeter::new()
        };
        assert_eq!(meter.observe(&[1., 2.]), None);
        meter.observe(&[1.]).unwrap();
        let last = meter.reading();
        assert_eq!(meter.observe(&[0.]), None);
        meter.observe::<f64>(&[]).unwrap();
        assert_eq!(meter.reading(), last);
    }
}
