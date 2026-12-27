//! Align dry audio with the managed delay, then average the two branches.
use super::{
    EDIT, LENGTH, MAX, Path, TRIM, compressor, context, input, prepare,
    stereo::{Delay, DelayProcessor},
};
use chassis_runtime::{
    automation::{ParameterEvent, ParameterEventValue},
    composition::StereoCompensation,
    process::ProcessMode,
    runtime::{LatencySamples, TailLength},
};

fn mixed(delay: Delay) -> Path<DelayProcessor> {
    let mut path = prepare(delay);
    let latency = path.stage.active_latency().unwrap();
    path.dry = Some(StereoCompensation::new(LatencySamples::new(0), latency).unwrap());
    path
}

// Both branches report complete, finite tails for this fixture. Detector
// release affects future input but adds no output on silence.
fn drain_frames(path: &Path<DelayProcessor>) -> usize {
    let dry = path
        .dry
        .as_ref()
        .unwrap()
        .compensated_tail(TailLength::ZERO);
    let wet = path.stage.active_tail().unwrap();
    let (TailLength::FiniteSamples(a), TailLength::FiniteSamples(b)) = (dry, wet) else {
        panic!("expected finite branches")
    };
    a.max(b).try_into().unwrap()
}

fn source(i: usize) -> [f64; 2] {
    if i >= LENGTH {
        [0.; 2]
    } else if i == LENGTH - 1 {
        [1., -0.25]
    } else {
        input(i)
    }
}

// Scatter each source frame directly to its destination(s), independently
// of the runtime's ring cursors, block schedule and reported tail.
fn reference(latency: usize, echo: usize) -> Vec<[f64; 2]> {
    let mut out = vec![[0.; 2]; LENGTH + latency + echo + 1];
    let mut detector = compressor();
    for i in 0..LENGTH {
        if i == EDIT {
            detector.set_threshold_db(-46.).unwrap();
        }
        let dry = source(i);
        let wet = detector.process_stereo(dry);
        let gain = if i < TRIM { 1. } else { 0.5 };
        for lane in 0..2 {
            let at = i + latency;
            out[at][lane] += wet[lane] * gain;
            if echo != 0 {
                out[at + echo][lane] += wet[lane] * gain * 0.5;
            }
        }
    }
    for (i, frame) in out[latency..].iter_mut().enumerate() {
        let dry = source(i);
        for lane in 0..2 {
            frame[lane] = f64::midpoint(frame[lane], dry[lane]);
        }
    }
    out
}

pub(super) fn verify(mode: ProcessMode, block: usize, delay: Delay) {
    let expected = reference(delay.latency, delay.echo_after);
    let mut path = mixed(delay);
    let gain = path
        .stage
        .parameters()
        .float_parameter("gain")
        .unwrap()
        .index();
    let mut start = 0;
    let mut limit = LENGTH;
    while start < limit {
        let boundary = if start < EDIT { EDIT } else { limit };
        let end = (start + block).min(boundary);
        let n = end - start;
        let event = (start..end).contains(&TRIM).then(|| {
            ParameterEvent::set(
                (TRIM - start).try_into().unwrap(),
                gain,
                ParameterEventValue::Float(0.5),
            )
        });
        let mut l = [0.; MAX];
        let mut r = [0.; MAX];
        for i in 0..n {
            [l[i], r[i]] = source(start + i);
        }
        #[cfg(test)]
        let probe = super::heap::HeapProbe::start();
        path.process(
            &mut l[..n],
            &mut r[..n],
            (start == EDIT).then_some(-46.),
            context(mode, n, event.as_slice()),
        )
        .unwrap();
        if end == LENGTH {
            limit += drain_frames(&path) + 1; // One extra silent guard frame.
            assert_eq!(limit, expected.len());
        }
        #[cfg(test)]
        probe.assert_empty();
        for i in 0..n {
            assert_eq!(
                [l[i], r[i]].map(f64::to_bits),
                expected[start + i].map(f64::to_bits),
                "frame {}",
                start + i
            );
        }
        start = end;
    }
    path.stage.deactivate().unwrap();
}

#[cfg(test)]
mod tests {
    use super::super::{Failure, heap::HeapProbe};
    use super::*;
    use ProcessMode::{Offline, Realtime};
    use chassis_runtime::runtime::InstanceProcessError;

    fn echo() -> Delay {
        Delay {
            latency: 5,
            echo_after: 3,
        }
    }

    #[test]
    fn source_edits_and_final_impulse_survive_alignment() {
        for mode in [Offline, Realtime] {
            for block in [1, 5, 12, 17, MAX] {
                verify(mode, block, Delay::pure(3));
                verify(mode, block, echo());
            }
        }
    }

    #[test]
    fn reset_discards_both_rings() {
        let mut path = mixed(echo());
        let mut l = [0.; 9];
        let mut r = [0.; 9];
        let probe = HeapProbe::start();
        path.process(&mut [1.], &mut [-0.25], None, context(Realtime, 1, &[]))
            .unwrap();
        path.reset().unwrap();
        path.process(&mut l, &mut r, None, context(Realtime, 9, &[]))
            .unwrap();
        probe.assert_empty();
        assert_eq!(l.map(f64::to_bits), [0; 9]);
        assert_eq!(r.map(f64::to_bits), [0; 9]);
        path.stage.deactivate().unwrap();
    }

    #[test]
    fn rejected_wet_block_does_not_consume_pending_dry_audio() {
        let mut path = mixed(echo());
        let gain = path
            .stage
            .parameters()
            .float_parameter("gain")
            .unwrap()
            .index();
        let bad = ParameterEvent::set(0, gain, ParameterEventValue::Float(2.));
        let mut l = [0.25];
        let mut r = [-0.5];
        let probe = HeapProbe::start();
        assert_eq!(
            path.process(&mut l, &mut r, None, context(Realtime, 2, &[])),
            Err(Failure::Shape)
        );
        // Queue five distinct dry frames so even a single extra advance is visible.
        path.process(
            &mut [1., 2., 3., 4., 5.],
            &mut [-1.; 5],
            None,
            context(Realtime, 5, &[]),
        )
        .unwrap();
        assert!(matches!(
            path.process(&mut l, &mut r, None, context(Realtime, 1, &[bad])),
            Err(Failure::Stage(InstanceProcessError::InvalidBlock(_)))
        ));
        assert_eq!(path.reset(), Err(Failure::Failed));
        assert_eq!(
            path.process(&mut l, &mut r, None, context(Realtime, 1, &[])),
            Err(Failure::Failed)
        );
        // Inspect the retired ring directly, never process the failed path again.
        let dry = path.dry.as_mut().unwrap();
        for x in [1., 2., 3., 4., 5.] {
            assert_eq!(
                dry.process_frame([0.; 2]).map(f64::to_bits),
                [x, -1.].map(f64::to_bits)
            );
        }
        probe.assert_empty();
        assert_eq!(
            [l[0], r[0]].map(f64::to_bits),
            [0.25, -0.5].map(f64::to_bits)
        );
        path.stage.deactivate().unwrap();
    }
}
