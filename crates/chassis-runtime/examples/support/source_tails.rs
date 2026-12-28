//! Export a latency-trimmed stereo mix as interleaved little-endian f64 PCM.

#[cfg(test)]
#[path = "export_checks.rs"]
mod checks;

use super::stereo::{Delay, DelayProcessor, context};
use chassis_dsp::{
    dynamics::Compressor,
    meter::{PeakMeter, RmsMeter, TruePeakMeter},
};
use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::{ParameterEvent, ParameterEventValue},
    composition::StereoCompensation,
    parameters::{ParameterIndex, ParameterValue},
    process::{ProcessConfig, ProcessMode},
    render::{RenderBlock, RenderPlan, RenderReport, RenderStatus},
    runtime::{BoundComponent, InstanceRuntime, TailLength},
};
use std::{
    io::{self, Read, Seek, SeekFrom, Write},
    num::NonZeroU32,
    ops::Range,
};

pub(super) const MAX: usize = 8;

pub(super) fn activate(delay: Delay) -> InstanceRuntime<DelayProcessor> {
    let effect = BoundComponent::new(delay).unwrap();
    let mut instance = effect.instantiate();
    // The export admits at most one effective gain step per input frame.
    let frames = NonZeroU32::new(u32::try_from(MAX).unwrap()).unwrap();
    let config = ProcessConfig::new(48_000.0, None, frames, frames.get()).unwrap();
    instance
        .activate(&effect, config, DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    instance
}

// Prepare once, outside rendering. Only the final plain set at a frame can
// affect this gain. Never discard a malformed edit by coalescing it first.
pub(super) struct GainSteps(Vec<(usize, f64)>);

impl GainSteps {
    pub(super) fn prepare(steps: &[(usize, f64)]) -> Result<Self, Failure> {
        let mut ordered = Vec::with_capacity(steps.len());
        for &(frame, value) in steps {
            if !(0.0..=1.0).contains(&value) {
                return Err(Failure::InvalidGain);
            }
            if let Some((previous, held)) = ordered.last_mut() {
                if frame < *previous {
                    return Err(Failure::InvalidGain);
                }
                if frame == *previous {
                    *held = value;
                    continue;
                }
            }
            ordered.push((frame, value));
        }
        Ok(Self(ordered))
    }

    fn resume(
        &self,
        instance: &mut InstanceRuntime<DelayProcessor>,
        origin: usize,
    ) -> GainCursor<'_> {
        let split = self.0.partition_point(|&(frame, _)| frame < origin);
        let (past, pending) = self.0.split_at(split);
        if let Some(&(_, gain)) = past.last() {
            instance
                .parameters_mut()
                .set("gain", ParameterValue::Float(gain))
                .unwrap();
        }
        let index = instance.schema().parameter_index("gain").unwrap();
        GainCursor {
            index,
            pending,
            events: [ParameterEvent::set(0, index, ParameterEventValue::Float(1.0)); MAX],
        }
    }
}

struct GainCursor<'a> {
    index: ParameterIndex,
    pending: &'a [(usize, f64)],
    events: [ParameterEvent; MAX],
}

impl GainCursor<'_> {
    fn events(&mut self, block: &RenderBlock) -> &[ParameterEvent] {
        // Half-open absolute input excludes zero calls and the entire drain.
        let mut count = 0;
        while let Some(&(frame, value)) = self.pending.first() {
            let Some(offset) = block.offset(frame) else {
                break;
            };
            self.events[count] =
                ParameterEvent::set(offset, self.index, ParameterEventValue::Float(value));
            count += 1;
            self.pending = &self.pending[1..];
        }
        &self.events[..count]
    }
}

pub(super) struct Clip {
    pub(super) gain: GainSteps,
    start: usize,
    frames: usize,
    latency: usize,
    echo_after: usize,
}

pub(super) const A_AUDIO: [[f64; 2]; 5] = [[2., 0.], [0., 0.], [0., 0.], [0., 1.], [4., 1.]];
pub(super) const B_AUDIO: [[f64; 2]; 7] = [
    [8., 0.],
    [0., -1.],
    [0., -1.],
    [0., 0.5],
    [0., 0.5],
    [16., 0.],
    [32., 0.],
];
pub(super) const A: Clip = Clip {
    gain: GainSteps(Vec::new()),
    start: 1,
    frames: A_AUDIO.len(),
    latency: 1,
    echo_after: 7,
};
pub(super) const B: Clip = Clip {
    gain: GainSteps(Vec::new()),
    start: 3,
    frames: B_AUDIO.len(),
    latency: 3,
    echo_after: 2,
};

