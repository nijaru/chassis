//! Route source-frame steps without splitting the caller's audio block.
use super::{Failure, Gain, LENGTH, MAX, Path, compressor, input, prepare};
use chassis_runtime::{
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents},
    process::{ProcessContext, ProcessMode},
    runtime::Process,
    transport::TransportSnapshot,
};

pub(super) const CAPACITY: usize = 12;

#[derive(Clone, Copy)]
pub(super) enum Step {
    Threshold(f64),
    Gain(f64),
}

pub(super) fn take_before<'a>(
    pending: &mut &'a [(usize, Step)],
    end: usize,
) -> &'a [(usize, Step)] {
    let (block, rest) = pending.split_at(pending.partition_point(|(frame, _)| *frame < end));
    *pending = rest;
    block
}

impl<P: Process<f64>> Path<P> {
    // The caller supplies just the points belonging to [start, start + n).
    pub(super) fn routed(
        &mut self,
        mode: ProcessMode,
        start: usize,
        edits: &[(usize, Step)],
        left: &mut [f64],
        right: &mut [f64],
    ) -> Result<(), Failure> {
        if self.failed {
            return Err(Failure::Failed);
        }
        if edits.len() > CAPACITY {
            return Err(Failure::Capacity);
        }
        let mut thresholds = [(0, 0.); CAPACITY];
        let mut gains =
            [ParameterEvent::set(0, self.gain_index, ParameterEventValue::Float(0.)); CAPACITY];
        let (mut nt, mut ng) = (0, 0);
        let mut previous = start;
        let descriptor = self.stage.parameters().descriptor(self.gain_index).unwrap();
        for &(frame, step) in edits {
            if frame < previous || frame - start >= left.len() {
                return Err(Failure::Timing);
            }
            previous = frame;
            let offset = frame - start;
            match step {
                Step::Threshold(db) => {
                    thresholds[nt] = (offset, db);
                    nt += 1;
                }
                Step::Gain(value) => {
                    let value = ParameterEventValue::Float(value);
                    descriptor
                        .validate_event_value(&value)
                        .map_err(|_| Failure::GainValue)?;
                    gains[ng] = ParameterEvent::set(
                        offset.try_into().map_err(|_| Failure::Shape)?,
                        self.gain_index,
                        value,
                    );
                    ng += 1;
                }
            }
        }
        let events = ParameterEvents::new(
            &gains[..ng],
            left.len().try_into().map_err(|_| Failure::Shape)?,
            CAPACITY.try_into().unwrap(),
        )
        .map_err(|_| Failure::Timing)?;
        self.process(
            left,
            right,
            &thresholds[..nt],
            ProcessContext::new(mode, &TransportSnapshot::UNKNOWN, events),
        )
    }
}

// Exactly one full budget in the first 64 frames. Include both sides of
// the block boundary and a final setting detectable after reset.
const EDITS: &[(usize, Step)] = &[
    (0, Step::Gain(0.75)),
    (0, Step::Threshold(-24.)),
    (16, Step::Threshold(-36.)),
    (16, Step::Gain(0.25)),
    (16, Step::Threshold(-72.)),
    (16, Step::Gain(0.5)),
    (17, Step::Gain(0.125)),
    (41, Step::Threshold(-46.)),
    (63, Step::Gain(0.25)),
    (63, Step::Threshold(-50.)),
    (63, Step::Gain(1.)),
    (63, Step::Threshold(-80.)),
    (64, Step::Threshold(-20.)),
    (64, Step::Gain(0.5)),
    (116, Step::Gain(0.75)),
    (116, Step::Threshold(-60.)),
];

