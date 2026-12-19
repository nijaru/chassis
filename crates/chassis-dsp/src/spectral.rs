//! Offline mono short-time Fourier analysis and overlap-add reconstruction.
//!
//! Enable `spectral`. Use [`Analyzer`] for measurements or [`Transform`] for
//! edits. Feed finite samples in any partition and finish each selection once.
//! The first frame is centered at sample zero; subsequent centers advance by
//! half the FFT length. Frames include both zero-padded edges.
//!
//! ```
//! use chassis_dsp::spectral::{Analyzer, Spectrum, Transform};
//! let input = [1., -0.5, 0.25];
//! let mut analysis = Analyzer::new(64).unwrap();
//! let mut energy = 0.;
//! let mut measure = |s: Spectrum<'_>| energy += s.energies().sum::<f64>();
//! analysis.push(&input, &mut measure);
//! analysis.finish(measure);
//! assert!((energy - 1.3125).abs() < 1e-12);
//!
//! let mut transform = Transform::new(64).unwrap();
//! let mut output = Vec::new();
//! let mut collect = |hop: &[f64]| output.extend_from_slice(hop);
//! transform.push(&input, |_| {}, &mut collect);
//! transform.finish(|_| {}, collect);
//! assert_eq!(output.len(), input.len());
//! ```

use std::{f64::consts::PI, sync::Arc};

pub use rustfft::num_complex::Complex64;
use rustfft::{Fft, FftPlanner};

/// One unscaled real-input Fourier transform, ordered from DC to Nyquist.
/// Bin `k` represents `k * sample_rate / fft_size` Hz.
pub struct Spectrum<'a> {
    bins: &'a [Complex64],
    scale: f64,
}

impl Spectrum<'_> {
    /// Complex coefficients with phase relative to the window start.
    #[must_use]
    pub fn bins(&self) -> &[Complex64] {
        self.bins
    }

    /// One-sided squared-sample energy per bin. Sum across frames and bins
    /// to recover time-domain energy. Divide by the original sample count
    /// (not padded length) for mean square on a nonempty selection.
    pub fn energies(&self) -> impl Iterator<Item = f64> + '_ {
        let last = self.bins.len() - 1;
        let scale = self.scale;
        self.bins.iter().enumerate().map(move |(k, x)| {
            let weight = if k == 0 || k == last { 1.0 } else { 2.0 };
            x.norm_sqr() * (weight * scale)
        })
    }
}

/// Analysis-only plan and history for one mono stream. No inverse FFT is run.
pub struct Analyzer {
    fft: Arc<dyn Fft<f64>>,
    window: Arc<[f64]>,
    input: Vec<f64>,
    bins: Vec<Complex64>,
    scratch: Vec<Complex64>,
    scale: f64,
    pending: usize,
    previous: usize,
}

impl Analyzer {
    /// Allocate a plan for a power-of-two size from 2 through 65,536.
    /// Returns `None` for unsupported sizes.
    #[must_use]
    pub fn new(size: usize) -> Option<Self> {
        if !size.is_power_of_two() || !(2..=65536).contains(&size) {
            return None;
        }
        let n = u32::try_from(size).ok()?;
        let fft = FftPlanner::new().plan_fft_forward(size);
        let window = (0..n)
            .map(|i| (PI * (f64::from(i) + 0.5) / f64::from(n)).sin())
            .collect();
        Some(Self::empty(fft, window, 1.0 / f64::from(n)))
    }

    /// Allocate an independent, empty stream sharing this FFT plan and window.
    /// For example, use one stream per channel. No pending samples are copied.
    #[must_use]
    pub fn new_stream(&self) -> Self {
        Self::empty(self.fft.clone(), self.window.clone(), self.scale)
    }

    fn empty(fft: Arc<dyn Fft<f64>>, window: Arc<[f64]>, scale: f64) -> Self {
        let size = window.len();
        let scratch = vec![Complex64::default(); fft.get_inplace_scratch_len()];
        Self {
            fft,
            scratch,
            scale,
            window,
            input: vec![0.; size],
            bins: vec![Complex64::default(); size],
            pending: 0,
            previous: 0,
        }
    }

