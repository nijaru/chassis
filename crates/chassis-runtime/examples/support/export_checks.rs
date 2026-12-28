//! Reference mixes, input fixtures and failure injection for the offline renderer.
#[path = "pcm_inputs.rs"]
mod inputs;

use super::{
    A, A_AUDIO, B, B_AUDIO, Checkpoint, Clip, Completion, Failure, GainSteps, MAX, Reading, Replay,
    Scope, Summary, activate, context, finite, render_from, seek_with, validate_selection,
};
use chassis_dsp::meter::{TruePeakMeter, estimated_true_peak, rms, sample_peak};
use chassis_runtime::{
    automation::{ParameterEvent, ParameterEventValue},
    process::ProcessMode,
    render::{RenderBlock, RenderPlan, RenderStatus},
};
use std::{
    io::{self, Read, Seek, Write},
    ops::Range,
};

fn seek_selection<R: Read + Seek>(
    sources: [(&Clip, &mut R); 2],
    sink: &mut impl Write,
    partitions: &[u32],
    selection: Range<usize>,
    cancel: impl FnMut() -> bool,
) -> Result<Summary, Failure> {
    seek_with(Replay::Echoes, sources, sink, partitions, selection, cancel)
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

// Left: direct A: 1,5; echo A: 8,12. Direct B: 3,8,9; echo B: 5,10,11.
// Right: B cancels A's direct pair. The last two echoes crest between samples.
const EXPECTED: [[f64; 13]; 2] = [
    [0., 2., 0., 8., 0., 8., 0., 0., 17., 32., 8., 16., 2.],
    [0., 0., 0., 0., 0., 0., 0., 0., 0.25, 0.25, 0., 0.5, 0.5],
];

// Output alone cannot distinguish an offset-zero step from a restored value,
// or expose an edit mistakenly consumed during silent drain.
#[test]
fn only_input_projects_gain_steps() {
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
    block.input = 4..5;
    assert_eq!(cursor.events(&block), &[expected]);
    block.input = 5..6;
    let next = ParameterEvent::set(0, cursor.index, ParameterEventValue::Float(0.0));
    assert_eq!(cursor.events(&block), &[next]);
    instance.deactivate().unwrap();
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
#[test]
fn origin_and_seek_match_all_ranges_and_meter_readings() {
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

    let pcm = expected_pcm();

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
}

fn expected_pcm() -> Vec<u8> {
    EXPECTED[0]
        .iter()
        .zip(EXPECTED[1])
        .flat_map(|(&left, right)| [left, right])
        .flat_map(f64::to_le_bytes)
        .collect()
}

#[test]
fn cancelled_and_failed_exports_withhold_results() {
    check_failures(&expected_pcm());
}
