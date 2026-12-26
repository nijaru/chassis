//! Caller-owned hard switches, not a replacement or a crossfade.
use super::{DELAY, HeapProbe, LENGTH, MAX_FRAMES, RATE, SEEK, fixed, input, prepared};
use crate::{Active, MIX, ParameterEventValue, context};
use chassis_runtime::{
    composition::{CompensationError, StereoCompensation},
    runtime::{InstanceRuntime, LatencySamples},
};

const SWITCH: std::ops::Range<usize> = 48..84;
const CAPACITY: usize = MAX_FRAMES as usize;

fn source() -> [[f64; LENGTH]; 2] {
    let mut samples = input();
    // The first path must track this attack while only the second is audible.
    samples[0][61] = 2.;
    samples[1][LENGTH - 1] = -0.7;
    samples
}

fn wet() -> InstanceRuntime<Active> {
    let mut insert = prepared();
    let mix = MIX.resolve(insert.parameters()).unwrap().index();
    insert
        .parameters_mut()
        .set_event_value(mix, ParameterEventValue::Float(1.))
        .unwrap();
    insert
}

// The slow path includes a fixed input delay. The fast path compensates
// *after* compression. Both receive the same source positions.
struct Pair {
    latency: usize,
    fast: InstanceRuntime<Active>,
    slow: InstanceRuntime<Active>,
    input_delay: StereoCompensation<f64>,
    alignment: StereoCompensation<f64>,
    slow_alignment: StereoCompensation<f64>,
}

impl Pair {
    fn prepare(target: LatencySamples) -> Result<Self, CompensationError> {
        let intrinsic = LatencySamples::new(u32::try_from(DELAY).unwrap());
        Ok(Self {
            latency: target.get() as usize,
            input_delay: StereoCompensation::new(LatencySamples::ZERO, intrinsic)?,
            alignment: StereoCompensation::new(LatencySamples::ZERO, target)?,
            slow_alignment: StereoCompensation::new(intrinsic, target)?,
            fast: wet(),
            slow: wet(),
        })
    }

    fn block(&mut self, start: usize, audio: &mut [[f64; 2]]) {
        let frames = audio.len();
        let mut a = [[0.; CAPACITY]; 2];
        let mut b = [[0.; CAPACITY]; 2];
        for (i, &frame) in audio.iter().enumerate() {
            [a[0][i], a[1][i]] = frame;
            [b[0][i], b[1][i]] = self.input_delay.process_frame(frame.map(|s| 2. * s));
        }
        for (processor, scratch) in [(&mut self.fast, &mut a), (&mut self.slow, &mut b)] {
            processor
                .process_stereo_in_place(
                    context(u32::try_from(frames).unwrap(), &[]),
                    &mut scratch.each_mut().map(|plane| &mut plane[..frames]),
                )
                .unwrap();
        }
        for (i, frame) in audio.iter_mut().enumerate() {
            let fast = self.alignment.process_frame([a[0][i], a[1][i]]);
            let slow = self.slow_alignment.process_frame([b[0][i], b[1][i]]);
            *frame = if (start + i)
                .checked_sub(self.latency)
                .is_some_and(|t| SWITCH.contains(&t))
            {
                slow
            } else {
                fast
            };
        }
    }
}

fn switched(schedule: &[usize], stale: bool) -> [[f64; 2]; LENGTH - SEEK] {
    let target = LatencySamples::new(u32::try_from(DELAY).unwrap());
    let mut pair = Pair::prepare(target).unwrap();
    if stale {
        pair.alignment =
            StereoCompensation::new(LatencySamples::ZERO, LatencySamples::new(target.get() - 1))
                .unwrap();
    }
    let [left, right] = source();
    let mut raw = [[0.; 2]; LENGTH + DELAY];
    for i in 0..LENGTH {
        raw[i] = [left[i], right[i]];
    }
    // Replay through the seek point, then present only the selected range.
    // A candidate exceeding the agreed latency must not displace live history.
    let mut start = 0;
    for stop in [SEEK + DELAY, raw.len()] {
        if start != 0 {
            let replacement = Pair::prepare(LatencySamples::new(target.get() - 1))
                .map(|candidate| pair = candidate);
            assert!(matches!(
                replacement,
                Err(CompensationError::TargetTooEarly)
            ));
            assert_eq!(pair.latency, DELAY);
        }
        for &size in schedule.iter().cycle() {
            let end = (start + size).min(stop);
            let probe = HeapProbe::start();
            pair.block(start, &mut raw[start..end]);
            probe.assert_empty();
            start = end;
            if start == stop {
                break;
            }
        }
    }
    pair.fast.deactivate().unwrap();
    pair.slow.deactivate().unwrap();
    raw[SEEK + DELAY..].try_into().unwrap()
}

#[test]
#[allow(clippy::float_cmp, reason = "distinguish stale or cold history")]
fn warm_switch_matches_continuous_paths_through_drain() {
    let [left, right] = source();
    let reference = |drive: f64| {
        let mut detector = fixed(RATE).unwrap();
        std::array::from_fn::<_, LENGTH, _>(|i| {
            detector.process_stereo([drive * left[i], drive * right[i]])
        })
    };
    let a = reference(1.);
    let b = reference(2.);
    let expected: [_; LENGTH - SEEK] = std::array::from_fn(|i| {
        let t = SEEK + i;
        if SWITCH.contains(&t) { b[t] } else { a[t] }
    });
    for schedule in [&[1][..], &[64], &[7, 19, 3, 29]] {
        assert_eq!(switched(schedule, false), expected);
    }
    let stale = switched(&[64], true);
    assert_ne!(stale[SWITCH.end - SEEK], expected[SWITCH.end - SEEK]);
    let mut cold = fixed(RATE).unwrap();
    let t = SWITCH.start;
    assert_ne!(cold.process_stereo([2. * left[t], 2. * right[t]]), b[t]);
}
