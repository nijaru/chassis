//! Shared arithmetic for direct Fourier sums.

use core::f64::consts::TAU;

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
#[derive(Default)]
pub(crate) struct Sum {
    total: f64,
    correction: f64,
}

impl Sum {
    pub(crate) fn value(&self) -> f64 {
        self.total + self.correction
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
