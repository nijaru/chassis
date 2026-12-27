//! Time observation only. Consume and check the final reduction after each pass.
use super::timing::{FRAMES, ROUNDS, percentiles};
use std::{hint::black_box, time::Instant};

pub fn observe<S, M: Default>(
    label: &str,
    samples: &[S],
    block: usize,
    update: impl Fn(&mut M, &[S]),
    complete: impl Fn(&mut M) -> f64,
    expected: f64,
) {
    assert_eq!(samples.len(), FRAMES);
    let mut batches = [0; ROUNDS];
    let mut calls = Vec::with_capacity(ROUNDS * FRAMES / block);
    for batch in &mut batches {
        let mut meter = M::default();
        let start = Instant::now();
        for part in samples.chunks(block) {
            update(&mut meter, black_box(part));
        }
        *batch = start.elapsed().as_nanos();
        assert_eq!(
            black_box(complete(&mut meter)).to_bits(),
            expected.to_bits()
        );

        let mut meter = M::default();
        for part in samples.chunks(block) {
            let start = Instant::now();
            update(&mut meter, black_box(part));
            calls.push(start.elapsed().as_nanos());
        }
        assert_eq!(
            black_box(complete(&mut meter)).to_bits(),
            expected.to_bits()
        );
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
