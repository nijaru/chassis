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
//! transform.push(&input, |_, _| {}, &mut collect);
//! transform.finish(|_, _| {}, collect);
//! assert_eq!(output.len(), input.len());
//! ```

use std::{convert::Infallible, f64::consts::PI, ops::Range, sync::Arc};

pub use rustfft::num_complex::Complex64;
use rustfft::{Fft, FftPlanner};

/// Stream-relative signal positions, not callback or wall-clock time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowTiming {
    center: u64,
    hop: usize,
    before: usize,
    after: usize,
}

impl WindowTiming {
    /// Nominal center on the hop grid, possibly beyond the last sample.
    #[must_use]
    pub const fn center(self) -> u64 {
        self.center
    }

    /// Zero-based frame number since the start of this stream, including padding.
    #[must_use]
    pub const fn frame_index(self) -> u64 {
        self.center / self.hop as u64
    }

    /// Half-open logical window including zero padding.
    #[must_use]
    pub fn window(self) -> std::ops::Range<i128> {
        let center = i128::from(self.center);
        let hop = self.hop as i128;
        center - hop..center + hop
    }

    /// Real input used by this window. Its exclusive end is the required
    /// input frontier, not necessarily the time the callback runs.
    #[must_use]
    pub fn input(self) -> std::ops::Range<u64> {
        let start = self.center.saturating_sub(self.hop as u64);
        start..start + (self.before + self.after) as u64
    }

    /// Whether end-of-input is also required to establish right padding.
    #[must_use]
    pub const fn requires_finish(self) -> bool {
        self.after < self.hop
    }
}

/// One unscaled real-input Fourier transform, ordered from DC to Nyquist.
/// Bin `k` represents `k * sample_rate / fft_size` Hz.
pub struct Spectrum<'a> {
    timing: WindowTiming,
    bins: &'a [Complex64],
    scale: f64,
}

impl Spectrum<'_> {
    /// Exact window location and input support, independent of block size.
    #[must_use]
    pub const fn timing(&self) -> WindowTiming {
        self.timing
    }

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

/// Visitor calls for a proposed input block followed by end of stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisitCounts {
    /// Complete windows delivered while accepting the proposed input.
    pub push: usize,
    /// Remaining windows if finalized immediately afterward (zero to two).
    pub finish: usize,
}

/// Analysis of one mono stream. For serial multichannel processing see
/// [`ChannelAnalyzer`]. Neither analyzer runs an inverse FFT.
pub struct Analyzer {
    work: Workspace,
    history: History,
}

impl Analyzer {
    /// Allocate a plan for a power-of-two size from 2 through 65,536.
    /// Returns `None` for unsupported sizes.
    #[must_use]
    pub fn new(size: usize) -> Option<Self> {
        Some(Self {
            work: Workspace::new(Plan::new(size)?),
            history: History::new(size),
        })
    }

    /// Share immutable setup but allocate independent history and workspace
    /// for concurrent processing. No pending samples are copied.
    #[must_use]
    pub fn new_stream(&self) -> Self {
        Self {
            work: Workspace::new(self.work.plan.clone()),
            history: History::new(self.history.input.len()),
        }
    }

    /// Predict visitor calls for `samples` more input samples and then a finish.
    /// Pass zero to check just the current ending. Assumes successful visits.
    /// This uses the current history without consuming input or running an FFT.
    /// Returns `None` if the combined count would overflow `usize` or the
    /// stream's `u64` clock could not advance through the final padded window.
    ///
    /// ```
    /// use chassis_dsp::spectral::{Analyzer, VisitCounts};
    /// let mut analyzer = Analyzer::new(8).unwrap();
    /// analyzer.push(&[1.; 3], |_| unreachable!());
    /// assert_eq!(analyzer.visits(5), Some(VisitCounts { push: 2, finish: 1 }));
    /// // Only one slot is free. Accept a shorter block without losing history.
    /// assert_eq!(analyzer.visits(1).unwrap().push, 1);
    /// analyzer.push(&[1.], |s| assert_eq!(s.timing().center(), 0));
    /// assert_eq!(analyzer.visits(0).unwrap().finish, 1);
    /// ```
    #[must_use]
    pub fn visits(&self, samples: usize) -> Option<VisitCounts> {
        self.history.visits(samples)
    }

