//! Render source-aligned bands without replaying the source from the beginning.
//! Run with `cargo run -p chassis-dsp --example fir_preview`.

use chassis_dsp::fir::{ComplementaryFir, blackman_low_pass};
use std::ops::Range;

#[derive(Debug, PartialEq, Eq)]
enum PreviewError {
    Selection,
    OutputLength,
}

fn preview(
    split: &mut ComplementaryFir<'_>,
    source: &[f64],
    selection: Range<usize>,
    low: &mut [f64],
    high: &mut [f64],
) -> Result<(), PreviewError> {
    if selection.start > selection.end || selection.end > source.len() {
        return Err(PreviewError::Selection);
    }
    if low.len() != selection.len() || high.len() != selection.len() {
        return Err(PreviewError::OutputLength);
    }
    if selection.is_empty() {
        return Ok(());
    }
    let delay = split.delay();
    // Output centered at i is emitted while processing input i + delay.
    let first = selection.start + delay;
    let (preceding, remaining) = source.split_at(first.min(source.len()));
    split.prime_with_trailing_silence(preceding, first - preceding.len());

    // The low destination doubles as the input block, including right context.
    let count = low.len().min(remaining.len());
    low[..count].copy_from_slice(&remaining[..count]);
    low[count..].fill(0.);
    split.process(low, high).expect("equal output lengths");
    Ok(())
}

fn main() {
    let mut taps = [0.; 65];
    blackman_low_pass(0.125, &mut taps).unwrap();
    let mut split = ComplementaryFir::new(&taps).unwrap();
    let source: Vec<_> = (0..1000).map(|i| (0.31 * f64::from(i)).sin()).collect();
    let mut low = [0.; 16];
    let mut high = [0.; 16];
    for start in [984, 0, 500] {
        let range = start..start + low.len();
        preview(&mut split, &source, range.clone(), &mut low, &mut high).unwrap();
        let error = low
            .iter()
            .zip(high)
            .zip(&source[range.clone()])
            .map(|((&l, h), &x)| (l + h - x).abs())
            .fold(0., f64::max);
        assert!(error < 1e-15);
        println!("Frames {range:?}: peak reconstruction error {error:.2e}");
    }
}

#[cfg(test)]
#[path = "../../test-support/heap.rs"]
mod heap;

#[cfg(test)]
mod tests {
    use super::*;
    use heap::HeapProbe;

    #[test]
    fn every_interval_matches_a_continuous_render_through_drain() {
        let mut taps = [0.; 17];
        blackman_low_pass(0.17, &mut taps).unwrap();
        for coefficients in [&[0.25][..], &[0.25, 0.5, 0.25], &taps] {
            let mut split = ComplementaryFir::new(coefficients).unwrap();
            for len in [0, 1, 7, 8, 9, 17, 41] {
                let source: Vec<_> = (0..len)
                    .map(|i| f64::from(i * 23 % 37 - 18) / 19.)
                    .collect();
                let mut full = ComplementaryFir::new(coefficients).unwrap();
                let reference: Vec<_> = source
                    .iter()
                    .copied()
                    .chain(std::iter::repeat_n(0., full.drain_samples()))
                    .map(|x| full.process_sample(x).map(f64::to_bits))
                    .collect();
                let mut low = vec![0.; source.len()];
                let mut high = low.clone();
                for start in (0..=source.len()).rev() {
                    for end in start..=source.len() {
                        let n = end - start;
                        low.fill(f64::NAN);
                        high.fill(f64::NAN);
                        preview(
                            &mut split,
                            &source,
                            start..end,
                            &mut low[..n],
                            &mut high[..n],
                        )
                        .unwrap();
                        for i in 0..n {
                            assert_eq!(
                                [low[i], high[i]].map(f64::to_bits),
                                reference[start + i + full.delay()]
                            );
                            assert!((low[i] + high[i] - source[start + i]).abs() < 3e-16);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn independent_partitions_keep_both_neighbors_without_heap_traffic() {
        let mut split = ComplementaryFir::new(&[0.25, 0.5, 0.25]).unwrap();
        let mut source = [0.; 12];
        source[1] = 1.;
        source[10] = -1.;
        let mut low = [0.; 8];
        let mut high = [0.; 8];
        let guard = HeapProbe::start();
        for size in [8, 3, 1] {
            low.fill(f64::NAN);
            high.fill(f64::NAN);
            for (i, (l, h)) in low.chunks_mut(size).zip(high.chunks_mut(size)).enumerate() {
                let start = 2 + size * i;
                preview(&mut split, &source, start..start + l.len(), l, h).unwrap();
            }
            assert_eq!(
                low.map(f64::to_bits),
                [0.25, 0., 0., 0., 0., 0., 0., -0.25].map(f64::to_bits)
            );
            assert_eq!(
                high.map(f64::to_bits),
                [-0.25, 0., 0., 0., 0., 0., 0., 0.25].map(f64::to_bits)
            );
        }
        guard.assert_empty();
    }

    #[test]
    fn drain_empty_and_rejected_calls_preserve_storage_and_state_as_specified() {
        let mut split = ComplementaryFir::new(&[0.125, 0.25, 0.25, 0.25, 0.125]).unwrap();
        let source = [1., 2., 3.];
        let mut low = [8.];
        let mut high = [9.];
        let _ = split.process_sample(1.);
        let mut control = split.clone();
        let guard = HeapProbe::start();
        for (range, error) in [
            (Range { start: 2, end: 1 }, PreviewError::Selection),
            (3..4, PreviewError::Selection),
            (0..usize::MAX, PreviewError::Selection),
            (0..2, PreviewError::OutputLength),
        ] {
            assert_eq!(
                preview(&mut split, &source, range, &mut low, &mut high),
                Err(error)
            );
        }
        preview(&mut split, &source, 3..3, &mut [], &mut []).unwrap();
        assert_eq!(low[0].to_bits(), 8_f64.to_bits());
        assert_eq!(high[0].to_bits(), 9_f64.to_bits());
        for _ in 0..4 {
            assert_eq!(
                split.process_sample(0.).map(f64::to_bits),
                control.process_sample(0.).map(f64::to_bits)
            );
        }
        preview(&mut split, &source, 2..3, &mut low, &mut high).unwrap();
        assert_eq!(low[0].to_bits(), 1.375_f64.to_bits());
        assert_eq!(high[0].to_bits(), 1.625_f64.to_bits());
        guard.assert_empty();
    }
}
