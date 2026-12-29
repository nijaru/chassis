//! Sequential buffer rendering without a device, transport clock or project model.
//!
//! The driver owns frame bookkeeping, not samples. For each block, process the
//! indicated input (silence during drain), copy the retained frames to the
//! indicated output range, then return the completed processor tail snapshot.
//! Supply the same history and source mapping when comparing a preview to a crop.

use core::{
    num::NonZeroU32,
    ops::{Range, RangeInclusive},
};

use std::borrow::Cow;

use crate::{
    automation::{ParameterEvent, ParameterEventValue, interpolate},
    parameters::ParameterIndex,
    runtime::{LatencySamples, TailLength},
};

/// One forward pass. Positions count frames per channel, never interleaved samples.
#[derive(Debug, Clone)]
pub struct RenderPlan {
    /// Absolute source range. An empty range performs no processing or drain.
    pub source: Range<usize>,
    /// Accepted processing ceiling, independent of the preferred partition.
    pub max_frames: NonZeroU32,
    /// Activation latency, already included in a correct processor tail.
    pub latency: LatencySamples,
    /// Discard initial latency from presentation, not from the input schedule.
    pub trim_latency: bool,
    /// Maximum silent frames to process after input. Infinite tails are refused.
    pub tail_limit: usize,
}

/// Block-local view of a render. Output positions are relative to this pass.
#[derive(Debug)]
pub struct RenderBlock {
    /// Absolute input frames. Empty at a drain or an explicit zero-frame call.
    pub input: Range<usize>,
    /// Number of frames to process, including silence during drain.
    pub frames: u32,
    /// Skip this many processed frames before writing to `output`.
    pub skip: usize,
    /// Valid destination frames, excluding discarded latency and padding.
    pub output: Range<usize>,
}

/// Ordered absolute plain sets for one float parameter. Preparation checks time
/// order only; the caller resolves the parameter and admits its values separately.
#[derive(Debug)]
pub struct FloatSteps<'a>(Cow<'a, [(usize, f64)]>);

/// Failure preparing or projecting [`FloatSteps`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepError {
    /// Index of the first point earlier than its predecessor.
    OutOfOrder(usize),
    /// The input range exceeds the runtime's `u32` frame count.
    BlockTooLong,
    /// Scratch is too short for all points, including coincident sets.
    InsufficientSpace {
        /// Number of events required for this range.
        required: usize,
    },
}

impl core::fmt::Display for StepError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::OutOfOrder(i) => write!(f, "step {i} precedes the previous step"),
            Self::BlockTooLong => f.write_str("step window exceeds u32 frames"),
            Self::InsufficientSpace { required } => {
                write!(f, "step window needs {required} events")
            }
        }
    }
}

impl std::error::Error for StepError {}

impl<'a> FloatSteps<'a> {
    /// No edits.
    pub const EMPTY: Self = Self(Cow::Borrowed(&[]));

    /// Borrow a slice or take ownership of a prepared vector without copying it.
    /// Keep owned storage alive through processing and release it off audio.
    ///
    /// # Errors
    /// Returns [`StepError::OutOfOrder`] for decreasing frame positions.
    pub fn new(points: impl Into<Cow<'a, [(usize, f64)]>>) -> Result<Self, StepError> {
        let points = points.into();
        if let Some(i) = points.windows(2).position(|w| w[0].0 > w[1].0) {
            return Err(StepError::OutOfOrder(i + 1));
        }
        Ok(Self(points))
    }

    /// Maximum scratch length needed by [`project`](Self::project) for any
    /// input range of at most `max_frames` frames. Counts every set, including
    /// ties, for this parameter only. Other streams need their own budget.
    ///
    /// Zero frames or no points require no slots. A point at `usize::MAX`
    /// cannot belong to any representable half-open input range.
    /// Call at setup: linear time in the number of points, constant extra space.
    ///
    /// ```
    /// use chassis_runtime::render::FloatSteps;
    /// let steps = FloatSteps::new(&[(7, 0.), (8, 1.), (8, 0.5), (10, 0.)])?;
    /// assert_eq!(steps.max_events(1), 2);
    /// assert_eq!(steps.max_events(2), 3); // 7..9 spans a block boundary at 8.
    /// # Ok::<(), chassis_runtime::render::StepError>(())
    /// ```
    #[must_use]
    pub fn max_events(&self, max_frames: u32) -> usize {
        if max_frames == 0 {
            return 0;
        }
        let width = usize::try_from(max_frames).unwrap_or(usize::MAX);
        let mut first = 0;
        let mut maximum = 0;
        for (last, &(at, _)) in self.0.iter().enumerate() {
            if at == usize::MAX {
                break;
            }
            // Both points fit iff their distance is less than the width.
            // Subtraction avoids overflowing a window end near usize::MAX.
            while at - self.0[first].0 >= width {
                first += 1;
            }
            maximum = maximum.max(last + 1 - first);
        }
        maximum
    }