    /// Visit each newly completed frame in time order.
    pub fn push(&mut self, input: &[f64], mut visit: impl FnMut(Spectrum<'_>)) {
        self.feed(input, |plan, _| visit(plan.spectrum()));
    }

    /// Visit remaining frames including the trailing overlap, then reset.
    /// An empty stream emits nothing.
    pub fn finish(&mut self, mut visit: impl FnMut(Spectrum<'_>)) {
        self.drain(|plan, _| visit(plan.spectrum()));
    }

    /// Discard pending samples without visiting any more frames.
    pub fn reset(&mut self) {
        self.input.fill(0.);
        self.pending = 0;
        self.previous = 0;
    }

    fn spectrum(&self) -> Spectrum<'_> {
        Spectrum {
            bins: &self.bins[..=self.input.len() / 2],
            scale: self.scale,
        }
    }

    fn feed(&mut self, mut input: &[f64], mut visit: impl FnMut(&mut Analyzer, usize)) {
        let hop = self.input.len() / 2;
        while !input.is_empty() {
            let take = input.len().min(hop - self.pending);
            let start = hop + self.pending;
            self.input[start..start + take].copy_from_slice(&input[..take]);
            self.pending += take;
            input = &input[take..];
            if self.pending == hop {
                self.frame(&mut visit);
            }
        }
    }

    fn drain(&mut self, mut visit: impl FnMut(&mut Analyzer, usize)) {
        if self.pending != 0 {
            self.frame(&mut visit);
        }
        if self.previous != 0 {
            self.frame(&mut visit);
        }
        self.reset();
    }

    fn frame(&mut self, visit: &mut impl FnMut(&mut Analyzer, usize)) {
        let hop = self.input.len() / 2;
        self.input[hop + self.pending..].fill(0.);
        for ((bin, x), w) in self
            .bins
            .iter_mut()
            .zip(&self.input)
            .zip(self.window.iter())
        {
            *bin = Complex64::new(x * w, 0.);
        }
        self.fft
            .process_with_scratch(&mut self.bins, &mut self.scratch);
        // Only the preceding hop is complete after overlap-add. Commit the
        // input cursor before handing control to the caller.
        let completed = self.previous;
        self.previous = self.pending;
        self.pending = 0;
        self.input.copy_within(hop.., 0);
        visit(self, completed);
    }
}

/// Analysis plus synthesis for one mono stream. Each edit sees the same bins
/// as [`Spectrum::bins`]. Imaginary DC and Nyquist edits are discarded.
pub struct Transform {
    analysis: Analyzer,
    synthesis: Synthesis,
}

impl Transform {
    /// Allocate both plans and scratch. Sizes match [`Analyzer::new`].
    #[must_use]
    pub fn new(size: usize) -> Option<Self> {
        let mut analysis = Analyzer::new(size)?;
        let fft = FftPlanner::new().plan_fft_inverse(size);
        analysis.scratch.resize(
            analysis.scratch.len().max(fft.get_inplace_scratch_len()),
            Complex64::default(),
        );
        let synthesis = Synthesis {
            fft,
            overlap: vec![0.; size / 2],
        };
        Some(Self {
            analysis,
            synthesis,
        })
    }

    /// Edit each completed spectrum and output reconstructed hops in order.
    /// The first output hop needs two input hops or end of input.
    pub fn push(
        &mut self,
        input: &[f64],
        edit: impl FnMut(&mut [Complex64]),
        output: impl FnMut(&[f64]),
    ) {
        self.analysis
            .feed(input, self.synthesis.processor(edit, output));
    }

    /// Apply the same edit to remaining frames, output exactly the outstanding
    /// source length and reset. No padded samples are emitted.
    pub fn finish(&mut self, edit: impl FnMut(&mut [Complex64]), output: impl FnMut(&[f64])) {
        self.analysis.drain(self.synthesis.processor(edit, output));
        self.synthesis.overlap.fill(0.);
    }

    /// Discard history and pending output.
    pub fn reset(&mut self) {
        self.analysis.reset();
        self.synthesis.overlap.fill(0.);
    }
}

struct Synthesis {
    fft: Arc<dyn Fft<f64>>,
    overlap: Vec<f64>,
}

impl Synthesis {
    fn processor(
        &mut self,
        mut edit: impl FnMut(&mut [Complex64]),
        mut output: impl FnMut(&[f64]),
    ) -> impl FnMut(&mut Analyzer, usize) {
        move |plan, completed| {
            let hop = self.overlap.len();
            let (bins, negative) = plan.bins.split_at_mut(hop + 1);
            edit(bins);
            bins[0].im = 0.;
            bins[hop].im = 0.;
            for (dst, src) in negative.iter_mut().zip(bins[1..hop].iter().rev()) {
                *dst = src.conj();
            }
            self.fft
                .process_with_scratch(&mut plan.bins, &mut plan.scratch);
            let sample = |i: usize| plan.bins[i].re * plan.window[i] * plan.scale;
            for (i, x) in self.overlap.iter_mut().enumerate() {
                *x += sample(i);
            }
            if completed != 0 {
                output(&self.overlap[..completed]);
            }
            for (i, x) in self.overlap.iter_mut().enumerate() {
                *x = sample(hop + i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_plan_keeps_channel_history_independent() {
        fn complete(stream: &mut Analyzer, samples: &[f64]) -> Vec<Vec<Complex64>> {
            let mut frames = Vec::new();
            let mut collect = |s: Spectrum<'_>| frames.push(s.bins().to_vec());
            stream.push(samples, &mut collect);
            stream.finish(collect);
            frames
        }

        let mut left = Analyzer::new(8).unwrap();
        let mut first = Vec::new();
        left.push(&[1., 2., 3., 4., 5.], |s| first.push(s.bins().to_vec()));
        let mut right = left.new_stream();
        assert!(Arc::ptr_eq(&left.fft, &right.fft));
        assert!(Arc::ptr_eq(&left.window, &right.window));

        let mut reference = Analyzer::new(8).unwrap();
        let short = [-1., 0., 0.5];
        let expected = complete(&mut reference, &short);
        assert_eq!(complete(&mut right, &short), expected);
        right.push(&[9.; 3], |_| panic!("early frame"));
        right.reset();
        first.extend(complete(&mut left, &[6., 7., 8.]));
        assert_eq!(
            first,
            complete(&mut reference, &[1., 2., 3., 4., 5., 6., 7., 8.])
        );
        drop(left);
        assert_eq!(complete(&mut right, &short), expected);
    }
}
