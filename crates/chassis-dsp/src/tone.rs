//! Coherent sine generation and harmonic measurements.

use crate::{
    fourier::{Sum, sin_cos},
    meter::{RmsMeter, sample_peak},
};
use core::f64::consts::TAU;

/// Measure one component of a rectangular capture as `(real, imaginary)`.
///
/// Bin `k` spans `k` cycles in the supplied samples. Use `re.hypot(im)` for
/// linear peak amplitude and `im.atan2(re)` for cosine phase in radians at
/// sample zero. Phase is undefined at a null. This is the negative-exponent
/// DFT scaled by `2/N`, except DC and even-length Nyquist use `1/N` and
/// return a signed real coefficient. The last bin of an odd length is ordinary.
///
/// No window or noise threshold. Silence gives zero. A bin includes any
/// leakage, aliases or noise at that frequency. Returns `None` for empty
/// input, more than `u32::MAX` frames, `k > N/2`, non-finite input or peak
/// overflow. Tiny components can round to zero. Two passes, constant space.
///
/// ```
/// use chassis_dsp::tone::{CoherentTone, bin};
/// let mut samples = [0.; 480];
/// CoherentTone::new(480, 10, 0.5, 0.).unwrap().fill(0, &mut samples);
/// let (re, im) = bin(&samples, 10).unwrap();
/// assert!(re.abs() < 1e-14);
/// assert!((im + 0.5).abs() < 1e-14); // sine lags cosine by a quarter turn
/// ```
#[must_use]
pub fn bin<T: Copy + Into<f64>>(samples: &[T], k: u32) -> Option<(f64, f64)> {
    let frames = u32::try_from(samples.len()).ok()?;
    if frames == 0 || k > frames / 2 {
        return None;
    }
    let scale = sample_peak(samples);
    if !scale.is_finite() {
        return None;
    }
    if scale == 0.0 {
        return Some((0.0, 0.0));
    }
    let normalized = samples.iter().map(|&sample| sample.into() / scale);
    let (cos, sin) = project(normalized, frames, k);
    let n = f64::from(frames);
    if k == 0 || 2 * k == frames {
        return Some((cos / n * scale, 0.0));
    }
    let re = 2.0 * cos / n * scale;
    let im = -2.0 * sin / n * scale;
    re.hypot(im).is_finite().then_some((re, im))
}

/// Selected-bin measurement of a coherent capture. See [`harmonics`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Harmonics {
    /// Linear peak amplitude of the fundamental, not the peak of the waveform.
    pub fundamental_peak: f64,
    /// Root-sum-square of harmonic amplitudes divided by `fundamental_peak`.
    /// A ratio of 0.01 means 1% THD.
    pub thd: f64,
}

/// Measure a complete rectangular capture containing `cycles` fundamental cycles.
///
/// Includes orders 2 through `highest` in THD, not DC or other bins. This is
/// not THD+N. Leakage, aliasing and noise *in* selected bins count as signal.
/// Use steady-state samples without a taper. No allocation or FFT; one pass to
/// find the scale and one per order, including the fundamental.
///
/// Returns `None` for more than `u32::MAX` frames, zero cycles, `highest < 2`,
/// a requested bin at or above Nyquist, non-finite samples, or a fundamental
/// peak that cannot be represented as a positive finite f64. Also rejects a
/// fundamental DFT magnitude at or below `16 * f64::EPSILON * Σ |sample|`.
/// This numerical guard is not a noise threshold.
///
/// ```
/// use chassis_dsp::tone::{CoherentTone, harmonics};
/// let mut capture = [0.; 480];
/// CoherentTone::new(480, 10, 1., 0.).unwrap().fill(0, &mut capture);
/// for x in &mut capture {
///     *x += 0.02 * *x * *x; // DC and a second harmonic at 1% each
/// }
/// let result = harmonics(&capture, 10, 5).unwrap();
/// assert!((result.fundamental_peak - 1.).abs() < 1e-14);
/// assert!((result.thd - 0.01).abs() < 1e-14);
/// ```
#[must_use]
pub fn harmonics<T: Copy + Into<f64>>(
    samples: &[T],
    cycles: u32,
    highest: u32,
) -> Option<Harmonics> {
    let frames = u32::try_from(samples.len()).ok()?;
    let last = cycles.checked_mul(highest)?;
    if highest < 2 || 2 * u64::from(last) >= u64::from(frames) {
        return None;
    }
    let fit = fundamental(samples, frames, cycles, |_| {})?;
    let mut distortion = 0.0_f64;
    for order in 2..=highest {
        let normalized = samples.iter().map(|&sample| sample.into() / fit.scale);
        let (cos, sin) = project(normalized, frames, order * cycles);
        distortion = distortion.hypot(cos.hypot(sin));
    }
    Some(Harmonics {
        fundamental_peak: fit.peak,
        thd: distortion / fit.magnitude,
    })
}

