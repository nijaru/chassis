//! Render a selection by replaying the source on the same zero-latency, tail-free insert.

use super::{
    Active, MAX_FRAMES, MIX, ParameterEvent, ParameterEventValue, ParameterEvents, ProcessContext,
    ProcessMode, TransportSnapshot, prepared,
};
use chassis_runtime::{
    render::{Ramp, RenderPlan, RenderStatus},
    runtime::InstanceRuntime,
};
use std::{num::NonZeroU32, ops::Range};

const SELECTION: Range<usize> = 1061..1151;
const RISE: usize = 1035;

fn stream(
    runtime: &mut InstanceRuntime<Active>,
    source: Range<usize>,
    schedule: &[u32],
    mut emit: impl FnMut(usize, [f64; 2]),
) {
    let mix = runtime.parameters().index(MIX).unwrap();
    let plan = RenderPlan {
        source: source.clone(),
        max_frames: NonZeroU32::new(MAX_FRAMES).unwrap(),
        latency: runtime.active_latency().unwrap(),
        trim_latency: true,
        tail_limit: 0,
    };
    let mut scratch = [[0.; MAX_FRAMES as usize]; 2];
    let report = plan
        .run(
            schedule,
            || false,
            |block| {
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
                Ok::<_, chassis_runtime::runtime::InstanceProcessError>(
                    runtime.active_tail().unwrap(),
                )
            },
        )
        .unwrap();
    assert_eq!(report.status, RenderStatus::Complete);
    assert_eq!(report.written, source.len());
}

pub(super) fn verify() {
    let mut insert = prepared();
    stream(&mut insert, 0..SELECTION.start, &[], |_, _| {});
    let mut selected = Vec::with_capacity(SELECTION.len());
    stream(&mut insert, SELECTION, &[1, 17, 31], |frame, pair| {
        assert_eq!(frame, SELECTION.start + selected.len());
        selected.push(pair);
    });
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
