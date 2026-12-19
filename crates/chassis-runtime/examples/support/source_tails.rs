//! Offline placement and summing of two fixed, finite echo paths.

use super::{
    Delay, MAX, ProcessMode, RenderPlan, RenderStatus, SerialChain, StereoStage, TailLength,
    activate, context, delayed,
};
use chassis_runtime::render::RenderReport;
use std::ops::Range;

struct Clip {
    start: usize,
    samples: &'static [f64],
    latency: usize,
    echo_after: usize,
}

const A: Clip = Clip {
    start: 1,
    samples: &[2., 0., 0., 0., 4.],
    latency: 1,
    echo_after: 7,
};
const B: Clip = Clip {
    start: 3,
    samples: &[8., 0., 0., 0., 0., 16., 32.],
    latency: 3,
    echo_after: 2,
};
// Direct A: 1,5; echo A: 8,12. Direct B: 3,8,9; echo B: 5,10,11.
const EXPECTED: [f64; 13] = [0., 2., 0., 8., 0., 8., 0., 0., 17., 32., 8., 16., 2.];

impl Clip {
    fn effect(&self) -> Delay {
        Delay {
            latency: self.latency,
            echo_after: self.echo_after,
        }
    }

    fn end(&self) -> usize {
        self.start + self.samples.len()
    }

    fn input(&self, frames: Range<usize>) -> [[f64; MAX]; 2] {
        let mut plane = [0.; MAX];
        for (sample, frame) in plane.iter_mut().zip(frames) {
            if (self.start..self.end()).contains(&frame) {
                *sample = self.samples[frame - self.start];
            }
        }
        [plane; 2]
    }
}

fn finite(tail: TailLength) -> usize {
    let TailLength::FiniteSamples(n) = tail else {
        panic!("fixed echo fixture")
    };
    usize::try_from(n).unwrap()
}

// Reference: render one insert at a time, trimming its own delay before placement.
fn isolated(clip: &Clip) -> Vec<f64> {
    let mut instance = activate(clip.effect());
    let plan = RenderPlan {
        source: clip.start..clip.end(),
        max_frames: instance.active_config().unwrap().process().max_frames(),
        latency: instance.active_latency().unwrap(),
        trim_latency: true,
        tail_limit: finite(instance.active_tail().unwrap()),
    };
    let mut output = Vec::new();
    let report = plan
        .run(
            &[2, 3, 1],
            || false,
            |block| {
                let mut audio = clip.input(block.input.clone());
                let n = block.frames as usize;
                instance
                    .process_stereo_in_place(
                        context(ProcessMode::Offline, block.frames, &[]),
                        &mut audio.each_mut().map(|c| &mut c[..n]),
                    )
                    .unwrap();
                output.extend_from_slice(&audio[0][block.skip..n]);
                Ok::<_, ()>(instance.active_tail().unwrap())
            },
        )
        .unwrap();
    instance.deactivate().unwrap();
    assert_eq!(report.status, RenderStatus::Complete);
    assert_eq!(output.len(), clip.samples.len() + clip.echo_after);
    output
}

fn mix(
    partitions: &[u32],
    selection: Range<usize>,
    limit: usize,
    cancel: impl FnMut() -> bool,
) -> Result<Vec<f64>, RenderReport> {
    let mut fast = activate(A.effect());
    let mut slow = activate(B.effect());
    let latency = slow.active_latency().unwrap();
    let mut compensation = delayed((latency.get() - fast.active_latency().unwrap().get()) as usize);
    let mut aligned =
        SerialChain::new([&mut fast as &mut dyn StereoStage<f64>, &mut compensation]).unwrap();
    assert_eq!(aligned.latency().unwrap(), latency);
    let end = A.end().max(B.end());
    // Both paths run through `end`. The earlier path has already processed
    // silence since its clip ended. Count compensation in its tail only once.
    let last = (A.end() + finite(aligned.tail().unwrap()))
        .max(B.end() + finite(slow.active_tail().unwrap()));
    let remaining = TailLength::FiniteSamples(u64::try_from(last - end).unwrap());
    let plan = RenderPlan {
        source: 0..end,
        max_frames: aligned
            .max_frames()
            .min(slow.active_config().unwrap().process().max_frames()),
        latency,
        trim_latency: true,
        tail_limit: limit,
    };
    let mut output = Vec::new();
    let report = plan
        .run(partitions, cancel, |block| {
            let mut a = A.input(block.input.clone());
            let mut b = B.input(block.input.clone());
            let ctx = context(ProcessMode::Offline, block.frames, &[]);
            let n = block.frames as usize;
            aligned
                .process(
                    block.frames,
                    &[ctx; 2],
                    &mut a.each_mut().map(|c| &mut c[..n]),
                )
                .unwrap();
            slow.process_stereo_in_place(ctx, &mut b.each_mut().map(|c| &mut c[..n]))
                .unwrap();
            for (dst, i) in block.output.clone().zip(block.skip..n) {
                if selection.contains(&dst) {
                    output.push(a[0][i] + b[0][i]);
                }
            }
            // Fixed bounds, not a countdown. RenderPlan consumes the budget once.
            Ok::<_, ()>(remaining)
        })
        .unwrap();
    drop(aligned);
    for instance in [&mut fast, &mut compensation, &mut slow] {
        instance.deactivate().unwrap();
    }
    if report.status != RenderStatus::Complete {
        return Err(report);
    }
    assert_eq!(
        (report.consumed, report.drained, report.written),
        (10, 6, 13)
    );
    Ok(output)
}

pub(super) fn verify() {
    let mut reference = [0.; EXPECTED.len()];
    for clip in [&A, &B] {
        let samples = isolated(clip);
        for (out, x) in reference[clip.start..clip.start + samples.len()]
            .iter_mut()
            .zip(samples)
        {
            *out += x;
        }
    }
    assert_eq!(reference, EXPECTED);
    for schedule in [&[4, 5, 1, 2, 3, 1][..], &[1; 16], &[8, 8, 8]] {
        for range in [0..usize::MAX, 3..9, 10..13] {
            let expected = &reference[range.start..range.end.min(reference.len())];
            assert_eq!(mix(schedule, range, 32, || false).unwrap(), expected);
        }
    }
    let short = mix(&[], 0..13, 5, || false).unwrap_err();
    assert_eq!(
        (short.status, short.drained, short.written),
        (RenderStatus::Cutoff, 5, 12)
    );
    let mut calls = 0;
    let cancelled = mix(&[8, 2, 2, 4], 0..13, 32, || {
        calls += 1;
        calls == 4
    })
    .unwrap_err();
    assert_eq!(
        (cancelled.status, cancelled.drained, cancelled.written),
        (RenderStatus::Cancelled, 2, 9)
    );
}
