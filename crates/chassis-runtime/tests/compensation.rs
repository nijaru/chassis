//! Fixed compensation on caller-owned stereo streams, independent of publication.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_runtime::{
    composition::{CompensationError, StereoCompensation},
    runtime::{LatencySamples, TailLength},
};
use heap::HeapProbe;

fn prepared() -> StereoCompensation<f64> {
    StereoCompensation::new(LatencySamples::new(2), LatencySamples::new(5)).unwrap()
}

#[test]
fn timing_is_additional_and_cannot_wrap() {
    assert!(matches!(
        StereoCompensation::<f32>::new(LatencySamples::new(2), LatencySamples::new(1)),
        Err(CompensationError::TargetTooEarly)
    ));
    let delay = prepared();
    assert_eq!(delay.delay(), LatencySamples::new(3));
    for (tail, expected) in [
        (TailLength::ZERO, TailLength::FiniteSamples(3)),
        (TailLength::FiniteSamples(7), TailLength::FiniteSamples(10)),
        (
            TailLength::FiniteSamples(u64::MAX - 3),
            TailLength::FiniteSamples(u64::MAX),
        ),
        (
            TailLength::FiniteSamples(u64::MAX - 2),
            TailLength::Infinite,
        ),
        (TailLength::Infinite, TailLength::Infinite),
    ] {
        assert_eq!(delay.compensated_tail(tail), expected);
    }
}

#[test]
#[allow(clippy::float_cmp, reason = "exact delay copies and zero padding")]
fn frame_and_block_paths_share_one_history_without_heap_operations() {
    let mut delay = prepared();
    let mut left = [2., 3., 4., 5., 6., 7., 8.];
    let mut right = [-2., 0., 0., 0., 0., -7., 0.];
    let mut out_l = [f64::NAN; 3];
    let mut out_r = [f64::NAN; 3];
    let probe = HeapProbe::start();
    assert_eq!(delay.process_frame([1., 0.]), [0.; 2]);
    delay.process_in_place([&mut [], &mut []]).unwrap();
    delay.process_in_place([&mut left, &mut right]).unwrap();
    delay
        .process([&[0.; 3], &[0.; 3]], [&mut out_l, &mut out_r])
        .unwrap();
    delay.process_frame([1., 1.]);
    delay.reset();
    for _ in 0..3 {
        assert_eq!(delay.process_frame([0.; 2]), [0.; 2]);
    }
    probe.assert_empty();
    assert_eq!(left, [0., 0., 1., 2., 3., 4., 5.]);
    assert_eq!(right, [0., 0., 0., -2., 0., 0., 0.]);
    assert_eq!(out_l, [6., 7., 8.]);
    assert_eq!(out_r, [0., -7., 0.]);
}

#[test]
#[allow(clippy::float_cmp, reason = "exact delay copies and zero padding")]
fn rejection_does_not_advance_the_cursor_or_write_any_plane() {
    let mut delay = prepared();
    delay.process_frame([1., -1.]);
    let mut left = [3., 4.];
    let mut right = [-3., -4.];
    let probe = HeapProbe::start();
    let mismatch = Err(CompensationError::LengthMismatch);
    assert_eq!(
        delay.process_in_place([&mut left, &mut right[..1]]),
        mismatch
    );
    for lengths in [[1, 2, 2, 2], [2, 1, 2, 2], [2, 2, 1, 2], [2, 2, 2, 1]] {
        let [a, b, c, d] = lengths;
        assert_eq!(
            delay.process(
                [&[5.; 2][..a], &[6.; 2][..b]],
                [&mut left[..c], &mut right[..d]]
            ),
            mismatch
        );
    }
    assert_eq!(delay.process_frame([0.; 2]), [0.; 2]);
    assert_eq!(delay.process_frame([0.; 2]), [0.; 2]);
    assert_eq!(delay.process_frame([0.; 2]), [1., -1.]);
    probe.assert_empty();
    assert_eq!(left, [3., 4.]);
    assert_eq!(right, [-3., -4.]);
}

#[test]
#[allow(clippy::float_cmp, reason = "exact delay copies and zero padding")]
fn equal_latencies_preserve_bits_without_history_storage() {
    let latency = LatencySamples::new(41);
    let x = [f32::from_bits(0x7fc0_0012), -0.];
    let mut l = x;
    let mut r = x;
    let probe = HeapProbe::start();
    let mut delay = StereoCompensation::new(latency, latency).unwrap();
    delay.process_in_place([&mut l, &mut r]).unwrap();
    assert_eq!(l.map(f32::to_bits), x.map(f32::to_bits));
    delay.reset();
    delay.process([&x, &[2.; 2]], [&mut l, &mut r]).unwrap();
    probe.assert_empty();
    assert_eq!(delay.delay(), LatencySamples::ZERO);
    assert_eq!(l.map(f32::to_bits), x.map(f32::to_bits));
    assert_eq!(r, [2.; 2]);
}
