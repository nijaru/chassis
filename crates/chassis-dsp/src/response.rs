//! Complex frequency response from a measured impulse.

use core::f64::consts::TAU;

/// Measure `(real, imaginary)` at one frequency in cycles per sample.
///
/// Supply the output of a linear time-invariant system initially at rest,
/// driven by a unit impulse at sample zero. Leading silence contributes delay.
/// This evaluates the finite sum `Σ h[n] exp(−i 2π f n)` without windowing,
/// normalization or tail extrapolation. An empty capture gives zero.
///
/// Returns `None` for frequencies outside `0..=0.5`, non-finite input or a
/// non-finite sum. Leave headroom for intermediate sums. Uses constant space
/// and linear work per frequency; intended for offline spot checks.
///
/// ```
/// use chassis_dsp::{eq::PeakingEq, gain::amplitude_to_db, response::from_impulse};
/// let mut eq = PeakingEq::new(48_000., 1_200., 1., 6.)?;
/// let mut capture = [0.; 2048];
/// capture[0] = 1.;
/// eq.process(&mut capture);
/// let (re, im) = from_impulse(&capture, 1_200. / 48_000.).unwrap();
/// assert!((amplitude_to_db(re.hypot(im)) - 6.).abs() < 1e-10);
/// # Ok::<(), chassis_dsp::eq::EqError>(())
/// ```
#[must_use]
pub fn from_impulse<T: Copy + Into<f64>>(
    samples: &[T],
    cycles_per_sample: f64,
) -> Option<(f64, f64)> {
    if !(0.0..=0.5).contains(&cycles_per_sample) {
        return None;
    }
    let mut real = Sum::default();
    let mut imaginary = Sum::default();
    for (n, &sample) in samples.iter().enumerate() {
        let sample = sample.into();
        if sample != 0.0 {
            let (sin, cos) = phase(cycles_per_sample, index(n));
            real.add(sample * cos);
            imaginary.add(-sample * sin);
        }
    }
    let re = real.value();
    let im = imaginary.value();
    (re.is_finite() && im.is_finite()).then_some((re, im))
}

/// Group delay in samples at a frequency in cycles per sample.
///
/// Use the same finite capture as [`from_impulse`]. Leading silence adds delay;
/// the result can be fractional or negative. This computes the negative phase
/// derivative analytically, without unwrapping or sampling nearby frequencies.
/// Two passes, constant space. No window or tail extrapolation.
///
/// Returns `None` for invalid frequencies (outside `0..=0.5`), non-finite
/// samples, silence, or a response magnitude at most `16 * f64::EPSILON`
/// times the sum of absolute taps. Above that numerical floor, readings near
/// a null can still be very sensitive to noise or truncation.
///
/// ```
/// use chassis_dsp::response::group_delay;
/// // One sample of delay followed by a two-tap moving average.
/// let capture = [0.0, 0.5, 0.5];
/// assert_eq!(group_delay(&capture, 0.25), Some(1.5));
/// assert_eq!(group_delay(&capture, 0.5), None); // Nyquist null
/// ```
#[must_use]
pub fn group_delay<T: Copy + Into<f64>>(samples: &[T], cycles_per_sample: f64) -> Option<f64> {
    if !(0.0..=0.5).contains(&cycles_per_sample) {
        return None;
    }
    // A common scale cancels in the ratio. Normalize before weighting by n
    // so even a subnormal or near-maximum impulse can be measured.
    let mut peak = 0.0_f64;
    let mut start = samples.len();
    for (n, &sample) in samples.iter().enumerate() {
        let tap = sample.into();
        if !tap.is_finite() {
            return None;
        }
        if tap != 0.0 {
            start = start.min(n);
            peak = peak.max(tap.abs());
        }
    }
    if peak == 0.0 {
        return None;
    }
    // Factor out the pure delay to keep the moment and phase arguments small.
    let mut real = Sum::default();
    let mut imaginary = Sum::default();
    let mut weighted_real = Sum::default();
    let mut weighted_imaginary = Sum::default();
    let mut norm = Sum::default();
    for (n, &sample) in samples[start..].iter().enumerate() {
        let sample = sample.into();
        if sample == 0.0 {
            continue;
        }
        let tap = sample / peak;
        let n = index(n);
        let (sin, cos) = phase(cycles_per_sample, n);
        let re = tap * cos;
        let im = -tap * sin;
        real.add(re);
        imaginary.add(im);
        weighted_real.add(n * re);
        weighted_imaginary.add(n * im);
        norm.add(tap.abs());
    }
    let (re, im) = (real.value(), imaginary.value());
    if re.hypot(im) <= 16.0 * f64::EPSILON * norm.value() {
        return None;
    }
    // -d arg(H)/dω = Re(Σ n h[n] exp(-iωn) / H).
    let dot = weighted_real
        .value()
        .mul_add(re, weighted_imaginary.value() * im);
    Some(index(start) + dot / re.mul_add(re, im * im))
}

#[allow(clippy::cast_precision_loss)]
fn index(n: usize) -> f64 {
    n as f64
}

fn phase(cycles_per_sample: f64, n: f64) -> (f64, f64) {
    // Reduce in turns before conversion to radians. The fused subtraction
    // retains even a tiny fractional cycle after a long delay.
    let turns = cycles_per_sample.mul_add(n, -(cycles_per_sample * n).round());
    // Measure from the nearest axis so exact quadrants have no leakage.
    if turns.abs() > 0.375 {
        let (s, c) = (TAU * (turns.signum() * 0.5 - turns)).sin_cos();
        (s, -c)
    } else if turns.abs() > 0.125 {
        let (s, c) = (TAU * (0.25 - turns.abs())).sin_cos();
        (c.copysign(turns), s)
    } else {
        (TAU * turns).sin_cos()
    }
}

// Neumaier summation: either the running sum or the new tap can dominate.
#[derive(Default)]
struct Sum {
    total: f64,
    correction: f64,
}

impl Sum {
    fn value(&self) -> f64 {
        self.total + self.correction
    }

    fn add(&mut self, term: f64) {
        let next = self.total + term;
        self.correction += if self.total.abs() >= term.abs() {
            (self.total - next) + term
        } else {
            (term - next) + self.total
        };
        self.total = next;
    }
}
