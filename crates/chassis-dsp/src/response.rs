//! Correlation, alignment, step and frequency response from caller-owned captures.

use core::ops::RangeInclusive;

use crate::{
    fourier::{Sum, phase},
    meter::sample_peak,
};

/// Strongest full-overlap match from [`locate_probe`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProbeMatch {
    /// Zero-based index of the first matching frame in the supplied capture.
    pub offset: usize,
    /// Signed normalized dot product in `[-1, 1]`. Negative indicates inversion.
    pub correlation: f64,
    /// Largest absolute correlation at another offset, including ties.
    /// `None` if no other full window has nonzero energy.
    pub runner_up_magnitude: Option<f64>,
}

/// Locate a known probe in a recording at whole-frame resolution.
///
/// Search all full windows of `capture`, or pass a subslice to bound the search.
/// Choose the largest absolute normalized dot product without removing DC.
/// Exact ties favor the earliest offset. Check both the strength and the gap
/// to the runner-up: repeated patterns can give equally strong matches.
///
/// Returns `None` for an empty or silent probe, a shorter recording, any
/// non-finite sample or no nonzero correlation. Silent windows are skipped.
/// Uses constant space and O(probe length × number of offsets) work offline.
///
/// ```
/// use chassis_dsp::{gain::reduction_db, response::locate_probe};
/// let probe = [1_f32, -1., 1., 1.];
/// let recorded = [0., 0., -0.5, 0.5, -0.5, -0.5, 0.];
/// let hit = locate_probe(&probe, &recorded).unwrap();
/// assert_eq!(hit.offset, 2);
/// assert!(hit.correlation < -0.99);
/// let db = reduction_db(probe[0], recorded[hit.offset]).unwrap();
/// assert!((db - 6.0206).abs() < 1e-5);
/// ```
#[must_use]
pub fn locate_probe<P: Copy + Into<f64>, C: Copy + Into<f64>>(
    probe: &[P],
    capture: &[C],
) -> Option<ProbeMatch> {
    if probe.is_empty() || probe.len() > capture.len() {
        return None;
    }
    let peak = sample_peak(probe);
    if !peak.is_finite() || peak == 0.0 {
        return None;
    }
    let mut energy = Sum::default();
    for &sample in probe {
        let x = sample.into() / peak;
        energy.add(x * x);
    }
    let mut best: Option<ProbeMatch> = None;
    for (offset, window) in capture.windows(probe.len()).enumerate() {
        // Scale each window separately so a loud transient elsewhere cannot
        // erase a quiet match. Divide directly even for subnormal peaks.
        let scale = sample_peak(window);
        if !scale.is_finite() {
            return None;
        }
        if scale == 0.0 {
            continue;
        }
        let mut dot = Sum::default();
        let mut power = Sum::default();
        for (&p, &sample) in probe.iter().zip(window) {
            let y = sample.into() / scale;
            dot.add((p.into() / peak) * y);
            power.add(y * y);
        }
        let correlation = (dot.value() / (energy.value() * power.value()).sqrt()).clamp(-1.0, 1.0);
        match &mut best {
            Some(hit) if hit.correlation.abs() >= correlation.abs() => {
                hit.runner_up_magnitude = Some(
                    hit.runner_up_magnitude
                        .unwrap_or(0.0)
                        .max(correlation.abs()),
                );
            }
            _ => {
                best = Some(ProbeMatch {
                    offset,
                    correlation,
                    runner_up_magnitude: best.map(|hit| hit.correlation.abs()),
                });
            }
        }
    }
    best.filter(|hit| hit.correlation != 0.0)
}

