//! Shared in-place block benchmark. Preflight all partitions before measuring.
use std::{hint::black_box, time::Instant};

pub const FRAMES: usize = 65_536;
const BLOCKS: [usize; 4] = [32, 128, 512, 2048];
const ROUNDS: usize = 9;

pub struct Window<P, F> {
    pub name: &'static str,
    pub start: P,
    pub dry: Vec<F>,
    pub reference: Vec<F>,
}

struct Case<'a, P, F> {
    window: &'a Window<P, F>,
    block: usize,
    batches: Vec<u128>,
    calls: Vec<u128>,
}

impl<P: Clone, F: Copy> Case<'_, P, F> {
    fn run(
        &mut self,
        work: &mut [F],
        process: impl Fn(&mut P, &mut [F]),
        check: fn(&Window<P, F>, &[F]),
    ) {
        work.copy_from_slice(&self.window.dry);
        let mut filter = black_box(self.window.start.clone());
        let start = Instant::now();
        for block in work.chunks_exact_mut(self.block) {
            process(&mut filter, black_box(block));
        }
        let elapsed = start.elapsed();
        black_box(filter);
        check(self.window, work);
        self.batches.push(elapsed.as_nanos());

        // A separate pass keeps per-call clock reads out of the throughput measurement.
        work.copy_from_slice(&self.window.dry);
        let mut filter = black_box(self.window.start.clone());
        for block in work.chunks_exact_mut(self.block) {
            let start = Instant::now();
            process(&mut filter, black_box(block));
            self.calls.push(start.elapsed().as_nanos());
        }
        black_box(filter);
        check(self.window, work);
    }
}

fn percentiles(ns: &mut [u128]) -> [u128; 3] {
    ns.sort_unstable();
    [50, 99, 100].map(|p| ns[(ns.len() * p).div_ceil(100) - 1])
}

pub fn measure<P: Clone, F: Copy>(
    windows: &[Window<P, F>],
    process: impl Fn(&mut P, &mut [F]) + Copy,
    check: fn(&Window<P, F>, &[F]),
    probe: impl Fn(&mut P, &P, &[F]),
) {
    let verify = std::env::args().any(|arg| arg == "--verify-only");
    let mut work = windows[0].dry.clone();
    let mut cases = Vec::new();
    for window in windows {
        assert_eq!(window.dry.len(), FRAMES);
        assert_eq!(window.reference.len(), FRAMES);
        for block in BLOCKS {
            assert!(FRAMES.is_multiple_of(block));
            let case = Case {
                window,
                block,
                batches: Vec::with_capacity(ROUNDS),
                calls: Vec::with_capacity(ROUNDS * FRAMES / block),
            };
            work.copy_from_slice(&window.dry);
            let mut processor = window.start.clone();
            let mut shadow = window.start.clone();
            for (part, dry) in work
                .chunks_exact_mut(block)
                .zip(window.dry.chunks_exact(block))
            {
                process(&mut processor, part);
                probe(&mut shadow, &processor, dry);
            }
            check(window, &work);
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
            case.run(&mut work, process, check);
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
