//! Compare clipped linear segments with independently evaluated source samples.
use super::{HeapProbe, LENGTH, MAX_FRAMES, RATE, fixed, input, prepared};
use crate::{MAX_EVENTS, MIX, ParameterEvent, ParameterEventValue, ProcessMode};
use chassis_runtime::render::{Ramp, RenderBlock, RenderPlan, RenderStatus};
use std::num::NonZeroU32;

// Exact integer numerator and denominator, rounded only at the final division.
// This is the source curve, not an accumulation of rounded per-block deltas.
fn source(t: usize) -> f64 {
    let t = u32::try_from(t).unwrap();
    match t {
        0..11 => 0.,
        11..=42 => f64::from(31 + 8 * (t - 11)) / 310.,
        43..55 => 0.9,
        55..=92 => f64::from(333 - 7 * (t - 55)) / 370.,
        _ => 0.2,
    }
}

#[derive(Default, Debug)]
struct Error {
    control: f64,
    audio: f64,
}

fn check_controls(
    parameters: crate::ParameterEvents<'_>,
    mix: chassis_runtime::parameters::ParameterIndex,
    start: usize,
) -> f64 {
    let frames = parameters.frame_count();
    let end = start + frames as usize;
    let mut maximum = 0.0_f64;
    let mut events = parameters.iter();
    let held = source(start.saturating_sub(1));
    let mut cursor = parameters.float_cursor(mix, held).unwrap();
    for offset in 0..frames {
        let t = start + offset as usize;
        let value = source(t);
        let actual = cursor.value_at(offset).unwrap();
        let moving = matches!(t, 11..=42 | 55..=92);
        let anchor = moving && (offset == 0 || matches!(t, 11 | 55));
        let endpoint = moving && (t + 1 == end || matches!(t, 42 | 92));
        if anchor {
            assert_eq!(
                events.next().copied(),
                Some(ParameterEvent::set(
                    offset,
                    mix,
                    ParameterEventValue::Float(value)
                ))
            );
        } else if endpoint {
            assert_eq!(
                events.next().copied(),
                Some(ParameterEvent::linear(offset, mix, value))
            );
        }
        if anchor || endpoint || !moving {
            assert_eq!(actual.to_bits(), value.to_bits());
        }
        assert!(actual.is_finite());
        maximum = maximum.max((actual - value).abs());
    }
    assert!(events.next().is_none());

    maximum
}

fn compare(first: usize, schedule: &[u32], offline: bool) -> (Error, [[f64; LENGTH]; 2]) {
    let mut runtime = prepared();
    let mix = MIX.resolve(runtime.parameters()).unwrap().index();
    let ramp = Ramp::Plain(mix);
    let mut audio = input();
    let mut detector = fixed(RATE).unwrap();
    let mut error = Error::default();
    let mut next = 0;
    let mut process = |start: usize, frames: u32, block: Option<&RenderBlock>| {
        assert_eq!(start, next);
        let end = start + frames as usize;
        let probe = HeapProbe::start();
        let mut points =
            [ParameterEvent::set(0, mix, ParameterEventValue::Float(0.)); MAX_EVENTS as usize];
        let mut count = 0;
        for segment in [11..=42, 55..=92] {
            let mut emit = |event| {
                points[count] = event;
                count += 1;
            };
            if let Some(b) = block {
                b.ramp(segment, ramp, source).for_each(&mut emit);
            } else {
                ramp.project(start, 0..frames, segment, source)
                    .for_each(&mut emit);
            }
        }
        let parameters = crate::ParameterEvents::new(&points[..count], frames, MAX_EVENTS).unwrap();
        let peak_error = check_controls(parameters, mix, start);
        if start >= first {
            error.control = error.control.max(peak_error);
        }
        let [left, right] = &mut audio;
        let ctx = crate::ProcessContext::new(
            if block.is_some() {
                ProcessMode::Offline
            } else {
                ProcessMode::Realtime
            },
            &crate::TransportSnapshot::UNKNOWN,
            parameters,
        );
        runtime
            .process_stereo_in_place(ctx, &mut [&mut left[start..end], &mut right[start..end]])
            .unwrap();
        probe.assert_empty();
        assert_eq!(
            runtime.parameters().get_event_value(mix),
            Some(ParameterEventValue::Float(source(end - 1)))
        );
        next = end;
        runtime.active_tail().unwrap()
    };
    if first != 0 {
        process(0, u32::try_from(first).unwrap(), None);
    }
    if offline {
        let plan = RenderPlan {
            source: first..LENGTH,
            max_frames: NonZeroU32::new(MAX_FRAMES).unwrap(),
            latency: crate::LatencySamples::ZERO,
            trim_latency: true,
            tail_limit: 0,
        };
        let report = plan
            .run(
                schedule,
                || false,
                |b| Ok::<_, ()>(process(b.input.start, b.frames, Some(b))),
            )
            .unwrap();
        assert_eq!(report.status, RenderStatus::Complete);
        assert_eq!(report.written, LENGTH - first);
    } else {
        let mut start = first;
        for &size in schedule {
            let frames = size.min(u32::try_from(LENGTH - start).unwrap());
            process(start, frames, None);
            start += frames as usize;
            if start == LENGTH {
                break;
            }
        }
    }
    assert_eq!(next, LENGTH);
    let original = input();
    for t in 0..LENGTH {
        let dry = [original[0][t], original[1][t]];
        let wet = detector.process_stereo(dry);
        if t < first {
            continue;
        }
        let value = source(t);
        for c in 0..2 {
            let expected = dry[c] * (1. - value) + wet[c] * value;
            assert!(audio[c][t].is_finite());
            error.audio = error.audio.max((audio[c][t] - expected).abs());
        }
    }
    runtime.deactivate().unwrap();
    (error, audio)
}

#[test]
fn fractional_ramps_retain_timing_and_held_values() {
    for schedule in [&[1; LENGTH][..], &[19, 1, 27, 13, 31, 9, 64], &[64, 64]] {
        for first in [0, 23] {
            let (error, realtime) = compare(first, schedule, false);
            let (other, offline) = compare(first, schedule, true);
            assert_eq!(realtime, offline);
            for result in [error, other] {
                assert!(result.control <= f64::EPSILON, "{result:?}");
                assert!(result.audio <= 0.05 * f64::EPSILON * 2., "{result:?}");
                if schedule[0] == 1 {
                    assert_eq!(result.control.to_bits(), 0);
                    assert_eq!(result.audio.to_bits(), 0);
                }
            }
        }
    }
}