    /// Last set strictly before `frame`, excluding any offset-zero edits there.
    #[must_use]
    pub fn before(&self, frame: usize) -> Option<f64> {
        let end = self.0.partition_point(|&(at, _)| at < frame);
        self.0[..end].last().map(|&(_, value)| value)
    }

    /// Project half-open absolute input (such as [`RenderBlock::input`]) into
    /// the written prefix of `scratch`. Empty input, including drain, emits nothing.
    /// Two binary searches select the window; only emitted points are visited
    /// afterward. Equal-time sets retain source order. No points are consumed.
    ///
    /// # Errors
    /// An oversized block or insufficient scratch leaves all storage unchanged.
    /// Narrow the block or supply more space and project again before processing.
    pub fn project<'s>(
        &self,
        input: Range<usize>,
        parameter: ParameterIndex,
        scratch: &'s mut [ParameterEvent],
    ) -> Result<&'s [ParameterEvent], StepError> {
        if input.is_empty() {
            return Ok(&[]);
        }
        u32::try_from(input.len()).map_err(|_| StepError::BlockTooLong)?;
        let start = self.0.partition_point(|&(at, _)| at < input.start);
        let end = self.0.partition_point(|&(at, _)| at < input.end);
        let points = &self.0[start..end];
        let events = scratch
            .get_mut(..points.len())
            .ok_or(StepError::InsufficientSpace {
                required: points.len(),
            })?;
        for (event, &(at, value)) in events.iter_mut().zip(points) {
            // Both searches constrain this difference to 0..input.len(), checked above.
            #[allow(clippy::cast_possible_truncation)]
            let offset = (at - input.start) as u32;
            *event = ParameterEvent::set(offset, parameter, ParameterEventValue::Float(value));
        }
        Ok(events)
    }
}

/// Interpolation domain of a source segment.
#[derive(Debug, Clone, Copy)]
pub enum Ramp {
    /// Evaluate and interpolate in plain parameter units.
    Plain(ParameterIndex),
    /// Interpolate coordinates before mapping to plain units.
    Normalized(ParameterIndex),
}

/// A straight line between two authored source frames. Construct with [`Ramp::linear`].
/// Copies retain the original endpoints, not the last projected block.
#[derive(Debug, Clone, Copy)]
pub struct LinearRamp {
    ramp: Ramp,
    start: (usize, f64),
    end: (usize, f64),
}

impl LinearRamp {
    /// Evaluate in the authored domain, or return `None` outside the inclusive segment.
    /// No implicit hold before or after the ramp.
    #[must_use]
    pub fn value_at(&self, frame: usize) -> Option<f64> {
        self.range().contains(&frame).then(|| self.evaluate(frame))
    }

    /// Project onto the input of a render block, excluding any drain or padding.
    #[must_use]
    pub fn in_block(&self, block: &RenderBlock) -> ProjectedRamp {
        block.ramp(self.range(), self.ramp, |frame| self.evaluate(frame))
    }

    /// Project onto independently scheduled input. The first offset corresponds
    /// to `source_start`; see [`Ramp::project`] for clipping and event ordering.
    #[must_use]
    pub fn project(&self, source_start: usize, offsets: Range<u32>) -> ProjectedRamp {
        self.ramp
            .project(source_start, offsets, self.range(), |frame| {
                self.evaluate(frame)
            })
    }

    fn range(&self) -> RangeInclusive<usize> {
        self.start.0..=self.end.0
    }

    // Only called for covered frames. Subtract in integer space before conversion;
    // use the nearer endpoint so the last interior step need not round to 1.0.
    #[allow(
        clippy::cast_precision_loss,
        reason = "long frame distances can round in f64"
    )]
    fn evaluate(&self, frame: usize) -> f64 {
        let (first, a) = self.start;
        let (last, b) = self.end;
        if frame == first {
            return a;
        }
        if frame == last {
            return b;
        }
        let span = (last - first) as f64;
        let left = frame - first;
        let right = last - frame;
        if left <= right {
            interpolate(a, b, left as f64 / span)
        } else {
            interpolate(b, a, right as f64 / span)
        }
    }
}

/// Inline events from [`Ramp::project`] or [`RenderBlock::ramp`]. Borrow the
/// remaining events for admission or iterate by value to merge streams.
#[derive(Debug, Clone)]
pub struct ProjectedRamp(RampEvents);

