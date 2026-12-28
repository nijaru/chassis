//! Sequential driver bounds independent of any particular processor.

use chassis_runtime::{
    automation::{ParameterEvent, ParameterEventValue},
    parameters::ParameterIndex,
    render::{FloatSteps, Ramp, RenderPlan, RenderReport, RenderStatus, StepError},
    runtime::{LatencySamples, TailLength},
};
use std::num::NonZeroU32;

#[path = "../../test-support/heap.rs"]
mod heap;

#[test]
fn steps_preserve_coincident_order_across_retries_and_seeks() {
    assert_eq!(
        FloatSteps::new(&[(3, 1.), (3, 2.), (2, 0.)]).unwrap_err(),
        StepError::OutOfOrder(2)
    );
    let steps = FloatSteps::new(vec![(8, 1.), (10, 2.), (10, 3.), (12, 4.), (13, 5.)]).unwrap();
    let index = ParameterIndex::new(2);
    let set = |offset, value| ParameterEvent::set(offset, index, ParameterEventValue::Float(value));
    let untouched = set(99, -1.);
    let mut scratch = [untouched; 4];
    let probe = heap::HeapProbe::start();
    assert_eq!(steps.before(8), None);
    assert_eq!(steps.before(10), Some(1.));
    assert_eq!(steps.before(11), Some(3.));
    assert_eq!(
        steps.project(10..13, index, &mut scratch[..2]),
        Err(StepError::InsufficientSpace { required: 3 })
    );
    assert_eq!(scratch, [untouched; 4]);
    for capacity in [3, 4] {
        assert_eq!(
            steps
                .project(10..13, index, &mut scratch[..capacity])
                .unwrap(),
            &[set(0, 2.), set(0, 3.), set(2, 4.)]
        );
        assert_eq!(scratch[3], untouched);
        assert_eq!(steps.project(13..13, index, &mut []).unwrap(), []);
        assert_eq!(
            steps.project(13..14, index, &mut scratch).unwrap(),
            &[set(0, 5.)]
        );
        assert_eq!(
            steps.project(8..10, index, &mut scratch).unwrap(),
            &[set(0, 1.)]
        );
    }
    probe.assert_empty();
}

#[test]
fn step_windows_do_not_wrap_at_the_end_of_the_timeline() {
    let points = [(usize::MAX - 1, 2.), (usize::MAX, 3.)];
    let steps = FloatSteps::new(&points).unwrap();
    let index = ParameterIndex::new(0);
    let event = ParameterEvent::set(1, index, ParameterEventValue::Float(2.));
    let mut scratch = [event];
    let probe = heap::HeapProbe::start();
    assert_eq!(
        steps
            .project(usize::MAX - 2..usize::MAX, index, &mut scratch)
            .unwrap(),
        &[event]
    );
    assert_eq!(steps.before(usize::MAX), Some(2.));
    #[cfg(target_pointer_width = "64")]
    {
        assert_eq!(
            steps.project(0..usize::MAX, index, &mut scratch),
            Err(StepError::BlockTooLong)
        );
        assert_eq!(scratch, [event]);
    }
    probe.assert_empty();
}

fn plan() -> RenderPlan {
    RenderPlan {
        source: 10..15,
        max_frames: NonZeroU32::new(3).unwrap(),
        latency: LatencySamples::new(2),
        trim_latency: true,
        tail_limit: 4,
    }
}

#[test]
fn cancellation_preserves_only_committed_progress() {
    for (calls, consumed, drained, written) in
        [(0, 0, 0, 0), (1, 3, 0, 1), (2, 5, 0, 3), (3, 5, 3, 6)]
    {
        let mut remaining = calls;
        let report = plan()
            .run(
                &[],
                || {
                    if remaining == 0 {
                        return true;
                    }
                    remaining -= 1;
                    false
                },
                |_| Ok::<_, ()>(TailLength::FiniteSamples(4)),
            )
            .unwrap();
        assert_eq!(
            report,
            RenderReport {
                status: RenderStatus::Cancelled,
                consumed,
                drained,
                written
            }
        );
    }
}

#[test]
fn drain_never_renews_or_silently_truncates_the_bound() {
    use TailLength::{FiniteSamples as finite, Infinite};
    for (initial, next, status, drained) in [
        (Infinite, Infinite, RenderStatus::InfiniteTail, 0),
        (finite(u64::MAX), finite(u64::MAX), RenderStatus::Cutoff, 4),
        (finite(4), finite(4), RenderStatus::Complete, 4),
        (finite(4), finite(5), RenderStatus::TailChanged, 3),
        (finite(4), Infinite, RenderStatus::InfiniteTail, 3),
    ] {
        let mut calls = 0;
        let report = plan()
            .run(
                &[99],
                || false,
                |block| {
                    calls += 1;
                    assert!(calls <= 4);
                    assert!(block.frames <= 3);
                    Ok::<_, ()>(if block.input.is_empty() {
                        next
                    } else {
                        initial
                    })
                },
            )
            .unwrap();
        assert_eq!(
            report,
            RenderReport {
                status,
                consumed: 5,
                drained,
                written: 3 + drained
            }
        );
    }
}

#[test]
fn empty_input_and_processing_failure_do_not_trigger_drain() {
    let empty = RenderPlan {
        source: 15..15,
        ..plan()
    };
    let report = empty.run::<()>(&[0], || panic!(), |_| panic!()).unwrap();
    assert_eq!(report.status, RenderStatus::Complete);
    assert_eq!(report.written, 0);
    let mut calls = 0;
    let result = plan().run(
        &[],
        || false,
        |_| {
            calls += 1;
            Err("failed")
        },
    );
    assert_eq!(result, Err("failed"));
    assert_eq!(calls, 1);
}

#[test]
fn projection_respects_padding_and_coordinate_bounds() {
    let index = ParameterIndex::new(1);
    let ramp = Ramp::Normalized(index);
    let top = usize::MAX;
    let points = ramp.project(top - 2, 7..13, top - 1..=top, |i| {
        if i == top { 1. } else { 0.5 }
    });
    assert!(points.eq([
        ParameterEvent::normalized_set(8, index, 0.5),
        ParameterEvent::normalized_linear(9, index, 1.),
    ]));
    let high = u32::MAX;
    assert!(
        ramp.project(12, high - 1..high, 0..=99, |_| 0.25)
            .eq([ParameterEvent::normalized_set(high - 1, index, 0.25)])
    );
    for (offsets, segment) in [
        (0..0, 0..=0),
        (3..3, 0..=2),
        (4..6, 2..=top),
        (0..1, top..=top),
    ] {
        assert_eq!(
            ramp.project(0, offsets, segment, |_| panic!("no overlap"))
                .count(),
            0
        );
    }
}

#[test]
fn clip_only_covered_samples_even_at_zero_and_one_frame_boundaries() {
    let index = ParameterIndex::new(1);
    let mut points = Vec::new();
    let report = plan()
        .run(
            &[0, 3, 1, 1],
            || false,
            |block| {
                points.extend(block.ramp(11..=13, Ramp::Plain(index), |position| {
                    f64::from(u32::try_from(position).unwrap())
                }));
                Ok::<_, ()>(TailLength::FiniteSamples(2))
            },
        )
        .unwrap();
    assert_eq!(report.written, 5);
    assert_eq!(
        points,
        [
            ParameterEvent::set(1, index, ParameterEventValue::Float(11.0)),
            ParameterEvent::linear(2, index, 12.0),
            ParameterEvent::set(0, index, ParameterEventValue::Float(13.0)),
        ]
    );
}
