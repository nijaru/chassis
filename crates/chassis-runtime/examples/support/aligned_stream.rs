//! Compare the same pure delays under offline and device-sized partitions.
use super::{
    heap,
    source_tails::{MAX, activate},
    stereo::{Delay, DelayProcessor, context},
};
use chassis_dsp::meter::DifferenceMeter;
use chassis_runtime::{
    automation::{ParameterEvent, ParameterEventValue},
    composition::StereoCompensation,
    parameters::ParameterValue,
    process::ProcessMode,
    render::{RenderPlan, RenderStatus},
    runtime::{InstanceRuntime, TailLength},
};

const A: [f64; 10] = [1., 0., 0., 2., 4., 6., 8., 0., 2., 4.];
const B: [f64; 7] = [10., 20., 30., 0., -1., 2., 3.];
// B starts at 3. A's gain halves at 4, before its delay.
const EXPECTED: [f64; 10] = [1., 0., 0., 12., 22., 33., 4., -1., 3., 5.];

fn delayed(samples: usize) -> InstanceRuntime<DelayProcessor> {
    activate(Delay::pure(samples))
}

fn offline(
    plan: &RenderPlan,
    output: &mut [f64],
    mut process: impl FnMut(usize, &mut [f64]) -> TailLength,
) {
    let report = plan
        .run(
            &[4, 5],
            || false,
            |block| {
                let mut scratch = [0.; MAX];
                let samples = &mut scratch[..block.frames as usize];
                let tail = process(block.input.start, samples);
                output[block.output.clone()].copy_from_slice(&samples[block.skip..]);
                Ok::<_, ()>(tail)
            },
        )
        .unwrap();
    assert_eq!(report.status, RenderStatus::Complete);
    assert_eq!(
        (report.consumed, report.written, report.drained),
        (output.len(), output.len(), plan.tail_limit)
    );
}

enum Pass<'a> {
    Render(&'a mut [f64]),
    Compare(&'a [f64], usize),
}

fn run(pass: Pass<'_>) {
    let (mode, end) = match &pass {
        Pass::Render(output) => (ProcessMode::Offline, output.len()),
        Pass::Compare(reference, _) => (ProcessMode::Realtime, reference.len()),
    };
    let mut fast = delayed(1);
    let mut slow = delayed(3);
    let gain = fast.schema().parameter_index("gain").unwrap();
    // These fixtures have known, unequal fixed delays. Compensate the faster
    // signal after its processor, not by moving the source or its edits.
    let latency = slow.active_latency().unwrap();
    let mut compensation =
        StereoCompensation::new(fast.active_latency().unwrap(), latency).unwrap();
    let max_frames = fast
        .active_config()
        .unwrap()
        .process()
        .max_frames()
        .min(slow.active_config().unwrap().process().max_frames());
    let delay = latency.get() as usize;
    // Use the same block adapter from both schedulers. These two pure
    // delays have identical post-alignment tails, including compensation.
    let mut process = |start: usize, dest: &mut [f64]| {
        let frames = u32::try_from(dest.len()).unwrap();
        let mut a = [0.; MAX];
        let mut b = [0.; MAX];
        for (i, frame) in (start..start + dest.len())
            .take_while(|&n| n < end)
            .enumerate()
        {
            a[i] = A[frame];
            if frame >= 3 {
                b[i] = B[frame - 3];
            }
        }
        let event = (start..end.min(start + dest.len())).contains(&4).then(|| {
            ParameterEvent::set(
                u32::try_from(4 - start).unwrap(),
                gain,
                ParameterEventValue::Float(0.5),
            )
        });
        let empty = context(mode, frames, &[]);
        let mut left = [a; 2];
        let mut right = [b; 2];
        let mut planes = left.each_mut().map(|c| &mut c[..dest.len()]);
        fast.process_stereo_in_place(context(mode, frames, event.as_slice()), &mut planes)
            .unwrap();
        compensation.process_in_place(planes).unwrap();
        slow.process_stereo_in_place(empty, &mut right.each_mut().map(|c| &mut c[..dest.len()]))
            .unwrap();
        for (i, sample) in dest.iter_mut().enumerate() {
            *sample = left[0][i] + right[0][i];
        }
        let tail = compensation.compensated_tail(fast.active_tail().unwrap());
        assert_eq!(slow.active_tail(), Some(tail));
        tail
    };
    match pass {
        Pass::Render(output) => offline(
            &RenderPlan {
                source: 0..end,
                max_frames,
                latency,
                trim_latency: true,
                tail_limit: delay,
            },
            output,
            process,
        ),
        Pass::Compare(reference, frames) => {
            let mut meter = DifferenceMeter::new();
            let mut compared = 0;
            let probe = heap::HeapProbe::start();
            // The scheduler owns alignment. Calls can cross either the end of
            // the leading delay or the end of the source.
            for start in (0..end + delay).step_by(frames) {
                let mut scratch = [0.; MAX];
                let chunk = &mut scratch[..frames.min(end + delay - start)];
                assert_eq!(process(start, chunk), TailLength::FiniteSamples(3));
                let skip = delay.saturating_sub(start).min(chunk.len());
                assert!(chunk[..skip].iter().all(|&sample| sample == 0.));
                let aligned = &chunk[skip..];
                let expected = &reference[compared..compared + aligned.len()];
                meter.observe(expected, aligned).unwrap();
                assert_eq!(aligned, expected);
                compared += aligned.len();
            }
            assert_eq!(compared, reference.len());
            assert_eq!(meter.reading().peak_index, None);
            probe.assert_empty();
        }
    }
    assert_eq!(
        fast.parameters().get("gain"),
        Some(&ParameterValue::Float(0.5))
    );
    assert_eq!(
        slow.parameters().get("gain"),
        Some(&ParameterValue::Float(1.0))
    );
    for instance in [&mut fast, &mut slow] {
        instance.deactivate().unwrap();
    }
}

#[test]
fn streaming_is_heap_free_and_matches_offline_and_preview() {
    let mut full = [0.; A.len()];
    run(Pass::Render(&mut full));
    assert_eq!(full.map(f64::to_bits), EXPECTED.map(f64::to_bits));
    for frames in [1, 3, 4] {
        run(Pass::Compare(&full, frames));
    }
    // Replay from the same origin, then keep the requested overlap.
    let mut preview = [0.; 8];
    run(Pass::Render(&mut preview));
    assert_eq!(&preview[3..], &full[3..8]);
}
