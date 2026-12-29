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
        if sample == 0.0 {
            continue;
        }
        // Reduce in turns before conversion to radians. The fused subtraction
        // retains even a tiny fractional cycle after a long delay.
        #[allow(clippy::cast_precision_loss)]
        let n = n as f64;
        let turns = cycles_per_sample.mul_add(n, -(cycles_per_sample * n).round());
        // Measure from the nearest axis so exact quadrants have no leakage.
        let (sin, cos) = if turns.abs() > 0.375 {
            let (s, c) = (TAU * (turns.signum() * 0.5 - turns)).sin_cos();
            (s, -c)
        } else if turns.abs() > 0.125 {
            let (s, c) = (TAU * (0.25 - turns.abs())).sin_cos();
            (c.copysign(turns), s)
        } else {
            (TAU * turns).sin_cos()
        };
        real.add(sample * cos);
        imaginary.add(-sample * sin);
    }
    let re = real.total + real.correction;
    let im = imaginary.total + imaginary.correction;
    (re.is_finite() && im.is_finite()).then_some((re, im))
}

// Neumaier summation: either the running sum or the new tap can dominate.
#[derive(Default)]
struct Sum {
    total: f64,
    correction: f64,
}

impl Sum {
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