impl Clip {
    fn effect(&self) -> Delay {
        Delay {
            echo_after: self.echo_after,
            ..Delay::pure(self.latency)
        }
    }

    fn end(&self) -> usize {
        self.start + self.frames
    }

    fn position(&self, reader: &mut impl Seek, origin: usize) -> io::Result<()> {
        let frame = origin.saturating_sub(self.start).min(self.frames);
        let offset = u64::try_from(frame)
            .ok()
            .and_then(|n| n.checked_mul(16))
            .ok_or(io::ErrorKind::InvalidInput)?;
        reader.seek(SeekFrom::Start(offset))?;
        Ok(())
    }

    // Each reader starts at the first required clip frame. Only overlap consumes PCM.
    fn input(&self, reader: &mut dyn Read, frames: Range<usize>) -> io::Result<[[f64; MAX]; 2]> {
        let mut audio = [[0.; MAX]; 2];
        let start = self.start.max(frames.start);
        let end = self.end().min(frames.end);
        if start < end {
            let mut pcm = [[[0u8; 8]; 2]; MAX];
            let active = &mut pcm[..end - start];
            reader.read_exact(active.as_flattened_mut().as_flattened_mut())?;
            for (i, frame) in active.iter().enumerate() {
                let dst = start - frames.start + i;
                [audio[0][dst], audio[1][dst]] = frame.map(f64::from_le_bytes);
            }
        }
        Ok(audio)
    }
}

fn finite(tail: TailLength) -> usize {
    let TailLength::FiniteSamples(n) = tail else {
        panic!("fixed echo fixture")
    };
    usize::try_from(n).unwrap()
}

#[derive(Debug, PartialEq)]
pub(super) struct Reading {
    pub(super) peak: f64,
    pub(super) rms: f64,
    pub(super) true_peak: f64,
}

#[derive(Default)]
struct Channel {
    peak: PeakMeter,
    rms: RmsMeter,
    true_peak: TruePeakMeter,
}

impl Channel {
    fn observe(&mut self, sample: f64) {
        self.peak.observe_sample(sample);
        self.rms.observe_sample(sample);
        self.true_peak.observe_sample(sample);
    }

    fn finish(mut self) -> Reading {
        Reading {
            peak: self.peak.peak(),
            rms: self.rms.rms(),
            true_peak: self.true_peak.finish_and_reset(),
        }
    }
}

#[derive(Debug)]
pub(super) enum Failure {
    InvalidGain,
    InvalidCheckpoint,
    InvalidSelection,
    Incomplete(RenderReport),
    Input(io::Error),
    Output(io::Error),
    Flush(io::Error),
    Processing,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Incomplete(report) => write!(f, "render stopped: {report:?}"),
            Self::Input(error) => write!(f, "reading PCM: {error}"),
            Self::Output(error) => write!(f, "writing PCM: {error}"),
            Self::Flush(error) => write!(f, "flushing PCM: {error}"),
            other => write!(f, "{other:?}"),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Scope {
    Project { tail_limit: usize },
    Selection,
}

// For these fixed taps, presentation ends at the last placed echo.
// Validate before seeking or activating either path.
fn validate_selection(
    first: &Clip,
    second: &Clip,
    selection: &Range<usize>,
) -> Result<(), Failure> {
    let end = (first.end() + first.echo_after).max(second.end() + second.echo_after);
    if selection.start > selection.end || selection.end > end {
        return Err(Failure::InvalidSelection);
    }
    Ok(())
}

impl Scope {
    fn budget(self, selection: &Range<usize>, input_end: usize, trim: usize) -> (usize, usize) {
        match self {
            Self::Project { tail_limit } => (input_end, tail_limit),
            Self::Selection => {
                let stop = if selection.is_empty() {
                    0
                } else {
                    selection.end + trim
                };
                (stop.min(input_end), stop.saturating_sub(input_end))
            }
        }
    }