/// Full-band THD+N as residual RMS divided by fundamental RMS.
///
/// Supply a complete, unwindowed capture with `cycles` fundamental cycles.
/// Removes the mean and fitted sine (both quadratures), then measures the
/// remaining samples directly. Includes harmonics, unrelated tones, noise,
/// transients and Nyquist energy. No weighting or band limiting. Energy in
/// the fitted bin is indistinguishable from the fundamental.
///
/// Returns `None` for zero cycles, a fundamental at or above Nyquist or the
/// same capture and fundamental failures as [`harmonics`]. No second harmonic
/// need fit. Three linear passes, constant space, no allocation or FFT.
///
/// ```
/// use chassis_dsp::tone::{CoherentTone, thd_plus_noise};
/// let mut capture = [0.; 480];
/// CoherentTone::new(480, 10, 1., 0.).unwrap().fill(0, &mut capture);
/// let mut spur = [0.; 480];
/// CoherentTone::new(480, 13, 0.01, 0.).unwrap().fill(0, &mut spur);
/// for (x, y) in capture.iter_mut().zip(spur) {
///     *x += y;
/// }
/// assert!((thd_plus_noise(&capture, 10).unwrap() - 0.01).abs() < 1e-14);
/// ```
#[must_use]
pub fn thd_plus_noise<T: Copy + Into<f64>>(samples: &[T], cycles: u32) -> Option<f64> {
    let frames = u32::try_from(samples.len()).ok()?;
    let mut dc = Sum::default();
    let fit = fundamental(samples, frames, cycles, |x| dc.add(x))?;
    let mean = dc.value() / f64::from(frames);
    let factor = 2.0 / f64::from(frames);
    let cosine = fit.cos * factor;
    let sine = fit.sin * factor;
    let mut residual = RmsMeter::new();
    for (n, &sample) in (0_u32..).zip(samples) {
        let (sin, cos) = basis(n, frames, cycles);
        let centered = sample.into() / fit.scale - mean;
        let error = (-sine).mul_add(sin, (-cosine).mul_add(cos, centered));
        residual.observe_sample(error);
    }
    Some(residual.rms() * core::f64::consts::SQRT_2 / (fit.magnitude * factor))
}

// Raw projections use peak-normalized samples. Only the reported peak is
// in input units; keep the scaling through subtraction to avoid overflow.
struct Fundamental {
    scale: f64,
    cos: f64,
    sin: f64,
    magnitude: f64,
    peak: f64,
}

fn fundamental<T: Copy + Into<f64>>(
    samples: &[T],
    frames: u32,
    cycles: u32,
    mut observe: impl FnMut(f64),
) -> Option<Fundamental> {
    if cycles == 0 || 2 * u64::from(cycles) >= u64::from(frames) {
        return None;
    }
    let scale = sample_peak(samples);
    if !scale.is_finite() || scale == 0.0 {
        return None;
    }

    let mut norm = Sum::default();
    let normalized = samples.iter().map(|&sample| {
        let x = sample.into() / scale;
        norm.add(x.abs());
        observe(x);
        x
    });
    let (cos, sin) = project(normalized, frames, cycles);
    let magnitude = cos.hypot(sin);
    let peak = (2.0 * magnitude / f64::from(frames)) * scale;
    if magnitude <= 16.0 * f64::EPSILON * norm.value() || !peak.is_finite() || peak == 0.0 {
        return None;
    }
    Some(Fundamental {
        scale,
        cos,
        sin,
        magnitude,
        peak,
    })
}

// Real sine and cosine coefficients, with positive sine for reconstruction.
fn project(samples: impl Iterator<Item = f64>, frames: u32, bin: u32) -> (f64, f64) {
    let mut cosine = Sum::default();
    let mut sine = Sum::default();
    for (n, value) in (0_u32..).zip(samples) {
        let (sin, cos) = basis(n, frames, bin);
        cosine.add(value * cos);
        sine.add(value * sin);
    }
    (cosine.value(), sine.value())
}

fn basis(n: u32, frames: u32, bin: u32) -> (f64, f64) {
    // Reduce in integers before division: rounding bin/N first can
    // leak a strong fundamental into weak bins on long captures.
    let residue = u64::from(n) * u64::from(bin) % u64::from(frames);
    #[allow(clippy::cast_precision_loss, reason = "residue is below frames (u32)")]
    let turns = residue as f64 / f64::from(frames);
    sin_cos(turns - turns.round())
}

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
