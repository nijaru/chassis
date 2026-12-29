//! Compare a delay line with positions in the original input, not another ring.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::delay::DelayLine;
use heap::HeapProbe;

#[test]
fn trailing_silence_matches_explicit_frames_even_beyond_drain() {
    let source = [[1, -1], [2, -2], [3, -3], [4, -4]];
    for d in [0, 1, 3, 7] {
        let mut line = DelayLine::new(d).unwrap();
        let mut reference = DelayLine::new(d).unwrap();
        let guard = HeapProbe::start();
        for len in 0..=source.len() {
            for silent in (0..=d + 1).chain([usize::MAX]) {
                reference.reset();
                for &frame in &source[..len] {
                    let _ = reference.process_sample(frame);
                }
                for _ in 0..silent.min(d + 1) {
                    let _ = reference.process_sample([0; 2]);
                }
                line.process(&mut [[99; 2]; 9]);
                line.prime_with_trailing_silence(&source[..len], silent);
                for age in 1..=d {
                    assert_eq!(line.tap(age), reference.tap(age));
                }
                for frame in source.into_iter().chain([[0; 2]; 7]) {
                    assert_eq!(line.process_sample(frame), reference.process_sample(frame));
                }
            }
        }
        guard.assert_empty();
    }
}

#[test]
fn priming_replaces_wrapped_history_and_preserves_frame_order() {
    let source: Vec<_> = (1..=257).map(|i| [i, -i]).collect();
    for d in [0, 1, 4, 17] {
        let mut line = DelayLine::new(d).unwrap();
        let probe = HeapProbe::start();
        for start in [257, 1, 0, d, d + 1, 123] {
            line.process(&mut [[99, 99]; 39]);
            line.prime(&source[..start]);
            for n in start..=start + 2 * d {
                let at = |age| {
                    n.checked_sub(age)
                        .and_then(|i| source.get(i))
                        .copied()
                        .unwrap_or_default()
                };
                for age in 1..=d {
                    assert_eq!(line.tap(age), Some(at(age)));
                }
                assert_eq!(line.process_sample(at(0)), at(d));
            }
            line.prime(&source[..start]);
            line.reset();
            for age in 1..=d {
                assert_eq!(line.tap(age), Some([0, 0]));
            }
        }
        probe.assert_empty();
    }
}

#[test]
fn every_tap_tracks_the_input_before_each_advance() {
    let input: Vec<_> = (1..=101).map(f64::from).collect();
    for delay in [0, 1, 2, 3, 7, 16, 37, 128] {
        let mut line = DelayLine::<f64>::new(delay).unwrap();
        let probe = HeapProbe::start();
        assert_eq!(line.delay(), delay);
        for n in 0..input.len() + delay {
            let at = |age| {
                n.checked_sub(age)
                    .and_then(|i| input.get(i))
                    .copied()
                    .unwrap_or(0.)
            };
            assert_eq!(line.tap(0), None);
            assert_eq!(line.tap(delay + 1), None);
            assert_eq!(line.tap(usize::MAX), None);
            for age in 1..=delay {
                assert_eq!(line.tap(age), Some(at(age)));
            }
            assert_eq!(line.process_sample(at(0)).to_bits(), at(delay).to_bits());
        }
        assert_eq!(line.process_sample(0.).to_bits(), 0);
        probe.assert_empty();
    }
}

#[test]
fn packed_frames_preserve_channel_bits_through_wrap_and_drain() {
    let mut signal = [[0_f32; 2]; 41];
    signal[0][1] = -1.;
    signal[3][0] = -0.;
    signal[18] = [0.25, -0.5];
    signal[40][0] = 1.;
    for delay in [0, 1, 5, 17, 43] {
        let mut expected = vec![[0.; 2]; delay];
        expected.extend_from_slice(&signal);
        for size in 1..=expected.len() {
            let mut line = DelayLine::new(delay).unwrap();
            let mut actual = vec![[0.; 2]; expected.len()];
            actual[..signal.len()].copy_from_slice(&signal);
            let probe = HeapProbe::start();
            for block in actual.chunks_mut(size) {
                line.process(&mut []);
                line.process(block);
            }
            for (&a, &b) in actual.iter().zip(&expected) {
                assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits));
            }
            probe.assert_empty();
        }
    }
}

#[test]
fn reset_discards_pending_samples_without_affecting_another_line() {
    let mut left = DelayLine::<f64>::new(3).unwrap();
    left.process(&mut [1., 2., 3., 4.]);
    let mut right = left.clone();
    let probe = HeapProbe::start();
    left.reset();
    assert_eq!(left.tap(1), Some(0.));
    let mut a = [9., 0., 0., 0.];
    let mut b = [0.; 4];
    left.process(&mut a);
    right.process(&mut b);
    assert_eq!(a.map(f64::to_bits), [0., 0., 0., 9.].map(f64::to_bits));
    assert_eq!(b.map(f64::to_bits), [2., 3., 4., 0.].map(f64::to_bits));
    probe.assert_empty();
}

#[test]
fn capacity_overflow_is_rejected_and_zero_delay_needs_no_storage() {
    assert!(DelayLine::<f32>::new(usize::MAX).is_err());
    let probe = HeapProbe::start();
    let mut line = DelayLine::<f64>::new(0).unwrap();
    for value in [-0., f64::MIN, f64::from_bits(1), f64::MAX] {
        assert_eq!(line.process_sample(value).to_bits(), value.to_bits());
    }
    drop(line);
    probe.assert_empty();
}
