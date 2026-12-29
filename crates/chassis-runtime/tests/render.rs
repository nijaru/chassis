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
    let required = steps.max_events(3);
    assert_eq!(required, 3);
    assert_eq!(steps.before(8), None);
    assert_eq!(steps.before(10), Some(1.));
    assert_eq!(steps.before(11), Some(3.));
    assert_eq!(
        steps.project(10..13, index, &mut scratch[..required - 1]),
        Err(StepError::InsufficientSpace { required: 3 })
    );
    assert_eq!(scratch, [untouched; 4]);
    for capacity in [required, 4] {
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
fn maximum_step_count_matches_every_small_projection() {
    let index = ParameterIndex::new(0);
    let mut scratch = [ParameterEvent::set(0, index, ParameterEventValue::Float(0.)); 10];
    // All five-frame timelines with zero, one or two sets per frame.
    for mut pattern in 0..3_usize.pow(5) {
        let mut points = Vec::new();
        for at in 0..5 {
            points.extend(std::iter::repeat_n((at, 1.), pattern % 3));
            pattern /= 3;
        }
        let steps = FloatSteps::new(points).unwrap();
        let probe = heap::HeapProbe::start();
        for width in 0..=6_u32 {
            let mut observed = 0;
            for start in 0..=5 {
                for len in 0..=width as usize {
                    let events = steps
                        .project(start..start + len, index, &mut scratch)
                        .unwrap();
                    observed = observed.max(events.len());
                }
            }
            assert_eq!(steps.max_events(width), observed);
        }
        probe.assert_empty();
    }
}

#[test]
fn step_capacity_counts_ties_without_scanning_sparse_gaps() {
    let mut points = Vec::new();
    for at in (0..1_000_000_000).step_by(100_000) {
        points.extend([(at, 0.), (at, 1.)]);
    }
    let steps = FloatSteps::new(points.as_slice()).unwrap();
    let probe = heap::HeapProbe::start();
    assert_eq!(steps.max_events(1), 2);
    assert_eq!(steps.max_events(100_000), 2);
    assert_eq!(steps.max_events(100_001), 4);
    assert_eq!(steps.max_events(u32::MAX), points.len());
    probe.assert_empty();
}

#[test]
fn step_windows_do_not_wrap_at_the_end_of_the_timeline() {
    let points = [(usize::MAX - 1, 2.), (usize::MAX, 3.), (usize::MAX, 4.)];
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
    assert_eq!(steps.max_events(0), 0);
    assert_eq!(steps.max_events(1), 1);
    assert_eq!(steps.max_events(u32::MAX), 1);
    assert_eq!(FloatSteps::new(&points[1..]).unwrap().max_events(1), 0);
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
fn authored_lines_require_ordered_finite_endpoints_in_their_domain() {
    let index = ParameterIndex::new(1);
    let probe = heap::HeapProbe::start();
    for ramp in [Ramp::Plain(index), Ramp::Normalized(index)] {
        assert!(ramp.linear((3, 0.), (3, 1.)).is_none());
        assert!(ramp.linear((4, 1.), (3, 0.)).is_none());
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(ramp.linear((2, bad), (3, 0.)).is_none());
            assert!(ramp.linear((2, 1.), (3, bad)).is_none());
        }
        let line = ramp.linear((2, -0.), (3, 1.)).unwrap();
        assert_eq!(line.value_at(1), None);
        assert_eq!(line.value_at(2).unwrap().to_bits(), (-0_f64).to_bits());
        assert_eq!(line.value_at(3), Some(1.));
        assert_eq!(line.value_at(4), None);
    }
    for bad in [-f64::MIN_POSITIVE, 1_f64.next_up()] {
        assert!(Ramp::Normalized(index).linear((2, bad), (9, 1.)).is_none());
        assert!(Ramp::Normalized(index).linear((2, 0.), (9, bad)).is_none());
        assert!(Ramp::Plain(index).linear((2, bad), (9, 1.)).is_some());
    }
    probe.assert_empty();
}

#[test]
fn authored_extremes_and_late_frames_do_not_overflow_or_collapse() {
    let index = ParameterIndex::new(1);
    let top = usize::MAX;
    let probe = heap::HeapProbe::start();
    for a in [f64::MAX, -f64::MAX] {
        let line = Ramp::Plain(index).linear((top - 4, a), (top, -a)).unwrap();
        assert_eq!(line.value_at(top - 4), Some(a));
        assert_eq!(line.value_at(top - 2), Some(0.));
        assert_eq!(line.value_at(top), Some(-a));
        let quarter = line.value_at(top - 3).unwrap();
        assert!((quarter / a - 0.5).abs() <= f64::EPSILON);
        assert_eq!(line.value_at(top - 1), Some(-quarter));
        assert_eq!(
            line.project(top - 2, 5..12).as_slice(),
            [
                ParameterEvent::set(5, index, ParameterEventValue::Float(0.)),
                ParameterEvent::linear(7, index, -a),
            ]
        );
    }
    let long = Ramp::Normalized(index).linear((0, 1.), (top, 0.)).unwrap();
    assert!(long.value_at(top - 1).unwrap() > 0.);
    assert_eq!(long.value_at(top), Some(0.));
    probe.assert_empty();
}

#[test]
fn authored_ramps_replay_both_domains_with_padding_and_single_frame_clips() {
    let index = ParameterIndex::new(1);
    let probe = heap::HeapProbe::start();
    for ramp in [Ramp::Plain(index), Ramp::Normalized(index)] {
        for (a, b) in [(0., 1.), (1., 0.)] {
            let line = ramp.linear((11, a), (75, b)).unwrap();
            let reference = |t: usize| {
                let n = u32::try_from(t - 11).unwrap();
                (a * f64::from(64 - n) + b * f64::from(n)) / 64.
            };
            for (start, count) in [
                (0, 0),
                (9, 3),
                (12, 27),
                (39, 1),
                (40, 42),
                (90, 8),
                (21, 19),
                (0, 95),
            ] {
                let expected = ramp.project(start, 3..3 + count, 11..=75, reference);
                let points = line.project(start, 3..3 + count);
                assert_eq!(points.as_slice(), expected.as_slice());
            }
        }
    }
    probe.assert_empty();
}

#[test]
fn fractional_line_rounding_is_bounded_and_independent_of_seeks() {
    let ramp = Ramp::Plain(ParameterIndex::new(0));
    let up = ramp.linear((11, 0.1), (42, 0.9)).unwrap();
    let down = ramp.linear((55, 0.9), (92, 0.2)).unwrap();
    for n in (0..=37_u32).rev() {
        if n <= 31 {
            let expected = f64::from(31 + 8 * n) / 310.;
            assert!((up.value_at(11 + n as usize).unwrap() - expected).abs() <= f64::EPSILON);
        }
        let expected = f64::from(333 - 7 * n) / 370.;
        assert!((down.value_at(55 + n as usize).unwrap() - expected).abs() <= f64::EPSILON);
    }
}

#[test]
fn projected_slices_track_iteration_without_re_evaluating_the_source() {
    let index = ParameterIndex::new(1);
    for ramp in [Ramp::Plain(index), Ramp::Normalized(index)] {
        let expected = match ramp {
            Ramp::Plain(_) => [
                ParameterEvent::set(4, index, ParameterEventValue::Float(0.25)),
                ParameterEvent::linear(6, index, 0.75),
            ],
            Ramp::Normalized(_) => [
                ParameterEvent::normalized_set(4, index, 0.25),
                ParameterEvent::normalized_linear(6, index, 0.75),
            ],
        };
        for (segment, count) in [(14..=18, 0), (11..=11, 1), (11..=18, 2)] {
            let probe = heap::HeapProbe::start();
            let mut calls = 0;
            let mut points = ramp.project(10, 3..7, segment, |frame| {
                calls += 1;
                match frame {
                    11 => 0.25,
                    13 => 0.75,
                    _ => panic!("unexpected source evaluation"),
                }
            });
            assert_eq!(calls, count);
            for consumed in 0..=count {
                let remaining = &expected[consumed..count];
                assert_eq!(points.as_slice(), remaining);
                assert_eq!(points.len(), remaining.len());
                assert_eq!(points.next(), remaining.first().copied());
            }
            assert_eq!(points.next(), None);
            assert_eq!(points.as_slice(), []);
            probe.assert_empty();
        }
    }
}

#[test]
fn projection_respects_padding_and_coordinate_bounds() {
    let index = ParameterIndex::new(1);
    let ramp = Ramp::Normalized(index);
    let top = usize::MAX;
    let points = ramp.project(top - 2, 7..13, top - 1..=top, |i| {
        if i == top { 1. } else { 0.5 }
    });
    let expected = [
        ParameterEvent::normalized_set(8, index, 0.5),
        ParameterEvent::normalized_linear(9, index, 1.),
    ];
    assert_eq!(points.as_slice(), expected);
    assert!(points.eq(expected));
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