pub(super) fn verify(mode: ProcessMode, block: usize) {
    let mut path = prepare(Gain);
    let mut direct = compressor();
    let mut pending = EDITS;
    for start in (0..LENGTH).step_by(block) {
        let end = (start + block).min(LENGTH);
        let n = end - start;
        let mut left = [0.; MAX];
        let mut right = [0.; MAX];
        for i in 0..n {
            [left[i], right[i]] = input(start + i);
        }
        let edits = take_before(&mut pending, end);
        #[cfg(test)]
        let probe = super::heap::HeapProbe::start();
        path.routed(mode, start, edits, &mut left[..n], &mut right[..n])
            .unwrap();
        #[cfg(test)]
        probe.assert_empty();
        // Independent effective settings: last step for each destination wins.
        for i in start..end {
            let (threshold, gain) = match i {
                0..=15 => (-24., 0.75),
                16 => (-72., 0.5),
                17..=40 => (-72., 0.125),
                41..=62 => (-46., 0.125),
                63 => (-80., 1.),
                64..=115 => (-20., 0.5),
                _ => (-60., 0.75),
            };
            direct.set_threshold_db(threshold).unwrap();
            let expected = direct
                .process_stereo(input(i))
                .map(|x| (x * gain).to_bits());
            assert_eq!(
                [left[i - start], right[i - start]].map(f64::to_bits),
                expected,
                "frame {i}"
            );
            if i + 1 == end {
                assert_eq!(
                    path.stage.parameters().get_event_value(path.gain_index),
                    Some(ParameterEventValue::Float(gain))
                );
            }
        }
    }
    path.reset().unwrap();
    direct.reset();
    let mut l = [0.01];
    let mut r = [-0.005];
    path.routed(mode, LENGTH, &[], &mut l, &mut r).unwrap();
    assert_eq!(
        [l[0], r[0]].map(f64::to_bits),
        direct
            .process_stereo(input(1))
            .map(|x| (x * 0.75).to_bits())
    );
    path.stage.deactivate().unwrap();
}

#[cfg(test)]
mod tests {
    use super::super::heap::HeapProbe;
    use super::*;
    use ProcessMode::Realtime;
    use Step::{Gain as G, Threshold as T};
    use chassis_dsp::dynamics::CompressorError;

    #[test]
    fn equal_time_steps_keep_destination_order() {
        for mode in [Realtime, ProcessMode::Offline] {
            for block in [1, 16, 17, 31, MAX] {
                verify(mode, block);
            }
        }
    }

    #[test]
    fn rejected_streams_preserve_audio_and_both_processors() {
        let mut path = prepare(Gain);
        let mut direct = compressor();
        path.routed(Realtime, 0, &[], &mut [0.05], &mut [-1.])
            .unwrap();
        direct.process_stereo(input(0));
        let cases: &[(&[(usize, Step)], Failure)] = &[
            (&[(1, G(0.5)); CAPACITY + 1], Failure::Capacity),
            (&[(2, G(0.5)), (1, T(-80.))], Failure::Timing),
            (&[(0, T(-80.))], Failure::Timing),
            (&[(3, G(0.5))], Failure::Timing),
            (&[(1, T(-80.)), (2, G(2.))], Failure::GainValue),
            (
                &[(1, G(0.5)), (1, T(-80.)), (2, T(f64::NAN)), (2, T(-20.))],
                Failure::Threshold(CompressorError::Threshold),
            ),
        ];
        let mut left = [1., 0.01];
        let mut right = [-0.5, -0.005];
        let probe = HeapProbe::start();
        for (edits, error) in cases {
            assert_eq!(
                &path
                    .routed(Realtime, 1, edits, &mut left, &mut right)
                    .unwrap_err(),
                error
            );
            assert_eq!(left.map(f64::to_bits), [1., 0.01].map(f64::to_bits));
            assert_eq!(right.map(f64::to_bits), [-0.5, -0.005].map(f64::to_bits));
        }
        let mut l = [0.01];
        let mut r = [-0.005];
        path.routed(Realtime, 1, &[], &mut l, &mut r).unwrap();
        probe.assert_empty();
        assert_eq!(
            [l[0], r[0]].map(f64::to_bits),
            direct.process_stereo(input(1)).map(f64::to_bits)
        );
        path.stage.deactivate().unwrap();
    }
}
