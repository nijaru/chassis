//! Compare row strides without exposing the coefficient table in the library.
use super::timing::BLOCKS;
use chassis_dsp::meter::{PeakMeter, TruePeakMeter};
use std::{any::type_name, hint::black_box, time::Instant};

// Take the exact private table, not an independently rounded reconstruction.
#[allow(dead_code, reason = "only the private coefficients are needed here")]
mod source {
    include!("../../src/meter/true_peak.rs");

    pub(super) fn rows() -> &'static Weights {
        LazyLock::force(&WEIGHTS)
    }
}

type Table<const N: usize> = [[f64; N]; 64];

#[derive(Clone)]
struct Trial<'a, const N: usize, const USED: usize> {
    weights: &'a Table<N>,
    history: [f64; 64],
    peak: PeakMeter,
}

impl<'a, const N: usize, const USED: usize> Trial<'a, N, USED> {
    fn new(weights: &'a Table<N>) -> Self {
        Self {
            weights,
            history: [0.; 64],
            peak: PeakMeter::new(),
        }
    }

    // Specialize away the phase trace in timed calls (no per-sample array stores).
    fn step<R>(&mut self, sample: f64, trace: impl FnOnce([f64; N]) -> R) -> R {
        self.peak.observe_sample(sample);
        self.history.copy_within(1.., 0);
        self.history[63] = if sample.is_finite() { sample } else { 0. };
        let mut phases = [0.; N];
        for (&value, row) in self.history.iter().zip(self.weights) {
            for (out, weight) in phases.iter_mut().zip(row) {
                *out += value * weight;
            }
        }
        // Including the zero sentinel cannot increase an absolute maximum.
        self.peak.observe(&phases[..USED]);
        trace(phases)
    }

    fn observe<S: Copy + Into<f64>>(&mut self, samples: &[S]) {
        for &sample in samples {
            self.step(sample.into(), |_| ());
        }
    }

    fn reset(&mut self) {
        self.history.fill(0.);
        self.peak.reset();
    }

    fn finish(&mut self) -> f64 {
        for _ in 1..64 {
            self.step(0., |_| ());
        }
        let peak = self.peak.peak();
        self.reset();
        peak
    }
}

fn verify<const USED: usize, S: Copy + Into<f64>>(
    samples: &[S],
    narrow: &Table<7>,
    wide: &Table<8>,
) {
    let mut a = Trial::<7, 7>::new(narrow);
    let mut b = Trial::<8, USED>::new(wide);
    let mut reference = TruePeakMeter::new();
    for block in samples.chunks(257) {
        reference.observe(block);
        for &sample in block {
            let x = a.step(sample.into(), std::convert::identity);
            let y = b.step(sample.into(), std::convert::identity);
            assert_eq!(y[7].abs().to_bits(), 0);
            assert_eq!(x.map(f64::to_bits), y.map(f64::to_bits)[..7]);
        }
        assert_eq!(a.peak.peak().to_bits(), reference.peak().to_bits());
        assert_eq!(b.peak.peak().to_bits(), reference.peak().to_bits());
    }
    let expected = reference.finish_and_reset();
    let mut left = a.clone();
    let mut right = b.clone();
    for _ in 1..64 {
        assert_eq!(
            left.step(0., std::convert::identity).map(f64::to_bits),
            right.step(0., std::convert::identity).map(f64::to_bits)[..7]
        );
    }
    for result in [a.finish(), b.finish()] {
        assert_eq!(result.to_bits(), expected.to_bits());
    }
    for block in [
        &[0.; 64][..],
        &[1., 1.],
        &[0.; 31],
        &[f64::INFINITY],
        &[f64::NAN],
    ] {
        a.observe(block);
        b.observe(block);
        reference.observe(block);
        assert_eq!(a.peak.peak().to_bits(), reference.peak().to_bits());
        assert_eq!(b.peak.peak().to_bits(), reference.peak().to_bits());
    }
    a.reset();
    b.reset();
    assert_eq!(a.finish().to_bits(), 0);
    assert_eq!(b.finish().to_bits(), 0);
}

fn stream<const USED: usize, const N: usize, S: Copy + Into<f64>>(
    table: &Table<N>,
    samples: &[S],
    block: usize,
    expected: f64,
) -> u128 {
    let mut meter = Trial::<N, USED>::new(black_box(table));
    let start = Instant::now();
    for part in samples.chunks(block) {
        meter.observe(black_box(part));
    }
    let ns = start.elapsed().as_nanos();
    assert_eq!(black_box(meter.finish()).to_bits(), expected.to_bits());
    ns
}

fn complete<const USED: usize, const N: usize>(table: &Table<N>, expected: f64) -> u128 {
    let mut seed = Trial::<N, USED>::new(table);
    seed.observe(&[0.; 30]);
    seed.observe(&[1., 1.]);
    let mut meters = vec![seed; 256];
    let mut results = [0.; 256];
    let start = Instant::now();
    for (meter, result) in meters.iter_mut().zip(&mut results) {
        *result = black_box(meter).finish();
    }
    let ns = start.elapsed().as_nanos();
    for (meter, result) in black_box(&meters).iter().zip(black_box(results)) {
        assert_eq!(result.to_bits(), expected.to_bits());
        assert_eq!(meter.peak.peak().to_bits(), 0);
    }
    ns
}

fn compare(label: &str, block: usize, cases: [&dyn Fn() -> u128; 3]) {
    let orders = [
        [0, 1, 2],
        [2, 1, 0],
        [1, 2, 0],
        [0, 2, 1],
        [2, 0, 1],
        [1, 0, 2],
    ];
    for round in 0..12 {
        let mut ns = [0; 3];
        for i in orders[round % orders.len()] {
            ns[i] = cases[i]();
        }
        println!(
            "trial {label} {block} {round} {} {} {}",
            ns[0], ns[1], ns[2]
        );
    }
}

fn measure<S: Copy + Into<f64>>(samples: &[S], narrow: &Table<7>, wide: &Table<8>, expected: f64) {
    for block in BLOCKS {
        compare(
            type_name::<S>(),
            block,
            [
                &|| stream::<7, 7, _>(narrow, samples, block, expected),
                &|| stream::<7, 8, _>(wide, samples, block, expected),
                &|| stream::<8, 8, _>(wide, samples, block, expected),
            ],
        );
    }
}

pub fn run(single: &[f32], double: &[f64], expected: f64, verify_only: bool) {
    let narrow = source::rows();
    let wide = narrow.map(|row| {
        let mut padded = [0.; 8];
        padded[..7].copy_from_slice(&row);
        padded
    });
    verify::<7, _>(single, narrow, &wide);
    verify::<7, _>(double, narrow, &wide);
    verify::<8, _>(single, narrow, &wide);
    verify::<8, _>(double, narrow, &wide);
    println!(
        "phase checks passed; table bytes {} {}",
        size_of_val(narrow),
        size_of_val(&wide)
    );
    if !verify_only {
        println!("trial type block round seven_ns stride_ns full_ns");
        measure(single, narrow, &wide, expected);
        measure(double, narrow, &wide, expected);
        compare(
            "finish",
            256,
            [
                &|| complete::<7, 7>(narrow, expected),
                &|| complete::<7, 8>(&wide, expected),
                &|| complete::<8, 8>(&wide, expected),
            ],
        );
    }
}
