//! Streaming reductions, not in-place transforms. Use --verify-only to skip timing.

#[path = "support/timing.rs"]
mod timing;

use chassis_dsp::meter::{PeakMeter, RmsMeter, rms, sample_peak};
use std::{any::type_name, hint::black_box, time::Instant};
use timing::{BLOCKS, FRAMES, ROUNDS, percentiles};

fn verify<S: Copy + Into<f64>>(samples: &[S], block: usize) {
    let mut peak = PeakMeter::new();
    let mut energy = RmsMeter::new();
    for part in samples.chunks(block) {
        peak.observe(part);
        energy.observe(part);
    }
    assert_eq!(peak.peak().to_bits(), sample_peak(samples).to_bits());
    assert_eq!(energy.rms().to_bits(), rms(samples).to_bits());
}

fn observe<S, M: Default>(
    label: &str,
    samples: &[S],
    block: usize,
    update: impl Fn(&mut M, &[S]),
    read: impl Fn(&M) -> f64,
    expected: f64,
) {
    let mut batches = [0; ROUNDS];
    let mut calls = Vec::with_capacity(ROUNDS * FRAMES / block);
    for batch in &mut batches {
        let mut meter = M::default();
        let start = Instant::now();
        for part in samples.chunks(block) {
            update(&mut meter, black_box(part));
        }
        *batch = start.elapsed().as_nanos();
        assert_eq!(black_box(read(&meter)).to_bits(), expected.to_bits());

        let mut meter = M::default();
        for part in samples.chunks(block) {
            let start = Instant::now();
            update(&mut meter, black_box(part));
            calls.push(start.elapsed().as_nanos());
        }
        assert_eq!(black_box(read(&meter)).to_bits(), expected.to_bits());
    }
    batches.sort_unstable();
    let [median, p99, max] = percentiles(&mut calls);
    println!(
        "{label} {block} {} {} {} {median} {p99} {max}",
        batches[0],
        batches[ROUNDS / 2],
        batches[ROUNDS - 1]
    );
}

fn reads<M>(label: &str, meter: &M, read: impl Fn(&M) -> f64) {
    // Include an identity control: barriers and loop overhead can dominate a getter.
    let mut batches = [0; ROUNDS];
    for batch in &mut batches {
        let start = Instant::now();
        for _ in 0..FRAMES {
            black_box(read(black_box(meter)));
        }
        *batch = start.elapsed().as_nanos();
    }
    batches.sort_unstable();
    println!(
        "read {label} {} {} {}",
        batches[0],
        batches[ROUNDS / 2],
        batches[ROUNDS - 1]
    );
}

fn fixtures<S: Copy + Into<f64> + From<f32>>() -> [(&'static str, Vec<S>); 3] {
    let ramp: Vec<S> = (0..=u16::MAX)
        .map(|i| S::from((f32::from(i) + 1.) / 65536.))
        .collect();
    // Sum of squares of 1..=n divided by n, with the input scaled by 1/n.
    assert_eq!(ramp.len(), FRAMES);
    let n = 65536_f64;
    let exact = ((n + 1.) * (2. * n + 1.) / (6. * n * n)).sqrt();
    let error = (rms(&ramp) - exact).abs();
    println!("{} ramp absolute error {error:e}", type_name::<S>());
    assert!(error <= 64. * f64::EPSILON);
    let silence = vec![S::from(0.); FRAMES];
    assert_eq!(sample_peak(&silence).to_bits(), 0);
    assert_eq!(rms(&silence).to_bits(), 0);
    let ordinary: Vec<S> = (0..FRAMES)
        .map(|i| S::from([0.5, -0.25, 0.125, -1.][i % 4]))
        .collect();
    assert_eq!(sample_peak(&ordinary).to_bits(), 1f64.to_bits());
    assert_eq!(rms(&ordinary).to_bits(), (85f64 / 256.).sqrt().to_bits());
    let cases = [
        ("ordinary", ordinary),
        ("silence", silence),
        ("rising", ramp),
    ];
    for (_, samples) in &cases {
        for block in BLOCKS.into_iter().chain([127]) {
            verify(samples, block);
        }
    }
    cases
}

fn measure<S: Copy + Into<f64>>(cases: [(&str, Vec<S>); 3]) {
    for (name, samples) in cases {
        for block in BLOCKS {
            let label = format!("{} {name}", type_name::<S>());
            observe(
                &format!("{label} peak"),
                &samples,
                block,
                PeakMeter::observe,
                PeakMeter::peak,
                sample_peak(&samples),
            );
            observe(
                &format!("{label} rms"),
                &samples,
                block,
                RmsMeter::observe,
                RmsMeter::rms,
                rms(&samples),
            );
        }
    }
}

fn main() {
    let single = fixtures::<f32>();
    let double = fixtures::<f64>();
    println!("meter partition checks passed");
    if std::env::args().any(|arg| arg == "--verify-only") {
        return;
    }
    let mut clock: Vec<_> = (0..10_000)
        .map(|_| Instant::now().elapsed().as_nanos())
        .collect();
    println!("clock p50/p99/max ns: {:?}", percentiles(&mut clock));
    println!(
        "type input meter block batch_min_ns batch_median_ns batch_max_ns call_p50_ns call_p99_ns call_max_ns"
    );
    measure(single);
    measure(double);
    let mut peak = PeakMeter::new();
    let mut energy = RmsMeter::new();
    peak.observe(&[0.5, -1.]);
    energy.observe(&[0.5, -1.]);
    reads("identity", &1.0, |x| *x);
    reads("peak", &peak, PeakMeter::peak);
    reads("rms", &energy, RmsMeter::rms);
}
