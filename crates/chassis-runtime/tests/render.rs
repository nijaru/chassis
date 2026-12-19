//! Sequential driver bounds independent of any particular processor.

use chassis_runtime::{
    automation::{ParameterEvent, ParameterEventValue},
    parameters::ParameterIndex,
    render::{Ramp, RenderPlan, RenderReport, RenderStatus},
    runtime::{LatencySamples, TailLength},
};
use std::num::NonZeroU32;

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
