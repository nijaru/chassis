//! Shared arithmetic for direct Fourier sums.

use core::f64::consts::TAU;

pub(crate) fn phase(cycles_per_sample: f64, n: f64) -> (f64, f64) {
    // Reduce in turns before conversion to radians. The fused subtraction
    // retains even a tiny fractional cycle after a long delay.
    let turns = cycles_per_sample.mul_add(n, -(cycles_per_sample * n).round());
    sin_cos(turns)
}

/// Sine and cosine of a phase reduced to ±half a turn.
pub(crate) fn sin_cos(turns: f64) -> (f64, f64) {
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
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Sum {
    total: f64,
    correction: f64,
}

impl Sum {
    pub(crate) const fn new() -> Self {
        Self {
            total: 0.0,
            correction: 0.0,
        }
    }

    pub(crate) fn value(&self) -> f64 {
        self.total + self.correction
    }

    // Subtract both parts before rounding away a small deviation from the sum.
    pub(crate) fn product_minus_sum(&self, a: f64, b: f64) -> f64 {
        a.mul_add(b, -self.total) - self.correction
    }

    pub(crate) fn scale(&mut self, factor: f64) {
        self.total *= factor;
        self.correction *= factor;
    }

    pub(crate) fn add(&mut self, term: f64) {
        let next = self.total + term;
        self.correction += if self.total.abs() >= term.abs() {
            (self.total - next) + term
        } else {
            (term - next) + self.total
        };
        self.total = next;
    }
}
