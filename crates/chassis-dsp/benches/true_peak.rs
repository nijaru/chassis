//! Mono true-peak observation and stream completion. Pass --verify-only to skip timing.

#[path = "support/phase_layout.rs"]
mod phase_layout;
#[path = "support/reduction.rs"]
mod reduction;
#[path = "support/timing.rs"]
mod timing;

use chassis_dsp::meter::{TruePeakMeter, estimated_true_peak};
use std::{any::type_name, hint::black_box, time::Instant};
use timing::{BLOCKS, FRAMES, ROUNDS, percentiles};

fn check<S: Copy + Into<f64>>(samples: &[S]) -> f64 {
    let expected = estimated_true_peak(samples);
    assert!(expected > 1.26 && expected.is_finite());
    let mut meter = TruePeakMeter::new();
    // 65,536 mod 257 = 1: the final pair straddles the last block boundary.
    for block in BLOCKS.into_iter().chain([257]) {
        let mut reference = TruePeakMeter::new();
        for part in samples.chunks(block) {
            meter.observe(part);
            for &sample in part {
                reference.observe_sample(sample.into());
            }
            assert_eq!(meter.peak().to_bits(), reference.peak().to_bits());
        }
        assert_eq!(meter.peak().to_bits(), 1f64.to_bits());
        assert_eq!(meter.finish_and_reset().to_bits(), expected.to_bits());
        assert_eq!(meter.peak().to_bits(), 0);
        // A zero running peak alone would not reveal stale interpolation history.
        meter.observe(&[0.; 32]);
        assert_eq!(meter.finish_and_reset().to_bits(), 0);
    }
    expected
}

fn measure<S: Copy + Into<f64>>(samples: &[S], expected: f64) {
    for block in BLOCKS {
        reduction::observe(
            type_name::<S>(),
            samples,
            block,
            TruePeakMeter::observe,
            TruePeakMeter::finish_and_reset,
            expected,
        );
    }
}

// Prepare a batch of independent streams so refilling and clocks don't dominate reset.
fn boundary(label: &str, action: impl Fn(&mut TruePeakMeter) -> f64, expected: f64) {
    const COUNT: usize = 256;
    let mut meters: Vec<_> = (0..COUNT).map(|_| TruePeakMeter::new()).collect();
    let mut results = [0.; COUNT];
    let mut batches = [0; ROUNDS];
    for batch in &mut batches {
        for meter in &mut meters {
            meter.observe(&[0.; 30]);
            meter.observe(&[1., 1.]);
        }
        let start = Instant::now();
        for (meter, result) in meters.iter_mut().zip(&mut results) {
            *result = action(black_box(meter));
        }
        *batch = start.elapsed().as_nanos();
        for (meter, result) in black_box(&meters).iter().zip(black_box(results)) {
            assert_eq!(result.to_bits(), expected.to_bits());
            assert_eq!(meter.peak().to_bits(), 0);
        }
    }
    batches.sort_unstable();
    println!(
        "{label} {COUNT} {} {} {}",
        batches[0],
        batches[ROUNDS / 2],
        batches[ROUNDS - 1]
    );
}

fn main() {
    let verify = std::env::args().any(|arg| arg == "--verify-only");
    if !verify {
        let start = Instant::now();
        black_box(TruePeakMeter::new());
        println!("first construction ns: {}", start.elapsed().as_nanos());
    }

    // Leave enough silence to isolate the final pair from the repeating signal.
    let mut single: Vec<f32> = (0..FRAMES)
        .map(|i| [0.25, -0.125, -0.25, 0.125][i % 4])
        .collect();
    single[FRAMES - 66..].fill(0.);
    single[FRAMES - 2..].fill(1.);
    let double: Vec<_> = single.iter().copied().map(f64::from).collect();
    let expected = check(&single);
    assert_eq!(check(&double).to_bits(), expected.to_bits());
    assert_eq!(check(&single[FRAMES - 32..]).to_bits(), expected.to_bits());
    assert_eq!(check(&double[FRAMES - 32..]).to_bits(), expected.to_bits());
    println!("true peak partition checks passed: pending 1, completed {expected:.9}");
    if verify || std::env::args().any(|arg| arg == "--layout") {
        phase_layout::run(&single, &double, expected, verify);
        return;
    }
    let mut clock: Vec<_> = (0..10_000)
        .map(|_| Instant::now().elapsed().as_nanos())
        .collect();
    println!("clock p50/p99/max ns: {:?}", percentiles(&mut clock));
    println!(
        "type block batch_min_ns batch_median_ns batch_max_ns call_p50_ns call_p99_ns call_max_ns"
    );
    measure(&single, expected);
    measure(&double, expected);
    boundary(
        "finish_and_reset",
        TruePeakMeter::finish_and_reset,
        expected,
    );
    boundary(
        "reset",
        |meter| {
            meter.reset();
            meter.peak()
        },
        0.,
    );
}
