//! Standalone f64 EQ. Run `cargo bench -p chassis-dsp --bench eq -- --verify-only` first.

use chassis_dsp::eq::PeakingEq;
use std::{hint::black_box, time::Instant};

const FRAMES: usize = 65_536;
const LATE: usize = 393_216;
const BLOCKS: [usize; 4] = [32, 128, 512, 2048];
const ROUNDS: usize = 9;

struct Window {
    name: &'static str,
    start: PeakingEq,
    dry: Vec<f64>,
    reference: Vec<f64>,
}

impl Window {
    fn new(name: &'static str, filter: &PeakingEq, source: &[f64], offset: usize) -> Self {
        // One continuous call from frame zero is the partitioning oracle.
        let mut stream = source[..offset + FRAMES].to_vec();
        filter.clone().process(&mut stream);
        let reference = stream.split_off(offset);
        assert!(reference.iter().all(|x| x.is_finite()));
        let subnormal = reference.iter().filter(|x| x.is_subnormal()).count();
        let zero = reference.iter().filter(|&&x| x == 0.).count();
        println!(
            "{name} frames={offset}..{} subnormal={subnormal} zero={zero}",
            offset + FRAMES
        );

        // Prepare identical history for every timed pass without timing preroll.
        let mut start = filter.clone();
        start.process(&mut source[..offset].to_vec());
        Self {
            name,
            start,
            dry: source[offset..offset + FRAMES].to_vec(),
            reference,
        }
    }

    fn check(&self, output: &[f64]) {
        for (i, (actual, expected)) in output.iter().zip(&self.reference).enumerate() {
            assert_eq!(
                actual.to_bits(),
                expected.to_bits(),
                "{} frame {i}",
                self.name
            );
        }
    }
}

struct Case<'a> {
    window: &'a Window,
    block: usize,
    batches: Vec<u128>,
    calls: Vec<u128>,
}

impl Case<'_> {
    fn run(&mut self, work: &mut [f64], timed: bool) {
        work.copy_from_slice(&self.window.dry);
        let mut filter = black_box(self.window.start.clone());
        let start = Instant::now();
        for block in work.chunks_exact_mut(self.block) {
            filter.process(black_box(block));
        }
        let elapsed = start.elapsed();
        black_box(filter);
        self.window.check(work);
        if !timed {
            return;
        }
        self.batches.push(elapsed.as_nanos());

        // A separate pass keeps per-call clock reads out of the throughput measurement.
        work.copy_from_slice(&self.window.dry);
        let mut filter = black_box(self.window.start.clone());
        for block in work.chunks_exact_mut(self.block) {
            let start = Instant::now();
            filter.process(black_box(block));
            self.calls.push(start.elapsed().as_nanos());
        }
        black_box(filter);
        self.window.check(work);
    }
}

fn percentiles(ns: &mut [u128]) -> [u128; 3] {
    ns.sort_unstable();
    [50, 99, 100].map(|p| ns[(ns.len() * p).div_ceil(100) - 1])
}

fn main() {
    let verify = std::env::args().any(|arg| arg == "--verify-only");
    let mut seed = 0x1234_5678_u32;
    let noise: Vec<_> = (0..FRAMES)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            f64::from(seed) / f64::from(u32::MAX) - 0.5
        })
        .collect();
    let mut impulse = vec![0.; LATE + FRAMES];
    impulse[0] = 1.;
    let mut windows = Vec::new();
    for (q, db, names) in [
        (0.7, 6., ["eq-noise", "eq-attack", "eq-late"]),
        (100., 6., ["high-noise", "high-attack", "high-late"]),
        (0.7, 0., ["bypass-noise", "bypass-attack", "bypass-late"]),
    ] {
        let filter = PeakingEq::new(48_000., 6_000., q, db).unwrap();
        windows.push(Window::new(names[0], &filter, &noise, 0));
        windows.push(Window::new(names[1], &filter, &impulse, 0));
        windows.push(Window::new(names[2], &filter, &impulse, LATE));
    }
    // Same settings and input as high-late, but without any impulse history.
    windows.push(Window::new(
        "high-zero",
        &PeakingEq::new(48_000., 6_000., 100., 6.).unwrap(),
        &impulse[LATE..],
        0,
    ));
    let mut work = vec![0.; FRAMES];
    let mut cases = Vec::new();
    for window in &windows {
        for block in BLOCKS {
            assert!(FRAMES.is_multiple_of(block));
            let mut case = Case {
                window,
                block,
                batches: Vec::with_capacity(ROUNDS),
                calls: Vec::with_capacity(ROUNDS * FRAMES / block),
            };
            case.run(&mut work, false);
            cases.push(case);
        }
    }
    println!("{} partition checks passed", cases.len());
    if verify {
        return;
    }

    let mut clock: Vec<_> = (0..10_000)
        .map(|_| Instant::now().elapsed().as_nanos())
        .collect();
    println!("clock p50/p99/max ns: {:?}", percentiles(&mut clock));
    for _ in 0..ROUNDS {
        for case in &mut cases {
            case.run(&mut work, true);
        }
        cases.reverse();
    }
    println!(
        "case block batch_min_ns batch_median_ns batch_max_ns call_p50_ns call_p99_ns call_max_ns"
    );
    for mut case in cases.into_iter().rev() {
        case.batches.sort_unstable();
        let [median, p99, max] = percentiles(&mut case.calls);
        println!(
            "{} {} {} {} {} {median} {p99} {max}",
            case.window.name,
            case.block,
            case.batches[0],
            case.batches[ROUNDS / 2],
            case.batches[ROUNDS - 1]
        );
    }
}