/// Streaming signed correlation between aligned sample streams.
///
/// Accumulates the normalized dot product `sum(x y) / sqrt(sum(x^2) sum(y^2))`
/// without removing the mean. Each stream is scaled by its own running peak,
/// so finite samples across the full `f64` range do not overflow or underflow
/// merely from squaring. Partial blocks in order give the same reading as one
/// block over the concatenated pairs.
///
/// A rejected block (unequal lengths, a non-finite sample, or more than 2^53
/// cumulative pairs) leaves the state unchanged; correct and retry it. The
/// caller supplies corresponding slices and handles alignment and windowing.
///
/// ```
/// use chassis_dsp::response::CorrelationMeter;
/// let mut meter = CorrelationMeter::new();
/// meter.observe(&[1., 2.], &[2., 4.]).unwrap();
/// assert_eq!(meter.correlation(), Some(1.0));
/// assert_eq!(meter.observe(&[1.], &[f64::NAN]), None);
/// assert_eq!(meter.correlation(), Some(1.0));
/// meter.reset();
/// assert_eq!(meter.correlation(), None);
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct CorrelationMeter {
    scale_x: f64,
    scale_y: f64,
    dot: Sum,
    energy_x: Sum,
    energy_y: Sum,
    count: usize,
}

impl CorrelationMeter {
    /// Start an empty correlation.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            scale_x: 0.0,
            scale_y: 0.0,
            dot: Sum::new(),
            energy_x: Sum::new(),
            energy_y: Sum::new(),
            count: 0,
        }
    }

    /// Discard all accumulated pairs.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Include one aligned block. Empty pairs are a no-op.
    ///
    /// Returns `None` without changing any state on unequal lengths, a
    /// non-finite sample, or a cumulative count above `usize::MAX` or 2^53.
    pub fn observe<A: Copy + Into<f64>, B: Copy + Into<f64>>(
        &mut self,
        x: &[A],
        y: &[B],
    ) -> Option<()> {
        if x.len() != y.len() {
            return None;
        }
        let count = self.count.checked_add(x.len())?;
        if count as u64 > 1 << 53 {
            return None;
        }
        let mut next = *self;
        for (&a, &b) in x.iter().zip(y) {
            let x = a.into();
            let y = b.into();
            if !x.is_finite() || !y.is_finite() {
                return None;
            }
            if x != 0.0 {
                next.raise_scale(true, x.abs());
            }
            if y != 0.0 {
                next.raise_scale(false, y.abs());
            }
            let xn = if next.scale_x == 0.0 {
                0.0
            } else {
                x / next.scale_x
            };
            let yn = if next.scale_y == 0.0 {
                0.0
            } else {
                y / next.scale_y
            };
            next.dot.add(xn * yn);
            next.energy_x.add(xn * xn);
            next.energy_y.add(yn * yn);
        }
        next.count = count;
        *self = next;
        Some(())
    }

    fn raise_scale(&mut self, is_x: bool, magnitude: f64) {
        let scale = if is_x {
            &mut self.scale_x
        } else {
            &mut self.scale_y
        };
        if *scale == 0.0 {
            *scale = magnitude;
            return;
        }
        if magnitude > *scale {
            let ratio = *scale / magnitude;
            // A dot term carries one power of each stream's ratio;
            // each energy carries two powers of its own.
            self.dot.scale(ratio);
            if is_x {
                self.energy_x.scale(ratio * ratio);
            } else {
                self.energy_y.scale(ratio * ratio);
            }
            *scale = magnitude;
        }
    }

    /// Current signed correlation in `[-1, 1]`, or `None` when undefined.
    ///
    /// Returns `Some(0.0)` for orthogonal nonsilent streams. Returns `None`
    /// for no pairs or a silent stream, where no direction is defined.
    #[must_use]
    pub fn correlation(&self) -> Option<f64> {
        if self.count == 0 || self.scale_x == 0.0 || self.scale_y == 0.0 {
            return None;
        }
        let denominator = (self.energy_x.value() * self.energy_y.value()).sqrt();
        let value = self.dot.value() / denominator;
        value.is_finite().then_some(value.clamp(-1.0, 1.0))
    }
}