    /// Visit each newly completed frame in time order.
    pub fn push(&mut self, input: &[f64], visit: impl FnMut(Spectrum<'_>)) {
        let Ok(()) = self.try_push(input, infallible(visit));
    }

    /// Visit completed frames until the visitor fails or input runs out.
    /// Use [`try_finish`](Self::try_finish) for the padded ending.
    ///
    /// # Errors
    /// Returns the first visitor error without processing more frames. Discards
    /// this stream so the next input starts at zero. Visitor effects are not
    /// rolled back; do not retry the failed block as a continuation.
    ///
    /// ```
    /// use chassis_dsp::spectral::{Analyzer, Spectrum};
    /// let mut analyzer = Analyzer::new(8).unwrap();
    /// let mut centers = [0; 2];
    /// let mut slots = centers.iter_mut();
    /// let mut record = |frame: Spectrum<'_>| {
    ///     *slots.next().ok_or("history full")? = frame.timing().center();
    ///     Ok(())
    /// };
    /// analyzer.try_push(&[1.; 8], &mut record)?;
    /// assert_eq!(analyzer.try_finish(record), Err("history full"));
    /// assert_eq!(centers, [0, 4]);
    /// # Ok::<(), &'static str>(())
    /// ```
    pub fn try_push<E>(
        &mut self,
        input: &[f64],
        visit: impl FnMut(Spectrum<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        self.history.try_push(&mut self.work, input, visit)
    }

    /// Visit remaining frames including the trailing overlap, then reset.
    /// An empty stream emits nothing.
    pub fn finish(&mut self, visit: impl FnMut(Spectrum<'_>)) {
        let Ok(()) = self.try_finish(infallible(visit));
    }

    /// Visit the remaining frames and reset on success or failure.
    ///
    /// # Errors
    /// Returns the first visitor error and skips any remaining frames.
    /// Caller effects are not rolled back.
    pub fn try_finish<E>(
        &mut self,
        visit: impl FnMut(Spectrum<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        self.history.try_finish(&mut self.work, visit)
    }

    /// Discard pending samples without visiting any more frames.
    pub fn reset(&mut self) {
        self.history.reset();
    }
}

/// Analyze channels in turn with one FFT workspace and independent histories.
/// Channels need not advance together. Each visitor borrows the workspace
/// only for the duration of the call.
///
/// ```
/// use chassis_dsp::spectral::ChannelAnalyzer;
/// let mut analyzer = ChannelAnalyzer::new(64, 2).unwrap();
/// for (channel, samples) in [[1., 0.], [0., 0.5]].iter().enumerate() {
///     let mut energy = 0.;
///     let mut add = |s: chassis_dsp::spectral::Spectrum<'_>| energy += s.energies().sum::<f64>();
///     analyzer.push(channel, samples, &mut add);
///     analyzer.finish(channel, add);
///     assert!((energy - [1., 0.25][channel]).abs() < 1e-12);
/// }
/// ```
pub struct ChannelAnalyzer {
    work: Workspace,
    channels: Vec<History>,
}

impl ChannelAnalyzer {
    /// Allocate for a supported [`Analyzer::new`] size and nonzero channel count.
    #[must_use]
    pub fn new(size: usize, channels: usize) -> Option<Self> {
        if channels == 0 {
            return None;
        }
        Some(Self {
            work: Workspace::new(Plan::new(size)?),
            channels: (0..channels).map(|_| History::new(size)).collect(),
        })
    }

    /// Predict visits for one channel as in [`Analyzer::visits`]. No channel advances.
    ///
    /// # Panics
    /// Panics if `channel` is outside the configured range.
    #[must_use]
    pub fn visits(&self, channel: usize, samples: usize) -> Option<VisitCounts> {
        self.channels[channel].visits(samples)
    }

    /// Visit completed frames for one channel.
    ///
    /// # Panics
    /// Panics if `channel` is outside the configured range.
    pub fn push(&mut self, channel: usize, input: &[f64], visit: impl FnMut(Spectrum<'_>)) {
        let Ok(()) = self.try_push(channel, input, infallible(visit));
    }

    /// Like [`Analyzer::try_push`], leaving all other channels untouched.
    ///
    /// # Errors
    /// The first visitor error stops analysis and resets only this channel.
    ///
    /// # Panics
    /// Panics if `channel` is outside the configured range.
    pub fn try_push<E>(
        &mut self,
        channel: usize,
        input: &[f64],
        visit: impl FnMut(Spectrum<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        self.channels[channel].try_push(&mut self.work, input, visit)
    }

    /// Visit the remaining frames and reset only this channel.
    ///
    /// # Panics
    /// Panics if `channel` is outside the configured range.
    pub fn finish(&mut self, channel: usize, visit: impl FnMut(Spectrum<'_>)) {
        let Ok(()) = self.try_finish(channel, infallible(visit));
    }

    /// Like [`Analyzer::try_finish`], resetting only this channel.
    ///
    /// # Errors
    /// Returns the first visitor error and skips any remaining frames.
    ///
    /// # Panics
    /// Panics if `channel` is outside the configured range.
    pub fn try_finish<E>(
        &mut self,
        channel: usize,
        visit: impl FnMut(Spectrum<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        self.channels[channel].try_finish(&mut self.work, visit)
    }

    /// Abandon pending input on one channel.
    ///
    /// # Panics
    /// Panics if `channel` is outside the configured range.
    pub fn reset(&mut self, channel: usize) {
        self.channels[channel].reset();
    }
}

struct Plan {
    fft: Arc<dyn Fft<f64>>,
    window: Vec<f64>,
    scale: f64,
}

impl Plan {
    fn new(size: usize) -> Option<Arc<Self>> {
        if !size.is_power_of_two() || !(2..=65536).contains(&size) {
            return None;
        }
        let n = u32::try_from(size).ok()?;
        let fft = FftPlanner::new().plan_fft_forward(size);
        let window = (0..n)
            .map(|i| (PI * (f64::from(i) + 0.5) / f64::from(n)).sin())
            .collect();
        Some(Arc::new(Self {
            fft,
            window,
            scale: 1.0 / f64::from(n),
        }))
    }
}

struct Workspace {
    plan: Arc<Plan>,
    bins: Vec<Complex64>,
    scratch: Vec<Complex64>,
}

impl Workspace {
    fn new(plan: Arc<Plan>) -> Self {
        Self {
            bins: vec![Complex64::default(); plan.window.len()],
            scratch: vec![Complex64::default(); plan.fft.get_inplace_scratch_len()],
            plan,
        }
    }

    fn spectrum(&self, timing: WindowTiming) -> Spectrum<'_> {
        Spectrum {
            timing,
            bins: &self.bins[..=self.bins.len() / 2],
            scale: self.plan.scale,
        }
    }
}

fn infallible(
    mut visit: impl FnMut(Spectrum<'_>),
) -> impl FnMut(Spectrum<'_>) -> Result<(), Infallible> {
    move |s| {
        visit(s);
        Ok(())
    }
}

struct History {
    center: u64,
    input: Vec<f64>,
    pending: usize,
    previous: usize,
}

impl History {
    fn new(size: usize) -> Self {
        Self {
            center: 0,
            input: vec![0.; size],
            pending: 0,
            previous: 0,
        }
    }

    fn visits(&self, samples: usize) -> Option<VisitCounts> {
        let hop = self.input.len() / 2;
        // Combine only the remainders: pending + samples could overflow even
        // when the visit count fits. At most one extra hop can complete.
        let tail = self.pending + samples % hop;
        let push = samples / hop + tail / hop;
        let finish = if tail.is_multiple_of(hop) {
            usize::from(push != 0 || self.previous != 0)
        } else {
            2 // Partial hop, then its trailing overlap.
        };
        let total = push.checked_add(finish)?;
        self.center
            .checked_add((total as u64).checked_mul(hop as u64)?)?;
        Some(VisitCounts { push, finish })
    }

    fn try_push<E>(
        &mut self,
        work: &mut Workspace,
        input: &[f64],
        mut visit: impl FnMut(Spectrum<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        let result = self.feed(work, input, |w, timing| visit(w.spectrum(timing)));
        if result.is_err() {
            self.reset();
        }
        result
    }

    fn try_finish<E>(
        &mut self,
        work: &mut Workspace,
        mut visit: impl FnMut(Spectrum<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        let result = self.drain(work, |w, timing| visit(w.spectrum(timing)));
        self.reset();
        result
    }

    fn reset(&mut self) {
        self.center = 0;
        self.input.fill(0.);
        self.pending = 0;
        self.previous = 0;
    }

    fn feed<E>(
        &mut self,
        work: &mut Workspace,
        mut input: &[f64],
        mut visit: impl FnMut(&mut Workspace, WindowTiming) -> Result<(), E>,
    ) -> Result<(), E> {
        let hop = self.input.len() / 2;
        while !input.is_empty() {
            let take = input.len().min(hop - self.pending);
            let start = hop + self.pending;
            self.input[start..start + take].copy_from_slice(&input[..take]);
            self.pending += take;
            input = &input[take..];
            if self.pending == hop {
                self.frame(work, &mut visit)?;
            }
        }
        Ok(())
    }

    fn drain<E>(
        &mut self,
        work: &mut Workspace,
        mut visit: impl FnMut(&mut Workspace, WindowTiming) -> Result<(), E>,
    ) -> Result<(), E> {
        if self.pending != 0 {
            self.frame(work, &mut visit)?;
        }
        if self.previous != 0 {
            self.frame(work, &mut visit)?;
        }
        Ok(())
    }

    fn frame<E>(
        &mut self,
        work: &mut Workspace,
        visit: &mut impl FnMut(&mut Workspace, WindowTiming) -> Result<(), E>,
    ) -> Result<(), E> {
        let hop = self.input.len() / 2;
        self.input[hop + self.pending..].fill(0.);
        for ((bin, x), w) in work
            .bins
            .iter_mut()
            .zip(&self.input)
            .zip(work.plan.window.iter())
        {
            *bin = Complex64::new(x * w, 0.);
        }
        work.plan
            .fft
            .process_with_scratch(&mut work.bins, &mut work.scratch);
        // Only the preceding hop is complete after overlap-add. Commit the
        // input cursor before handing control to the caller.
        let timing = WindowTiming {
            center: self.center,
            hop,
            before: self.previous,
            after: self.pending,
        };
        self.center = self
            .center
            .checked_add(hop as u64)
            .expect("spectral frame position overflow");
        self.previous = self.pending;
        self.pending = 0;
        self.input.copy_within(hop.., 0);
        visit(work, timing)
    }
}

/// Source and output coordinates for a frame-local [`Transform::preview`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    /// Absolute sample range to feed to a fresh or reset transform.
    pub input: Range<usize>,
    /// Sample range to keep in the reconstructed output, relative to `input.start`.
    pub crop: Range<usize>,
    /// Add this to [`WindowTiming::frame_index`] to recover the source frame number.
    pub first_frame: u64,
}

/// Rejection before a slice-based transform call consumes input or edits bins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputError {
    /// Not enough room for this call's complete output.
    InsufficientSpace {
        /// Required number of mono samples, not bytes.
        required: usize,
    },
    /// Frame count or stream position would overflow by the end of the stream.
    PositionOverflow,
}

impl std::fmt::Display for OutputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InsufficientSpace { required } => {
                write!(f, "spectral output needs {required} samples")
            }
            Self::PositionOverflow => f.write_str("spectral stream position overflow"),
        }
    }
}

impl std::error::Error for OutputError {}

fn slice_sink(output: &mut [f64], required: usize) -> Result<impl FnMut(&[f64]) + '_, OutputError> {
    let prefix = output
        .get_mut(..required)
        .ok_or(OutputError::InsufficientSpace { required })?;
    let mut written = 0;
    Ok(move |hop: &[f64]| {
        let end = written + hop.len();
        prefix[written..end].copy_from_slice(hop);
        written = end;
    })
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
        analysis.work.scratch.resize(
            analysis
                .work
                .scratch
                .len()
                .max(fft.get_inplace_scratch_len()),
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

    /// Plan a half-open sample selection on this transform's grid without
    /// changing its history. An empty selection needs no input. Otherwise read
    /// at most one extra hop on each side of the intersected output hops.
    ///
    /// Start a clean stream, feed exactly [`Preview::input`], finish it and keep
    /// [`Preview::crop`]. Edits must depend only on each spectrum and its source
    /// coordinates, not on previous edits or the preview's artificial edges.
    /// Stateful edits or upstream filters may require additional replay.
    ///
    /// Returns `None` for reversed or out-of-source ranges, or if finishing the
    /// local stream would overflow the `u64` hop clock.
    ///
    /// ```
    /// use chassis_dsp::spectral::Transform;
    /// let transform = Transform::new(64).unwrap();
    /// let preview = transform.preview(391..478, 1031).unwrap();
    /// assert_eq!(preview.input, 352..512);
    /// assert_eq!(preview.first_frame, 11);
    /// assert_eq!(preview.crop, 39..126);
    /// ```
    #[must_use]
    pub fn preview(&self, selection: Range<usize>, source_len: usize) -> Option<Preview> {
        if selection.start > selection.end || selection.end > source_len {
            return None;
        }
        let hop = self.synthesis.overlap.len();
        let input = if selection.is_empty() {
            selection.clone()
        } else {
            // Output hop k combines frames k and k+1, spanning hops k-1..=k+1.
            let start = (selection.start / hop).saturating_sub(1) * hop;
            let end = selection
                .end
                .div_ceil(hop)
                .saturating_add(1)
                .saturating_mul(hop);
            start..end.min(source_len)
        };
        // Even the final padded frame advances the local clock by one hop.
        let hops = input.len().div_ceil(hop) as u64;
        hops.checked_add(1)?.checked_mul(hop as u64)?;
        Some(Preview {
            first_frame: (input.start / hop) as u64,
            crop: selection.start - input.start..selection.end - input.start,
            input,
        })
    }

    /// Like [`push`](Self::push), writing into the start of `output`. Returns
    /// the number of samples written and leaves the rest untouched. Completing
    /// a pending hop can produce more samples than this call supplies.
    ///
    /// # Errors
    /// Returns [`OutputError`] before any edits, writes or history changes if
    /// output is too short or the stream cannot be finalized within the clock.
    /// Retry the same input with enough space. An edit panic is not a rejection.
    ///
    /// ```
    /// use chassis_dsp::spectral::{OutputError, Transform};
    /// let mut plan = Transform::new(8).unwrap();
    /// let mut output = [0.; 9];
    /// let n = plan.push_into(&[1.; 9], |_, _| {}, &mut output)?;
    /// assert_eq!(n, 4);
    /// assert_eq!(plan.finish_into(|_, _| {}, &mut output[n..8]),
    ///            Err(OutputError::InsufficientSpace { required: 5 }));
    /// assert_eq!(plan.finish_into(|_, _| {}, &mut output[n..])?, 5);
    /// # Ok::<(), OutputError>(())
    /// ```
    pub fn push_into(
        &mut self,
        input: &[f64],
        edit: impl FnMut(WindowTiming, &mut [Complex64]),
        output: &mut [f64],
    ) -> Result<usize, OutputError> {
        let history = &self.analysis.history;
        let visits = history
            .visits(input.len())
            .ok_or(OutputError::PositionOverflow)?;
        // The first window completes only the preceding hop, if one exists.
        let required = match visits.push {
            0 => 0,
            frames => history.previous + (frames - 1) * self.synthesis.overlap.len(),
        };
        self.push(input, edit, slice_sink(output, required)?);
        Ok(required)
    }

    /// Like [`finish`](Self::finish), writing all outstanding samples into the
    /// start of `output`. Returns the written length and resets on success.
    ///
    /// # Errors
    /// As with [`push_into`](Self::push_into), rejection leaves output and
    /// history untouched and invokes no edits. Retry with sufficient space.
    pub fn finish_into(
        &mut self,
        edit: impl FnMut(WindowTiming, &mut [Complex64]),
        output: &mut [f64],
    ) -> Result<usize, OutputError> {
        let history = &self.analysis.history;
        history.visits(0).ok_or(OutputError::PositionOverflow)?;
        let required = history.previous + history.pending;
        self.finish(edit, slice_sink(output, required)?);
        Ok(required)
    }

    /// Edit each completed spectrum and output reconstructed hops in order.
    /// The first output hop needs two input hops or end of input.
    pub fn push(
        &mut self,
        input: &[f64],
        edit: impl FnMut(WindowTiming, &mut [Complex64]),
        mut output: impl FnMut(&[f64]),
    ) {
        let Ok(()) = self.try_push::<Infallible>(input, edit, |hop| {
            output(hop);
            Ok(())
        });
    }

    /// Like [`push`](Self::push), but the output sink can stop synthesis.
    /// Use [`try_finish`](Self::try_finish) to deliver the final overlap.
    ///
    /// # Errors
    /// Returns the first sink error without invoking further edits or outputs.
    /// Discards the stream, including pending overlap, so the next input starts
    /// at sample zero. Edits and writes (even part of the failed hop) are not
    /// rolled back. Do not retry this block as a continuation.
    ///
    /// ```
    /// use chassis_dsp::spectral::Transform;
    /// let mut transform = Transform::new(8).unwrap();
    /// let mut storage = [0.; 8];
    /// let mut remaining = &mut storage[..];
    /// let mut store = |hop: &[f64]| {
    ///     let dst = remaining.split_off_mut(..hop.len()).ok_or("output full")?;
    ///     dst.copy_from_slice(hop);
    ///     Ok(())
    /// };
    /// transform.try_push(&[1.; 9], |_, _| {}, &mut store)?;
    /// assert_eq!(transform.try_finish(|_, _| {}, store), Err("output full"));
    /// assert!(remaining.is_empty()); // The first eight samples were written.
    /// # Ok::<(), &'static str>(())
    /// ```
    pub fn try_push<E>(
        &mut self,
        input: &[f64],
        edit: impl FnMut(WindowTiming, &mut [Complex64]),
        output: impl FnMut(&[f64]) -> Result<(), E>,
    ) -> Result<(), E> {
        let result = self.analysis.history.feed(
            &mut self.analysis.work,
            input,
            self.synthesis.processor(edit, output),
        );
        if result.is_err() {
            self.reset();
        }
        result
    }

    /// Apply the same edit to remaining frames, output exactly the outstanding
    /// source length and reset. No padded samples are emitted.
    pub fn finish(
        &mut self,
        edit: impl FnMut(WindowTiming, &mut [Complex64]),
        mut output: impl FnMut(&[f64]),
    ) {
        let Ok(()) = self.try_finish::<Infallible>(edit, |hop| {
            output(hop);
            Ok(())
        });
    }

    /// Like [`finish`](Self::finish), but the output sink can stop synthesis.
    /// Resets the stream on both success and error.
    ///
    /// # Errors
    /// Returns the first sink error and discards any remaining frames without
    /// further callbacks. As with [`try_push`](Self::try_push), caller-side
    /// effects are not rolled back.
    pub fn try_finish<E>(
        &mut self,
        edit: impl FnMut(WindowTiming, &mut [Complex64]),
        output: impl FnMut(&[f64]) -> Result<(), E>,
    ) -> Result<(), E> {
        let result = self.analysis.history.drain(
            &mut self.analysis.work,
            self.synthesis.processor(edit, output),
        );
        self.reset();
        result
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
    fn processor<E>(
        &mut self,
        mut edit: impl FnMut(WindowTiming, &mut [Complex64]),
        mut output: impl FnMut(&[f64]) -> Result<(), E>,
    ) -> impl FnMut(&mut Workspace, WindowTiming) -> Result<(), E> {
        move |work, timing| {
            let completed = timing.before;
            let hop = self.overlap.len();
            let (bins, negative) = work.bins.split_at_mut(hop + 1);
            edit(timing, bins);
            bins[0].im = 0.;
            bins[hop].im = 0.;
            for (dst, src) in negative.iter_mut().zip(bins[1..hop].iter().rev()) {
                *dst = src.conj();
            }
            self.fft
                .process_with_scratch(&mut work.bins, &mut work.scratch);
            let sample = |i: usize| work.bins[i].re * work.plan.window[i] * work.plan.scale;
            for (i, x) in self.overlap.iter_mut().enumerate() {
                *x += sample(i);
            }
            if completed != 0 {
                output(&self.overlap[..completed])?;
            }
            for (i, x) in self.overlap.iter_mut().enumerate() {
                *x = sample(hop + i);
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_calls_reserve_clock_space_for_the_last_padded_window() {
        let mut plan = Transform::new(2).unwrap();
        plan.push(&[1.], |_, _| {}, |_| panic!("early output"));
        plan.analysis.history.center = u64::MAX - 1;
        let mut output = [-1.];
        assert_eq!(
            plan.push_into(&[2.], |_, _| panic!("edit"), &mut output),
            Err(OutputError::PositionOverflow)
        );
        assert_eq!(plan.analysis.history.center, u64::MAX - 1);
        plan.analysis.history.center = u64::MAX;
        assert_eq!(
            plan.finish_into(|_, _| panic!("edit"), &mut output),
            Err(OutputError::PositionOverflow)
        );
        assert_eq!(output[0].to_bits(), (-1_f64).to_bits());
        plan.analysis.history.center = u64::MAX - 1;
        assert_eq!(plan.finish_into(|_, _| {}, &mut output), Ok(1));
        assert!((output[0] - 1.).abs() < 1e-12);
    }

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
        assert!(Arc::ptr_eq(&left.work.plan, &right.work.plan));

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
