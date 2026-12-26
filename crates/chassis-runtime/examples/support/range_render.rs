//! Render a selection by replaying the source on the same zero-latency, tail-free insert.

use super::{
    Active, MAX_FRAMES, MIX, ParameterEvent, ParameterEventValue, ParameterEvents, ProcessContext,
    ProcessMode, TransportSnapshot, prepared,
};
use chassis_runtime::{
    render::{Ramp, RenderPlan, RenderReport, RenderStatus},
    runtime::InstanceRuntime,
};
use std::{num::NonZeroU32, ops::Range};

const SELECTION: Range<usize> = 1061..1151;
const RISE: usize = 1035;

fn stream(
    runtime: &mut InstanceRuntime<Active>,
    source: Range<usize>,
    schedule: &[u32],
    emit: impl FnMut(usize, [f64; 2]),
) {
    let len = source.len();
    let report = run(runtime, source, schedule, || false, emit);
    assert_eq!(report.status, RenderStatus::Complete);
    assert_eq!(report.consumed, len);
    assert_eq!(report.written, len);
}

fn run(
    runtime: &mut InstanceRuntime<Active>,
    source: Range<usize>,
    schedule: &[u32],
    cancelled: impl FnMut() -> bool,
    mut emit: impl FnMut(usize, [f64; 2]),
) -> RenderReport {
    assert_eq!(runtime.active_latency(), Some(super::LatencySamples::ZERO));
    let mix = MIX.resolve(runtime.parameters()).unwrap().index();
    let plan = RenderPlan {
        source: source.clone(),
        max_frames: NonZeroU32::new(MAX_FRAMES).unwrap(),
        latency: runtime.active_latency().unwrap(),
        trim_latency: true,
        tail_limit: 0,
    };
    let mut scratch = [[0.; MAX_FRAMES as usize]; 2];
    let report = plan
        .run(schedule, cancelled, |block| {
            let [left, right] = &mut scratch;
            for (i, frame) in block.input.clone().enumerate() {
                left[i] = f64::from(u8::try_from(frame % 31).unwrap() + 1) / 512.;
                right[i] = if frame == RISE - 1 { -1. } else { -0.025 };
            }
            let mut points = [ParameterEvent::set(0, mix, ParameterEventValue::Float(0.)); 2];
            let mut count = 0;
            for point in block.ramp(RISE..=RISE + 64, Ramp::Plain(mix), |frame| {
                f64::from(u32::try_from(frame - RISE).unwrap()) / 64.
            }) {
                points[count] = point;
                count += 1;
            }
            let events = ParameterEvents::new(&points[..count], block.frames, 2).unwrap();
            let context =
                ProcessContext::new(ProcessMode::Offline, &TransportSnapshot::UNKNOWN, events);
            let n = block.frames as usize;
            runtime.process_stereo_in_place(context, &mut [&mut left[..n], &mut right[..n]])?;
            for (i, position) in (block.skip..n).zip(block.output.clone()) {
                emit(source.start + position, [left[i], right[i]]);
            }
            Ok::<_, chassis_runtime::runtime::InstanceProcessError>(runtime.active_tail().unwrap())
        })
        .unwrap();
    assert_eq!(runtime.active_tail(), Some(super::TailLength::ZERO));
    assert_eq!(report.drained, 0);
    report
}

fn selection(
    insert: &mut InstanceRuntime<Active>,
    mut cancelled: impl FnMut() -> bool,
    emit: impl FnMut(usize, [f64; 2]),
) -> (RenderReport, Option<RenderReport>) {
    let replay = run(insert, 0..SELECTION.start, &[], &mut cancelled, |_, _| {});
    if replay.status != RenderStatus::Complete {
        return (replay, None);
    }
    assert_eq!(replay.consumed, SELECTION.start);
    assert_eq!(replay.written, SELECTION.start);
    let selected = run(insert, SELECTION, &[1, 17, 31], cancelled, emit);
    (replay, Some(selected))
}

#[allow(clippy::float_cmp, reason = "replay must match each continuous sample")]
pub(super) fn verify() {
    let mut selected = Vec::with_capacity(SELECTION.len());
    let (_, selected_report) = selection(
        &mut prepared(),
        || false,
        |frame, pair| {
            assert_eq!(frame, SELECTION.start + selected.len());
            selected.push(pair);
        },
    );
    let report = selected_report.unwrap();
    assert_eq!(report.status, RenderStatus::Complete);
    assert_eq!(report.written, SELECTION.len());
    assert_eq!(selected.len(), SELECTION.len());

    // The continuous pass crosses both selection boundaries. This dyadic ramp
    // matches exactly here; fractional slopes can round differently per block.
    let mut checked = 0;
    stream(&mut prepared(), 0..1200, &[13, 27], |frame, pair| {
        if SELECTION.contains(&frame) {
            assert_eq!(pair, selected[frame - SELECTION.start], "frame {frame}");
            checked += 1;
        }
    });
    assert_eq!(checked, selected.len());

    // Same mix anchor, but no detector history from the earlier right-channel peak.
    stream(&mut prepared(), SELECTION, &[1, 17, 31], |frame, pair| {
        if frame == SELECTION.start {
            assert_ne!(pair[0].to_bits(), selected[0][0].to_bits());
        }
    });
    println!(
        "Range {SELECTION:?}: {checked} stereo frames match continuous playback; cold start differs."
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(blocks: usize) -> impl FnMut() -> bool {
        let mut allowed = 0..blocks;
        move || allowed.next().is_none()
    }

    #[test]
    fn interrupted_replay_never_reaches_selection_sink() {
        let (report, selected) = selection(&mut prepared(), after(16), |_, _| {
            panic!("unexpected selection")
        });
        assert_eq!(report.status, RenderStatus::Cancelled);
        assert!(selected.is_none());
        assert_eq!(report.consumed, 1024);
        assert_eq!(report.written, 1024);
    }

    #[test]
    fn resume_inside_ramp_preserves_prefix_and_detector_history() {
        let mut expected = Vec::new();
        stream(&mut prepared(), 0..1200, &[13, 27], |frame, pair| {
            if SELECTION.contains(&frame) {
                expected.push((frame, pair));
            }
        });

        let mut insert = prepared();
        let mut actual = Vec::new();
        let replay_blocks = SELECTION.start.div_ceil(MAX_FRAMES as usize);
        let (_, selected) = selection(&mut insert, after(replay_blocks + 2), |frame, pair| {
            actual.push((frame, pair));
        });
        let report = selected.unwrap();
        assert_eq!(report.status, RenderStatus::Cancelled);
        assert_eq!(report.consumed, 18);
        assert_eq!(report.written, 18);
        assert_eq!(actual, expected[..18]);

        // Only this still-active, zero-latency, tail-free insert can use
        // the written count directly as an input offset here.
        let next = SELECTION.start + report.written;
        assert!((RISE..RISE + 64).contains(&next));
        stream(&mut insert, next..SELECTION.end, &[7, 19], |frame, pair| {
            actual.push((frame, pair));
        });
        assert_eq!(actual, expected);
    }
}
