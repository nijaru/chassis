//! Periodic test signals for finite measurements.

use core::f64::consts::TAU;

/// A sine completing an integer number of cycles per capture.
///
/// At sample rate `rate`, the frequency is `rate * cycles / frames` Hz.
/// The peak is a linear amplitude, not necessarily attained by a sample.
/// The ideal RMS over a whole capture is `peak / sqrt(2)` at any phase.
///
/// ```
/// use chassis_dsp::{meter::rms, tone::CoherentTone};
/// // 1 kHz at 48 kHz, starting at the positive peak.
/// let tone = CoherentTone::new(480, 10, 0.5, 0.25).unwrap();
/// let mut capture = [0.; 480];
/// tone.fill(0, &mut capture[..127]);
/// tone.fill(127, &mut capture[127..]);
/// assert!((rms(&capture) - 0.5 / 2_f64.sqrt()).abs() < 1e-14);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct CoherentTone {
    frames: u32,
    cycles: u32,
    peak: f64,
    phase: f64,
}

impl CoherentTone {
    /// Set the capture length, cycle count, linear peak and sine phase in turns.
    ///
    /// Returns `None` unless `0 < cycles < frames / 2` (strictly below Nyquist),
    /// the peak is finite and nonnegative, and the phase is finite. Whole turns
    /// are ignored. DC and Nyquist cannot give phase-independent sine RMS.
    #[must_use]
    pub fn new(frames: u32, cycles: u32, peak: f64, phase_turns: f64) -> Option<Self> {
        if cycles == 0
            || 2 * u64::from(cycles) >= u64::from(frames)
            || !peak.is_finite()
            || peak < 0.0
            || !phase_turns.is_finite()
        {
            return None;
        }
        Some(Self {
            frames,
            cycles,
            peak,
            phase: phase_turns - phase_turns.round(),
        })
    }

    /// Overwrite `output` starting at absolute sample `start` without allocation.
    ///
    /// No cursor or accumulated floating-point phase. Output may span any number
    /// of periods, even past `u64::MAX`: only the starting position is absolute.
    pub fn fill(&self, start: u64, output: &mut [f64]) {
        let frames = u64::from(self.frames);
        let step = u64::from(self.cycles);
        // Reduce first: the product of two u32-sized values fits in u64.
        let mut position = (start % frames) * step % frames;
        for sample in output {
            #[allow(
                clippy::cast_precision_loss,
                reason = "position is strictly below frames (u32)"
            )]
            let turns = position as f64 / f64::from(self.frames) + self.phase;
            let turns = turns - turns.round();
            // Fold about the nearest sine zero before converting to radians.
            let angle = if turns.abs() > 0.25 {
                turns.signum() * 0.5 - turns
            } else {
                turns
            };
            *sample = self.peak * (TAU * angle).sin();
            position += step;
            if position >= frames {
                position -= frames;
            }
        }
    }
}
