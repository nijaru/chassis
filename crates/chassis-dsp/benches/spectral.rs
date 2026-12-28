//! Streaming mono analysis. Use `--verify-only` to check framing without timing.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::spectral::{Analyzer, Spectrum};
use std::{hint::black_box, time::Instant};

const SAMPLES: usize = 65_536;
const BLOCKS: [usize; 4] = [32, 128, 512, 2048];
const ROUNDS: usize = 9;

fn verify(plan: &Analyzer, input: &[f64], hop: usize) {
    let mut reference = Vec::new();
    let mut save = |s: Spectrum<'_>| {
        assert!(s.bins().iter().all(|bin| bin.is_finite()));
        reference.push((s.timing(), s.bins().to_vec()));
    };
    let mut continuous = plan.new_stream();
    continuous.push(input, &mut save);
    continuous.finish(save);
    assert_eq!(reference.len(), input.len().div_ceil(hop) + 1);

    for block in BLOCKS {
        let mut stream = plan.new_stream();
        let mut expected = reference.iter();
        let probe = heap::HeapProbe::start();
        for part in input.chunks(block) {
            let before = expected.len();
            let visits = stream.visits(part.len()).unwrap();
            stream.push(part, |s| {
                let (timing, bins) = expected.next().unwrap();
                assert!(!s.timing().requires_finish());
                assert_eq!(s.timing(), *timing);
                assert_eq!(s.bins(), bins);
            });
            assert_eq!(before - expected.len(), visits.push);
            assert_eq!(stream.visits(0).unwrap().finish, visits.finish);
        }
        assert_eq!(expected.len(), 2);
        assert_eq!(stream.visits(0).unwrap().finish, expected.len());
        stream.finish(|s| {
            let (timing, bins) = expected.next().unwrap();
            assert!(s.timing().requires_finish());
            assert_eq!(s.timing(), *timing);
            assert_eq!(s.bins(), bins);
        });
        assert_eq!(expected.len(), 0);
        probe.assert_empty();
    }
}

fn consume(s: Spectrum<'_>) {
    black_box(s);
}

fn report(label: &str, windows: usize, ns: &mut [u128]) {
    ns.sort_unstable();
    let n = ns.len();
    println!(
        "{label} {windows} {n} {} {} {} {}",
        ns[0],
        ns[n / 2],
        ns[(n * 99).div_ceil(100) - 1],
        ns[n - 1]
    );
}

fn measure(plan: &Analyzer, input: &[f64], hop: usize, block: usize) {
    let mut stream = plan.new_stream();
    let mut batches = Vec::with_capacity(ROUNDS);
    let mut finishes = Vec::with_capacity(ROUNDS);
    // Full pushes have either floor(block/hop) or ceil(block/hop) completions.
    let mut calls = [
        Vec::with_capacity(ROUNDS * SAMPLES / block),
        Vec::with_capacity(ROUNDS * SAMPLES / block),
    ];
    for _ in 0..ROUNDS {
        let start = Instant::now();
        for part in input[..SAMPLES].chunks_exact(block) {
            stream.push(black_box(part), consume);
        }
        batches.push(start.elapsed().as_nanos());
        // Exclude the short final push from both full-block timing populations.
        stream.push(&input[SAMPLES..], consume);
        let start = Instant::now();
        stream.finish(consume);
        finishes.push(start.elapsed().as_nanos());

        for (i, part) in input[..SAMPLES].chunks_exact(block).enumerate() {
            let start = Instant::now();
            stream.push(black_box(part), consume);
            let elapsed = start.elapsed().as_nanos();
            let windows = (i + 1) * block / hop - i * block / hop;
            calls[windows - block / hop].push(elapsed);
        }
        stream.push(&input[SAMPLES..], consume);
        stream.finish(consume);
    }
    println!("fft={} block={block}", hop * 2);
    report("batch", SAMPLES / hop, &mut batches);
    for (extra, times) in calls.iter_mut().enumerate() {
        if !times.is_empty() {
            report("push", block / hop + extra, times);
        }
    }
    report("finish", 2, &mut finishes);
}

fn main() {
    let mut seed = 0x1234_5678_u32;
    let input: Vec<_> = (0..SAMPLES + 17)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            f64::from(seed) / f64::from(u32::MAX) - 0.5
        })
        .collect();
    println!("spectral-simd={}", cfg!(feature = "spectral-simd"));
    let plans = [512, 2048].map(|size| {
        let plan = Analyzer::new(size).unwrap();
        verify(&plan, &input, size / 2);
        println!(
            "size={size}: {} partition and heap checks passed",
            BLOCKS.len()
        );
        (size / 2, plan)
    });
    if std::env::args().any(|arg| arg == "--verify-only") {
        return;
    }
    println!("operation windows observations min_ns median_ns p99_ns max_ns");
    let mut clock: Vec<_> = (0..10_000)
        .map(|_| Instant::now().elapsed().as_nanos())
        .collect();
    report("clock", 0, &mut clock);
    for (hop, plan) in plans {
        for block in BLOCKS {
            measure(&plan, &input, hop, block);
        }
    }
}
