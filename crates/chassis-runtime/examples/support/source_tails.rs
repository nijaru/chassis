//! Export a latency-trimmed stereo mix as interleaved little-endian f64 PCM.

#[path = "pcm_inputs.rs"]
mod inputs;

use super::{
    Delay, MAX, ProcessMode, RenderPlan, RenderStatus, StereoCompensation, TailLength, activate,
    context,
};
use chassis_dsp::dynamics::Compressor;
use chassis_dsp::meter::{
    PeakMeter, RmsMeter, TruePeakMeter, estimated_true_peak, rms, sample_peak,
};
use chassis_runtime::{
    automation::{ParameterEvent, ParameterEventValue},
    parameters::{ParameterIndex, ParameterValue},
    render::{RenderBlock, RenderReport},
    runtime::InstanceRuntime,
};
use std::{
    io::{self, Read, Seek, SeekFrom, Write},
    ops::Range,
};

// Prepare once, outside rendering. Only the final plain set at a frame can
// affect this gain. Never discard a malformed edit by coalescing it first.
struct GainSteps(Vec<(usize, f64)>);

impl GainSteps {
    fn prepare(steps: &[(usize, f64)]) -> Result<Self, Failure> {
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
        instance: &mut InstanceRuntime<super::DelayProcessor>,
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

// Output alone cannot distinguish an offset-zero step from a restored value,
// or expose an edit mistakenly consumed during silent drain.
#[test]
fn only_input_consumes_gain_steps() {
    let mut instance = activate(A.effect());
    let steps = GainSteps::prepare(&[(1, 0.25), (4, 0.5), (4, 0.75), (5, 0.0)]).unwrap();
    let mut cursor = steps.resume(&mut instance, 4);
    let mut block = RenderBlock {
        input: 4..4,
        frames: 0,
        skip: 0,
        output: 0..0,
    };
    assert_eq!(cursor.events(&block), []);
    block.input = 4..5;
    block.frames = 1;
    block.skip = 1;
    let expected = ParameterEvent::set(0, cursor.index, ParameterEventValue::Float(0.75));
    assert_eq!(cursor.events(&block), &[expected]);
    block.input = 5..5;
    assert_eq!(cursor.events(&block), []);
    assert_eq!(cursor.pending.len(), 1);
    instance.deactivate().unwrap();
}

struct Clip {
    gain: GainSteps,
    start: usize,
    frames: usize,
    latency: usize,
    echo_after: usize,
}

const A_AUDIO: [[f64; 2]; 5] = [[2., 0.], [0., 0.], [0., 0.], [0., 1.], [4., 1.]];
const B_AUDIO: [[f64; 2]; 7] = [
    [8., 0.],
    [0., -1.],
    [0., -1.],
    [0., 0.5],
    [0., 0.5],
    [16., 0.],
    [32., 0.],
];
const A: Clip = Clip {
    gain: GainSteps(Vec::new()),
    start: 1,
    frames: A_AUDIO.len(),
    latency: 1,
    echo_after: 7,
};
const B: Clip = Clip {
    gain: GainSteps(Vec::new()),
    start: 3,
    frames: B_AUDIO.len(),
    latency: 3,
    echo_after: 2,
};
// Left: direct A: 1,5; echo A: 8,12. Direct B: 3,8,9; echo B: 5,10,11.
// Right: B cancels A's direct pair. The last two echoes crest between samples.
const EXPECTED: [[f64; 13]; 2] = [
    [0., 2., 0., 8., 0., 8., 0., 0., 17., 32., 8., 16., 2.],
    [0., 0., 0., 0., 0., 0., 0., 0., 0.25, 0.25, 0., 0.5, 0.5],
];

impl Clip {
    fn effect(&self) -> Delay {
        Delay {
            latency: self.latency,
            echo_after: self.echo_after,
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

// Reference: render one insert at a time, trimming its own delay before placement.
fn isolated(clip: &Clip, samples: &[[f64; 2]]) -> [Vec<f64>; 2] {
    let mut instance = activate(clip.effect());
    let plan = RenderPlan {
        source: clip.start..clip.end(),
        max_frames: instance.active_config().unwrap().process().max_frames(),
        latency: instance.active_latency().unwrap(),
        trim_latency: true,
        tail_limit: finite(instance.active_tail().unwrap()),
    };
    let mut output = [Vec::new(), Vec::new()];
    let report = plan
        .run(
            &[2, 3, 1],
            || false,
            |block| {
                let mut audio = [[0.; MAX]; 2];
                for (i, frame) in block.input.clone().enumerate() {
                    [audio[0][i], audio[1][i]] = samples[frame - clip.start];
                }
                let n = block.frames as usize;
                instance
                    .process_stereo_in_place(
                        context(ProcessMode::Offline, block.frames, &[]),
                        &mut audio.each_mut().map(|c| &mut c[..n]),
                    )
                    .unwrap();
                for (out, lane) in output.iter_mut().zip(audio) {
                    out.extend_from_slice(&lane[block.skip..n]);
                }
                Ok::<_, ()>(instance.active_tail().unwrap())
            },
        )
        .unwrap();
    instance.deactivate().unwrap();
    assert_eq!(report.status, RenderStatus::Complete);
    assert_eq!(output[0].len(), samples.len() + clip.echo_after);
    output
}

#[derive(Debug, PartialEq)]
struct Reading {
    peak: f64,
    rms: f64,
    true_peak: f64,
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
enum Failure {
    InvalidGain,
    InvalidCheckpoint,
    InvalidSelection,
    Incomplete(RenderReport),
    Input(io::Error),
    Output(io::Error),
    Flush(io::Error),
    Processing,
}

#[derive(Clone, Copy)]
enum Scope {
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
enum Completion {
    Project(RenderReport),
    Selection { consumed: usize, drained: usize },
}

#[derive(Debug)]
struct Summary {
    checkpoint: Option<Checkpoint>,
    completion: Completion,
    frames: usize,
    channels: [Reading; 2],
}

#[derive(Clone, Debug)]
struct Checkpoint {
    next: usize,
    state: Compressor,
}

// Only path A has an optional insert, upstream of its gain and delay.
enum Replay {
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

fn seek_selection<R: Read + Seek>(
    sources: [(&Clip, &mut R); 2],
    sink: &mut impl Write,
    partitions: &[u32],
    selection: Range<usize>,
    cancel: impl FnMut() -> bool,
) -> Result<Summary, Failure> {
    seek_with(Replay::Echoes, sources, sink, partitions, selection, cancel)
}

fn seek_with<R: Read + Seek>(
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

fn export(
    sources: [(&Clip, &mut dyn Read); 2],
    sink: &mut impl Write,
    partitions: &[u32],
    selection: Range<usize>,
    scope: Scope,
    cancel: impl FnMut() -> bool,
) -> Result<Summary, Failure> {
    if matches!(scope, Scope::Selection) {
        validate_selection(sources[0].0, sources[1].0, &selection)?;
    }
    render_from(
        Replay::Echoes(0),
        sources,
        sink,
        partitions,
        selection,
        scope,
        cancel,
    )
}

// The caller owns the destination, including any partial frame on failure.
fn render_from(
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

struct RejectFlush<W>(W);
impl<W: Write> Write for RejectFlush<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::ErrorKind::BrokenPipe.into())
    }
}

fn check_failures(expected: &[u8]) {
    let project = Scope::Project { tail_limit: 32 };
    let mut bytes = [0xff; 13 * 16];
    let mut sink = bytes.as_mut_slice();
    let Err(Failure::Incomplete(short)) = inputs::fixture(
        &mut sink,
        &[],
        0..13,
        Scope::Project { tail_limit: 5 },
        || false,
    ) else {
        panic!("expected a truncated drain");
    };
    assert_eq!(
        (short.status, short.drained, short.written),
        (RenderStatus::Cutoff, 5, 12)
    );
    assert_eq!(sink.len(), 16);
    assert_eq!(&bytes[..12 * 16], &expected[..12 * 16]);

    for (scope, end) in [(project, 13), (Scope::Selection, 12)] {
        let mut calls = 0;
        bytes.fill(0xff);
        let mut sink = bytes.as_mut_slice();
        let Err(Failure::Incomplete(cancelled)) =
            inputs::fixture(&mut sink, &[8, 2, 2, 4], 3..end, scope, || {
                calls += 1;
                calls == 4
            })
        else {
            panic!("expected cancellation during drain");
        };
        assert_eq!(
            (cancelled.status, cancelled.drained, cancelled.written),
            (RenderStatus::Cancelled, 2, 9)
        );
        // Nine presentation frames reached the driver; only six belong to this crop.
        assert_eq!(sink.len(), 7 * 16);
        assert_eq!(&bytes[..6 * 16], &expected[3 * 16..9 * 16]);

        // A short destination accepts the left sample of the last frame, then fails.
        bytes.fill(0xff);
        let capacity = end * 16 - 8;
        let mut sink = &mut bytes[..capacity];
        let Err(Failure::Output(error)) = inputs::fixture(&mut sink, &[], 0..end, scope, || false)
        else {
            panic!("expected a short write");
        };
        assert_eq!(error.kind(), io::ErrorKind::WriteZero);
        assert_eq!(sink.len(), 0);
        assert_eq!(&bytes[..capacity], &expected[..capacity]);

        bytes.fill(0xff);
        let Err(Failure::Flush(error)) = inputs::fixture(
            &mut RejectFlush(bytes.as_mut_slice()),
            &[],
            0..end,
            scope,
            || false,
        ) else {
            panic!("expected flush failure");
        };
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
        assert_eq!(&bytes[..end * 16], &expected[..end * 16]);
    }

    for range in [12..14, 14..14, 1..usize::MAX, Range { start: 5, end: 2 }] {
        let mut sink = bytes.as_mut_slice();
        assert!(matches!(
            inputs::fixture(&mut sink, &[], range, Scope::Selection, || panic!(
                "invalid range started processing"
            )),
            Err(Failure::InvalidSelection)
        ));
        assert_eq!(sink.len(), bytes.len());
    }
}

#[allow(clippy::float_cmp, reason = "exact dyadic samples and silence")]
pub(super) fn verify() {
    let mut reference = [[0.; 13]; 2];
    for (clip, audio) in [(&A, A_AUDIO.as_slice()), (&B, B_AUDIO.as_slice())] {
        for (lane, samples) in reference.iter_mut().zip(isolated(clip, audio)) {
            for (out, x) in lane[clip.start..].iter_mut().zip(samples) {
                *out += x;
            }
        }
    }
    assert_eq!(reference, EXPECTED);

    // No fractional crest is available yet after just 13 input frames.
    let mut pending = TruePeakMeter::new();
    pending.observe(&reference[1]);
    assert_eq!(pending.peak(), 0.5);
    let completed = pending.finish_and_reset();
    assert!(completed > 0.6);

    let pcm: Vec<_> = reference[0]
        .iter()
        .zip(reference[1])
        .flat_map(|(&left, right)| [left, right])
        .flat_map(f64::to_le_bytes)
        .collect();
    check_failures(&pcm);
    inputs::verify(&pcm);

    // Every retry starts with fresh activations, meters and destination.
    for schedule in [
        &[4, 5, 1, 2, 3, 1][..],
        &[1; 16],
        &[8, 8, 8],
        &[0, 2, 0, 5, 3, 0, 6],
    ] {
        let check = |range: Range<usize>, scope| {
            let mut bytes = [0xff; 13 * 16];
            let mut sink = bytes.as_mut_slice();
            let summary =
                inputs::fixture(&mut sink, schedule, range.clone(), scope, || false).unwrap();
            assert_eq!(summary.frames, range.len());
            assert_eq!(sink.len(), (13 - range.len()) * 16);
            if matches!(scope, Scope::Selection) {
                inputs::check_seek(schedule, range.clone(), &summary, &bytes);
            }
            assert_eq!(
                &bytes[..summary.frames * 16],
                &pcm[range.start * 16..range.end * 16]
            );
            let readings = reference.each_ref().map(|lane| {
                let selected = &lane[range.clone()];
                Reading {
                    peak: sample_peak(selected),
                    rms: rms(selected),
                    true_peak: estimated_true_peak(selected),
                }
            });
            assert_eq!(summary.channels, readings);
            summary.completion
        };
        for range in [0..13, 3..9, 10..13, 13..13] {
            let Completion::Project(report) = check(range, Scope::Project { tail_limit: 32 })
            else {
                panic!("expected project completion");
            };
            assert_eq!(
                (report.consumed, report.drained, report.written),
                (10, 6, 13)
            );
        }
        // The first seven presentation frames come from source processing.
        // Each subsequent frame requires one more silent drain step.
        for end in 0..=13 {
            for start in 0..=end {
                let (consumed, drained) = if start == end {
                    (0, 0)
                } else if end <= 7 {
                    (end + 3, 0)
                } else {
                    (10, end - 7)
                };
                assert_eq!(
                    check(start..end, Scope::Selection),
                    Completion::Selection { consumed, drained }
                );
            }
        }
    }
    println!("Seek and origin replay matched for 105 ranges under four schedules.");
    println!(
        "Stereo export: 13 frames, right sample peak 0.5, estimated true peak {completed:.6}."
    );
}