#[derive(Debug, Clone)]
enum RampEvents {
    Empty,
    One(ParameterEvent),
    Pair([ParameterEvent; 2]),
}

impl ProjectedRamp {
    /// The unconsumed events in offset order, without evaluating the source again.
    ///
    /// ```
    /// use chassis_runtime::{automation::ParameterEvents, parameters::ParameterIndex, render::Ramp};
    /// let ramp = Ramp::Plain(ParameterIndex::new(0));
    /// let points = ramp.project(10, 0..4, 10..=13, |_| 0.5);
    /// let events = ParameterEvents::new(points.as_slice(), 4, 2).unwrap();
    /// assert_eq!(points.len(), 2);
    /// ```
    #[must_use]
    pub fn as_slice(&self) -> &[ParameterEvent] {
        match &self.0 {
            RampEvents::Empty => &[],
            RampEvents::One(event) => core::slice::from_ref(event),
            RampEvents::Pair(events) => events,
        }
    }
}

impl Iterator for ProjectedRamp {
    type Item = ParameterEvent;

    fn next(&mut self) -> Option<Self::Item> {
        match self.0 {
            RampEvents::Empty => None,
            RampEvents::One(event) => {
                self.0 = RampEvents::Empty;
                Some(event)
            }
            RampEvents::Pair([anchor, end]) => {
                self.0 = RampEvents::One(end);
                Some(anchor)
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.as_slice().len();
        (len, Some(len))
    }
}

impl ExactSizeIterator for ProjectedRamp {}
impl core::iter::FusedIterator for ProjectedRamp {}

impl RenderBlock {
    /// Translate a point (including a note) exactly once across adjacent blocks.
    #[must_use]
    pub fn offset(&self, position: usize) -> Option<u32> {
        if !self.input.contains(&position) {
            return None;
        }
        u32::try_from(position - self.input.start).ok()
    }

    /// Clip an inclusive linear segment to this input block. Evaluate the original
    /// source at the clipped endpoints, never the previous block's rounded result.
    /// A single covered frame needs only a set. Both points count against capacity.
    pub fn ramp(
        &self,
        segment: RangeInclusive<usize>,
        ramp: Ramp,
        value: impl FnMut(usize) -> f64,
    ) -> ProjectedRamp {
        let count = u32::try_from(self.input.len())
            .unwrap_or(u32::MAX)
            .min(self.frames);
        ramp.project(self.input.start, 0..count, segment, value)
    }
}

impl Ramp {
    /// Author a linear segment from two `(absolute_frame, value)` points.
    ///
    /// Frames must strictly increase. Use a set for an instantaneous edit.
    /// Values must be finite, and normalized coordinates must be in `0..=1`.
    /// Parameter-specific bounds and mapping remain part of runtime admission.
    ///
    /// ```
    /// use chassis_runtime::{parameters::ParameterIndex, render::Ramp};
    /// let mix = ParameterIndex::new(0);
    /// let rise = Ramp::Plain(mix).linear((100, 0.), (164, 1.)).unwrap();
    /// assert_eq!(rise.value_at(132), Some(0.5));
    /// let points = rise.project(132, 3..10);
    /// assert_eq!(points.as_slice().len(), 2);
    /// ```
    #[must_use]
    pub fn linear(self, start: (usize, f64), end: (usize, f64)) -> Option<LinearRamp> {
        let valid = |value: f64| match self {
            Self::Plain(_) => value.is_finite(),
            Self::Normalized(_) => (0.0..=1.0).contains(&value),
        };
        (start.0 < end.0 && valid(start.1) && valid(end.1)).then_some(LinearRamp {
            ramp: self,
            start,
            end,
        })
    }

    /// Project an inclusive source segment onto a contiguous part of a process block.
    /// `source_start` is the source frame at `offsets.start`; offsets are half-open
    /// and must fit the caller's block. Prefix and suffix padding get no events.
    ///
    /// Evaluate at most twice in the original interpolation domain. Emit a set at
    /// the first covered frame, then a linear endpoint only if another frame is
    /// covered. Empty ranges and unrepresentable source positions contribute nothing.
    /// Reserve capacity for both events and merge in offset order before admission.
    pub fn project(
        self,
        source_start: usize,
        offsets: Range<u32>,
        segment: RangeInclusive<usize>,
        mut value: impl FnMut(usize) -> f64,
    ) -> ProjectedRamp {
        if offsets.is_empty() || segment.is_empty() {
            return ProjectedRamp(RampEvents::Empty);
        }
        let first = source_start.max(*segment.start());
        let last = source_start
            .saturating_add(offsets.len() - 1)
            .min(*segment.end());
        if first > last {
            return ProjectedRamp(RampEvents::Empty);
        }
        // Both positions are within offsets.len() frames of source_start.
        #[allow(clippy::cast_possible_truncation)]
        let offset = |position: usize| offsets.start + (position - source_start) as u32;
        let at = offset(first);
        let anchor = match self {
            Self::Plain(index) => {
                ParameterEvent::set(at, index, ParameterEventValue::Float(value(first)))
            }
            Self::Normalized(index) => ParameterEvent::normalized_set(at, index, value(first)),
        };
        if first == last {
            return ProjectedRamp(RampEvents::One(anchor));
        }
        let at = offset(last);
        let end = match self {
            Self::Plain(index) => ParameterEvent::linear(at, index, value(last)),
            Self::Normalized(index) => ParameterEvent::normalized_linear(at, index, value(last)),
        };
        ProjectedRamp(RampEvents::Pair([anchor, end]))
    }
}

/// Reason processing stopped. Only `Complete` promises the full finite drain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderStatus {
    /// All input and the declared finite tail were processed.
    Complete,
    /// Caller cancelled at a block boundary.
    Cancelled,
    /// The caller's drain limit or representable output range was exhausted.
    Cutoff,
    /// No finite drain bound was available.
    InfiniteTail,
    /// A larger bound appeared during drain; the original budget is no longer reliable.
    TailChanged,
}

/// Committed progress at a block boundary. Counts exclude any unprocessed input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "check the render status before treating the output as complete"]
pub struct RenderReport {
    /// Completion or explicit early stop.
    pub status: RenderStatus,
    /// Number of consumed source frames, excluding silence.
    pub consumed: usize,
    /// Silent frames processed after input.
    pub drained: usize,
    /// Valid output frames after any latency trim.
    pub written: usize,
}

impl RenderPlan {
    /// Drive ordinary processing calls. `partitions` requests successive block
    /// sizes while work remains, including explicit zero calls. Extra entries
    /// after completion are ignored. Sizes are capped to the active limit
    /// and remaining input or drain. After the list ends, use the active limit.
    /// Cancellation is checked before each call. Keep controls and resources
    /// fixed during drain; a constant tail snapshot does not renew its budget.
    /// Check [`RenderReport::status`] even on `Ok`: cancellation and incomplete
    /// drains retain the valid output prefix rather than returning a DSP error.
    ///
    /// # Errors
    /// Propagates the first processing or output error without retry or rollback.
    pub fn run<E>(
        &self,
        partitions: &[u32],
        mut cancelled: impl FnMut() -> bool,
        mut process: impl FnMut(&RenderBlock) -> Result<TailLength, E>,
    ) -> Result<RenderReport, E> {
        let mut report = RenderReport {
            status: RenderStatus::Complete,
            consumed: 0,
            drained: 0,
            written: 0,
        };
        let mut requests = partitions.iter().copied();
        let mut trim = if self.trim_latency {
            self.latency.get() as usize
        } else {
            0
        };
        let mut tail = TailLength::ZERO;
        for draining in [false, true] {
            let bound = if draining {
                let TailLength::FiniteSamples(samples) = tail else {
                    report.status = RenderStatus::InfiniteTail;
                    break;
                };
                samples
            } else {
                0
            };
            let mut remaining = if draining {
                usize::try_from(bound)
                    .unwrap_or(usize::MAX)
                    .min(self.tail_limit)
                    .min(usize::MAX - report.written)
            } else {
                self.source.len()
            };
            while remaining != 0 {
                if cancelled() {
                    report.status = RenderStatus::Cancelled;
                    return Ok(report);
                }
                let max = self.max_frames.get();
                let frames = requests
                    .next()
                    .unwrap_or(max)
                    .min(max)
                    .min(u32::try_from(remaining).unwrap_or(u32::MAX));
                let count = frames as usize;
                let skip = trim.min(count);
                let start = self.source.start + report.consumed;
                let input_count = if draining { 0 } else { count };
                let block = RenderBlock {
                    input: start..start + input_count,
                    frames,
                    skip,
                    output: report.written..report.written + (count - skip),
                };
                tail = process(&block)?;
                trim -= skip;
                remaining -= count;
                report.written = block.output.end;
                report.consumed += input_count;
                if draining {
                    report.drained += count;
                    match tail {
                        TailLength::Infinite => report.status = RenderStatus::InfiniteTail,
                        TailLength::FiniteSamples(n) if n > bound => {
                            report.status = RenderStatus::TailChanged;
                        }
                        TailLength::FiniteSamples(_) => continue,
                    }
                    return Ok(report);
                }
            }
            if draining && u64::try_from(report.drained) != Ok(bound) {
                report.status = RenderStatus::Cutoff;
            }
        }
        Ok(report)
    }
}