/// Signed zero-lag correlation of aligned slices.
///
/// Equivalent to feeding both slices once to a fresh [`CorrelationMeter`].
/// Returns `None` for unequal lengths, non-finite samples, no pairs or a
/// silent stream. Orthogonal nonsilent streams give `Some(0.0)`. Uses one
/// pass and constant storage.
///
/// ```
/// use chassis_dsp::response::correlation;
/// assert_eq!(correlation(&[1., 2.], &[2., 4.]), Some(1.0));
/// assert_eq!(correlation(&[1., 0.], &[0., 1.]), Some(0.0));
/// assert_eq!(correlation(&[0., 0.], &[1., 2.]), None);
/// ```
#[must_use]
pub fn correlation<X: Copy + Into<f64>, Y: Copy + Into<f64>>(x: &[X], y: &[Y]) -> Option<f64> {
    let mut meter = CorrelationMeter::new();
    meter.observe(x, y)?;
    meter.correlation()
}

/// Strongest overlap found by [`estimate_lag`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LagMatch {
    /// Signed sample offset. Positive means the second stream is late.
    pub lag: isize,
    /// Number of sample pairs used for the winning score.
    pub overlap: usize,
    /// Signed normalized dot product in `[-1, 1]`, including zero.
    pub correlation: f64,
    /// Largest absolute score at any other eligible lag, including ties.
    /// `None` means only one lag had a defined score.
    pub runner_up_magnitude: Option<f64>,
}

/// Search an inclusive range of whole-sample lags between two captures.
///
/// At lag k, compare `x[i]` with `y[i + k]` wherever both exist. Score the
/// entire overlap with [`correlation`], skipping silent or too-short overlaps.
/// Largest absolute score wins; exact ties favor the smallest signed lag.
/// Choose a meaningful `min_overlap`: a single nonzero pair always scores ±1.
/// Unlike [`locate_probe`], neither stream needs to fit inside the other.
///
/// Returns `None` for zero minimum, any non-finite input (even outside the
/// overlaps), an overlap exceeding the meter limit, or no eligible score.
/// Uses constant space and work linear in both input lengths plus the sum
/// of the overlap lengths. Intended for offline searches over small ranges.
///
/// ```
/// use chassis_dsp::response::estimate_lag;
/// let x = [1., -1., 2., 0.];
/// let y = [0., -0.5, 0.5, -1.];
/// let hit = estimate_lag(&x, &y, -2..=2, 3).unwrap();
/// assert_eq!((hit.lag, hit.overlap), (1, 3));
/// assert!(hit.correlation < -0.99);
/// ```
#[must_use]
pub fn estimate_lag<X: Copy + Into<f64>, Y: Copy + Into<f64>>(
    x: &[X],
    y: &[Y],
    lags: RangeInclusive<isize>,
    min_overlap: usize,
) -> Option<LagMatch> {
    if min_overlap == 0 || lags.is_empty() {
        return None;
    }
    // Clip before iterating: even the entire signed range costs no more
    // than the feasible lags, and we never need to negate isize::MIN.
    let limit =
        |len: usize| Some(isize::try_from(len.checked_sub(min_overlap)?).unwrap_or(isize::MAX));
    let first = (*lags.start()).max(-limit(x.len())?);
    let last = (*lags.end()).min(limit(y.len())?);
    if first > last
        || !x.iter().all(|&v| v.into().is_finite())
        || !y.iter().all(|&v| v.into().is_finite())
    {
        return None;
    }
    let mut best: Option<LagMatch> = None;
    for lag in first..=last {
        let a = &x[lag.min(0).unsigned_abs()..];
        let b = &y[lag.max(0).unsigned_abs()..];
        let overlap = a.len().min(b.len());
        let mut meter = CorrelationMeter::new();
        meter.observe(&a[..overlap], &b[..overlap])?;
        let Some(score) = meter.correlation() else {
            continue;
        };
        if let Some(hit) = &mut best
            && hit.correlation.abs() >= score.abs()
        {
            hit.runner_up_magnitude = Some(hit.runner_up_magnitude.unwrap_or(0.).max(score.abs()));
        } else {
            best = Some(LagMatch {
                lag,
                overlap,
                correlation: score,
                runner_up_magnitude: best.map(|hit| hit.correlation.abs()),
            });
        }
    }
    best
}

/// Outcome of a valid step measurement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepCrossing {
    /// Elapsed frames, counting the first post-step reading as frame one.
    Reached(usize),
    /// No reading reached the requested fraction during this capture.
    NotReached,
}