    fn complete(
        self,
        report: RenderReport,
        plan: &RenderPlan,
        frames: usize,
        requested: usize,
    ) -> Result<Completion, Failure> {
        Ok(match self {
            Scope::Project { .. } if report.status == RenderStatus::Complete => {
                Completion::Project(report)
            }
            Scope::Selection
                if matches!(report.status, RenderStatus::Complete | RenderStatus::Cutoff)
                    && report.consumed == plan.source.len()
                    && report.drained == plan.tail_limit
                    && frames == requested =>
            {
                Completion::Selection {
                    consumed: report.consumed,
                    drained: report.drained,
                }
            }
            _ => return Err(Failure::Incomplete(report)),
        })
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Completion {
    Project(RenderReport),
    Selection { consumed: usize, drained: usize },
}

#[derive(Debug)]
pub(super) struct Summary {
    pub(super) checkpoint: Option<Checkpoint>,
    pub(super) completion: Completion,
    pub(super) frames: usize,
    pub(super) channels: [Reading; 2],
}

#[derive(Clone, Debug)]
pub(super) struct Checkpoint {
    pub(super) next: usize,
    pub(super) state: Compressor,
}

// Only path A has an optional insert, upstream of its gain and delay.
pub(super) enum Replay {
    Echoes(usize),
    Compressed(Checkpoint),
    Capture { initial: Compressor, next: usize },
}

impl Replay {
    fn origin(&self) -> usize {
        match self {
            Self::Echoes(origin) => *origin,
            Self::Compressed(point) => point.next,
            Self::Capture { .. } => 0,
        }
    }

    fn insert(self, scope: Scope, end: usize) -> Result<Option<Insert>, Failure> {
        let (live, request) = match self {
            Self::Echoes(_) => return Ok(None),
            Self::Compressed(point) => (point, None),
            Self::Capture { initial, next } => {
                if !matches!(scope, Scope::Project { .. }) || next > end {
                    return Err(Failure::InvalidCheckpoint);
                }
                (
                    Checkpoint {
                        next: 0,
                        state: initial,
                    },
                    Some(next),
                )
            }
        };
        Ok(Some(Insert {
            live,
            request,
            candidate: None,
        }))
    }
}

struct Insert {
    live: Checkpoint,
    request: Option<usize>,
    candidate: Option<Checkpoint>,
}

impl Insert {
    fn process(&mut self, [left, right]: &mut [[f64; MAX]; 2], input: &Range<usize>) {
        assert_eq!(self.live.next, input.start);
        // Split only the detector loop, not the downstream processing block.
        // Taking the request once handles empty calls and the input end.
        let mut from = 0;
        if let Some(next) = self.request.take_if(|next| *next <= input.end) {
            from = next - input.start;
            self.live.advance(left, right, 0..from);
            self.candidate = Some(self.live.clone());
        }
        self.live.advance(left, right, from..input.len());
        assert_eq!(self.live.next, input.end);
    }
}

impl Checkpoint {
    fn advance(&mut self, left: &mut [f64], right: &mut [f64], frames: Range<usize>) {
        for i in frames {
            [left[i], right[i]] = self.state.process_stereo([left[i], right[i]]);
            self.next += 1;
        }
    }
}

pub(super) fn seek_with<R: Read + Seek>(
    prepare: impl FnOnce(usize) -> Replay,
    [(first, a), (second, b)]: [(&Clip, &mut R); 2],
    sink: &mut impl Write,
    partitions: &[u32],
    selection: Range<usize>,
    cancel: impl FnMut() -> bool,
) -> Result<Summary, Failure> {
    validate_selection(first, second, &selection)?;
    // The taps bound how late we may start rebuilding the delays, not
    // how much history an upstream processor needs.
    let earliest_input = selection
        .start
        .saturating_sub(first.echo_after.max(second.echo_after));
    let replay = if selection.is_empty() {
        Replay::Echoes(0)
    } else {
        let replay = prepare(earliest_input);
        let origin = replay.origin();
        assert!(origin <= earliest_input);
        first.position(a, origin).map_err(Failure::Input)?;
        second.position(b, origin).map_err(Failure::Input)?;
        replay
    };
    render_from(
        replay,
        [(first, a), (second, b)],
        sink,
        partitions,
        selection,
        Scope::Selection,
        cancel,
    )
}

// The caller owns the destination, including any partial frame on failure.
pub(super) fn render_from(
    replay: Replay,
    [(first, reader_a), (second, reader_b)]: [(&Clip, &mut dyn Read); 2],
    sink: &mut impl Write,
    partitions: &[u32],
    selection: Range<usize>,
    scope: Scope,
    cancel: impl FnMut() -> bool,
) -> Result<Summary, Failure> {
    let origin = replay.origin();
    let end = first.end().max(second.end());
    let mut insert = replay.insert(scope, end)?;
    let mut fast = activate(first.effect());
    let mut slow = activate(second.effect());
    let mut gain_a = first.gain.resume(&mut fast, origin);
    let mut gain_b = second.gain.resume(&mut slow, origin);
    let latency = slow.active_latency().unwrap();
    let mut compensation =
        StereoCompensation::new(fast.active_latency().unwrap(), latency).unwrap();
    // Fixed path tails include latency. Only material fed to the paths can
    // contribute echoes; do not count unread source as a silent drain.
    let fast_tail = finite(compensation.compensated_tail(fast.active_tail().unwrap()));
    let slow_tail = finite(slow.active_tail().unwrap());
    let (source_end, tail_limit) = scope.budget(&selection, end, latency.get() as usize);
    let last =
        (first.end().min(source_end) + fast_tail).max(second.end().min(source_end) + slow_tail);
    let remaining = TailLength::FiniteSamples(u64::try_from(last - source_end).unwrap());
    let plan = RenderPlan {
        source: origin..source_end,
        max_frames: fast
            .active_config()
            .unwrap()
            .process()
            .max_frames()
            .min(slow.active_config().unwrap().process().max_frames()),
        latency,
        trim_latency: true,
        tail_limit,
    };
    let mut meters = [Channel::default(), Channel::default()];
    let mut frames = 0;
    #[cfg(test)]
    let probe = super::heap::HeapProbe::start();
    let report = plan.run(partitions, cancel, |block| {
        // A read failure can advance either reader. Abandon the attempt, never retry this block.
        let mut a = first
            .input(reader_a, block.input.clone())
            .map_err(Failure::Input)?;
        let mut b = second
            .input(reader_b, block.input.clone())
            .map_err(Failure::Input)?;
        if let Some(insert) = &mut insert {
            insert.process(&mut a, &block.input);
        }
        let n = block.frames as usize;
        let mut planes = a.each_mut().map(|c| &mut c[..n]);
        let fast_ctx = context(ProcessMode::Offline, block.frames, gain_a.events(block));
        fast.process_stereo_in_place(fast_ctx, &mut planes)
            .map_err(|_| Failure::Processing)?;
        compensation
            .process_in_place(planes)
            .map_err(|_| Failure::Processing)?;
        let slow_ctx = context(ProcessMode::Offline, block.frames, gain_b.events(block));
        slow.process_stereo_in_place(slow_ctx, &mut b.each_mut().map(|c| &mut c[..n]))
            .map_err(|_| Failure::Processing)?;
        // Meter the same frames we encode. If the write fails, discard all readings.
        let mut pcm = [[[0u8; 8]; 2]; MAX];
        let mut count = 0;
        for (dst, i) in block.output.clone().zip(block.skip..n) {
            // RenderBlock input is absolute but output starts at zero for this pass.
            if !selection.contains(&(origin + dst)) {
                continue;
            }
            let frame = [a[0][i] + b[0][i], a[1][i] + b[1][i]];
            pcm[count] = frame.map(f64::to_le_bytes);
            count += 1;
            for (meter, sample) in meters.iter_mut().zip(frame) {
                meter.observe(sample);
            }
        }
        sink.write_all(pcm[..count].as_flattened().as_flattened())
            .map_err(Failure::Output)?;
        frames += count;
        // Fixed bounds, not a countdown. RenderPlan consumes the budget once.
        Ok(remaining)
    });
    #[cfg(test)]
    probe.assert_empty();
    for instance in [&mut fast, &mut slow] {
        instance.deactivate().unwrap();
    }
    let report = report?;
    let completion = scope.complete(report, &plan, frames, selection.len())?;
    sink.flush().map_err(Failure::Flush)?;
    Ok(Summary {
        checkpoint: insert.and_then(|insert| insert.candidate),
        completion,
        frames,
        channels: meters.map(Channel::finish),
    })
}
