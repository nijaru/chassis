//! Two independent PCM sources, one clock. The caller owns placement and summing.

#[cfg(test)]
#[path = "../../test-support/heap.rs"]
mod heap;
#[path = "support/source_tails.rs"]
mod source_tails;
#[path = "support/stereo.rs"]
mod stereo;

use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::{ParameterEvent, ParameterEventValue},
    composition::{SerialChain, StereoStage},
    parameters::ParameterValue,
    process::{ProcessConfig, ProcessMode},
    render::{RenderPlan, RenderStatus},
    runtime::{BoundComponent, InstanceRuntime, TailLength},
};
use std::num::NonZeroU32;
use stereo::{Delay, DelayProcessor, context};

const MAX: usize = 8;
const A: [f64; 10] = [1., 0., 0., 2., 4., 6., 8., 0., 2., 4.];
const B: [f64; 7] = [10., 20., 30., 0., -1., 2., 3.];
// B starts at 3. A's gain halves at 4, before its delay.
const EXPECTED: [f64; 10] = [1., 0., 0., 12., 22., 33., 4., -1., 3., 5.];

fn delayed(samples: usize) -> InstanceRuntime<DelayProcessor> {
    activate(Delay::pure(samples))
}

fn activate(delay: Delay) -> InstanceRuntime<DelayProcessor> {
    let effect = BoundComponent::new(delay).unwrap();
    let mut instance = effect.instantiate();
    let config = ProcessConfig::new(
        48_000.0,
        None,
        NonZeroU32::new(u32::try_from(MAX).unwrap()).unwrap(),
        1,
    )
    .unwrap();
    instance
        .activate(&effect, config, DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    instance
}

fn offline(
    plan: &RenderPlan,
    mut process: impl FnMut(usize, &mut [f64]) -> TailLength,
) -> Vec<f64> {
    let mut output = vec![0.; plan.source.len()];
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
    output
}

fn run(mode: ProcessMode, end: usize) -> Vec<f64> {
    let mut fast = delayed(1);
    let mut slow = delayed(3);
    let gain = fast.schema().parameter_index("gain").unwrap();
    // These fixtures have known, unequal fixed delays. Compensate the faster
    // signal after its processor, not by moving the source or its edits.
    let latency = slow.active_latency().unwrap();
    let mut compensation = delayed((latency.get() - fast.active_latency().unwrap().get()) as usize);
    let mut branch =
        SerialChain::new([&mut fast as &mut dyn StereoStage<f64>, &mut compensation]).unwrap();
    assert_eq!(branch.latency().unwrap(), latency);
    let max_frames = branch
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
        branch
            .process(
                frames,
                &[context(mode, frames, event.as_slice()), empty],
                &mut left.each_mut().map(|c| &mut c[..dest.len()]),
            )
            .unwrap();
        slow.process_stereo_in_place(empty, &mut right.each_mut().map(|c| &mut c[..dest.len()]))
            .unwrap();
        for (i, sample) in dest.iter_mut().enumerate() {
            *sample = left[0][i] + right[0][i];
        }
        let tail = branch.tail().unwrap();
        assert_eq!(slow.active_tail(), Some(tail));
        tail
    };
    let output = if mode == ProcessMode::Offline {
        offline(
            &RenderPlan {
                source: 0..end,
                max_frames,
                latency,
                trim_latency: true,
                tail_limit: delay,
            },
            process,
        )
    } else {
        let mut output = vec![0.; end + delay];
        // Device-sized calls can span the source end. No render driver here.
        for (i, chunk) in output.chunks_mut(3).enumerate() {
            #[cfg(test)]
            let probe = heap::HeapProbe::start();
            assert_eq!(process(i * 3, chunk), TailLength::FiniteSamples(3));
            #[cfg(test)]
            probe.assert_empty();
        }
        assert_eq!(&output[..delay], &[0.; 3]);

        output.drain(..delay);
        output
    };
    drop(branch);
    assert_eq!(
        fast.parameters().get("gain"),
        Some(&ParameterValue::Float(0.5))
    );
    assert_eq!(
        slow.parameters().get("gain"),
        Some(&ParameterValue::Float(1.0))
    );
    for instance in [&mut fast, &mut compensation, &mut slow] {
        instance.deactivate().unwrap();
    }
    output
}

fn main() {
    let full = run(ProcessMode::Offline, A.len());
    assert_eq!(full, EXPECTED);
    assert_eq!(run(ProcessMode::Realtime, A.len()), full);
    // Replay from the same origin, then keep the requested overlap.
    assert_eq!(&run(ProcessMode::Offline, 8)[3..], &full[3..8]);
    source_tails::verify();
    println!("Aligned streaming, finite tails and previews match the reference.");
}

#[test]
fn independent_inputs_match() {
    main();
}