/// Find the first observed crossing of a fraction of a step in dB.
///
/// Supply the value immediately before the step and the expected target,
/// not necessarily the last reading. Record one value after each frame.
/// Equality and overshoot count in the direction of the step, even if the
/// trajectory later reverses. No interpolation or envelope fit is performed.
///
/// Returns `None` for equal endpoints, fractions outside `(0, 1]`, or any
/// non-finite value, including after a crossing. An empty capture gives
/// [`StepCrossing::NotReached`]. Uses one pass and constant space.
///
/// ```
/// use chassis_dsp::response::{step_crossing, StepCrossing};
/// // Reduction falls from 10 dB toward 2 dB. Halfway is 6 dB.
/// let release = [9., 7., 5.5, 6.5];
/// assert_eq!(step_crossing(&release, 10., 2., 0.5), Some(StepCrossing::Reached(3)));
/// ```
#[must_use]
pub fn step_crossing<T: Copy + Into<f64>>(
    readings_db: &[T],
    initial_db: f64,
    target_db: f64,
    fraction: f64,
) -> Option<StepCrossing> {
    let span = target_db - initial_db;
    if !initial_db.is_finite() || !target_db.is_finite() || span == 0.0 {
        return None;
    }
    if !(fraction > 0.0 && fraction <= 1.0) {
        return None;
    }

    // Interpolate from the nearer endpoint. Opposite extremes can overflow
    // the difference, but their weighted terms have opposite signs.
    let level = if !span.is_finite() {
        fraction.mul_add(target_db, (1.0 - fraction) * initial_db)
    } else if fraction <= 0.5 {
        fraction.mul_add(span, initial_db)
    } else {
        (fraction - 1.0).mul_add(span, target_db)
    };
    let mut result = StepCrossing::NotReached;
    for (index, &reading) in readings_db.iter().enumerate() {
        let value = reading.into();
        if !value.is_finite() {
            return None;
        }
        // Even if the level rounds to the initial value, require progress.
        let reached = if span > 0.0 {
            value > initial_db && value >= level
        } else {
            value < initial_db && value <= level
        };
        if reached && result == StepCrossing::NotReached {
            result = StepCrossing::Reached(index + 1);
        }
    }
    Some(result)
}

/// Outcome of a valid settling measurement on a finite capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settling {
    /// First frame of the final qualifying run, counting from one.
    FromFrame(usize),
    /// Too few consecutive readings in the band at the end of the capture.
    NotObserved,
}

/// Find when a dB trajectory entered the target band and stayed there
/// through the end of the capture for at least `min_frames` readings.
///
/// As in [`step_crossing`], record one reading after each frame. A reading
/// qualifies if its absolute difference from the target is at most
/// `tolerance_db`. An excursion discards the entire preceding run. The
/// result says nothing about frames beyond the capture.
///
/// Returns `None` for zero `min_frames`, negative tolerance or any non-finite
/// input. An empty capture gives [`Settling::NotObserved`]. Uses one pass
/// and constant space.
///
/// ```
/// use chassis_dsp::response::{settling, Settling};
/// let readings = [4., 5., 5.25, 6., 5.5, 5.];
/// assert_eq!(settling(&readings, 5., 0.5, 2), Some(Settling::FromFrame(5)));
/// assert_eq!(settling(&readings, 5., 0.5, 3), Some(Settling::NotObserved));
/// ```
#[must_use]
pub fn settling<T: Copy + Into<f64>>(
    readings_db: &[T],
    target_db: f64,
    tolerance_db: f64,
    min_frames: usize,
) -> Option<Settling> {
    if !target_db.is_finite() || !tolerance_db.is_finite() || tolerance_db < 0.0 || min_frames == 0
    {
        return None;
    }
    let mut start = 0;
    for (index, &reading) in readings_db.iter().enumerate() {
        let value = reading.into();
        if !value.is_finite() {
            return None;
        }
        if (value - target_db).abs() > tolerance_db {
            start = index + 1;
        }
    }
    Some(if readings_db.len() - start >= min_frames {
        Settling::FromFrame(start + 1)
    } else {
        Settling::NotObserved
    })
}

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
