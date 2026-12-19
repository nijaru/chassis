//! Preview a frame-local spectral edit on the original source grid.
//! Run with `cargo run -p chassis-dsp --features spectral --example spectral_preview`.

use chassis_dsp::spectral::{Complex64, Transform, WindowTiming};
use std::ops::Range;

const SIZE: usize = 64;
const HOP: usize = SIZE / 2;

// Output hop k combines frames k and k+1. Their combined input spans hops
// k-1 through k+1. Only true source boundaries may truncate those reads.
fn context(selection: &Range<usize>, length: usize) -> Range<usize> {
    assert!(selection.start <= selection.end && selection.end <= length);
    if selection.is_empty() {
        return selection.clone();
    }
    let first = selection.start / HOP;
    let last = (selection.end - 1) / HOP;
    let start = first.saturating_sub(1) * HOP;
    let end = (last + 2).saturating_mul(HOP).min(length);
    start..end
}

fn render(plan: &mut Transform, input: &[f64], first_frame: usize, chunk: usize) -> Vec<f64> {
    let mut output = Vec::with_capacity(input.len());
    let mut collect = |samples: &[f64]| output.extend_from_slice(samples);
    let mut attenuate = |timing: WindowTiming, bins: &mut [Complex64]| {
        let frame = first_frame + usize::try_from(timing.center()).unwrap() / HOP;
        // The gain depends only on absolute frame identity, not earlier edits.
        let gain = [0.1, 0.35, 0.7, 0.2, 0.55][frame % 5];
        for bin in &mut bins[2..=8] {
            *bin *= gain;
        }
    };
    for block in input.chunks(chunk) {
        plan.push(block, &mut attenuate, &mut collect);
    }
    plan.finish(attenuate, collect);
    assert_eq!(output.len(), input.len());
    output
}

fn preview(
    plan: &mut Transform,
    source: &[f64],
    selection: &Range<usize>,
    chunk: usize,
) -> Vec<f64> {
    let span = context(selection, source.len());
    if span.is_empty() {
        return Vec::new();
    }
    let start = selection.start - span.start;
    let audio = render(plan, &source[span.clone()], span.start / HOP, chunk);
    audio[start..start + selection.len()].to_vec()
}

fn verify() {
    let mut plan = Transform::new(SIZE).unwrap();
    let mut source: Vec<_> = (0..1031)
        .map(|i| 0.1 * (0.43 * f64::from(i)).sin())
        .collect();
    let selection = 391..478;
    source[selection.start - 1] = 1.;
    source[selection.end] = -1.;
    let full = render(&mut plan, &source, 0, source.len());
    for range in [
        selection.clone(),
        0..0,
        0..1,
        32..64,
        95..96,
        96..97,
        987..1031,
        1030..1031,
        1031..1031,
    ] {
        for chunk in [1, 17, HOP, 73, usize::MAX] {
            assert_eq!(
                preview(&mut plan, &source, &range, chunk),
                full[range.clone()]
            );
        }
    }
    let expected = &full[selection.clone()];
    let cold = render(&mut plan, &source[selection.clone()], 0, 17);
    assert_ne!(cold, expected);
    let span = context(&selection, source.len());
    let renumbered = render(&mut plan, &source[span.clone()], 0, 17);
    let offset = selection.start - span.start;
    assert_ne!(&renumbered[offset..offset + selection.len()], expected);
    for index in [selection.start - 1, selection.end] {
        let mut missing = source.clone();
        missing[index] = 0.;
        assert_ne!(preview(&mut plan, &missing, &selection, 17), expected);
    }
    // Moving the same selection deeper into a larger source changes only the
    // absolute frame offset. The number of samples fed to the FFT stays fixed.
    for shift in [0, 10_000 * HOP, 1_000_000 * HOP] {
        let moved = selection.start + shift..selection.end + shift;
        assert_eq!(context(&moved, source.len() + shift).len(), span.len());
    }
}

fn main() {
    verify();
    println!("Bounded spectral previews match full-render crops.");
}

#[test]
fn original_grid_and_neighboring_transients_matter() {
    verify();
}

#[test]
fn every_short_interval_matches_the_full_render() {
    let mut plan = Transform::new(SIZE).unwrap();
    let source: Vec<_> = (0..101).map(|i| (0.29 * f64::from(i)).cos()).collect();
    for length in [1, HOP - 1, HOP, HOP + 1, source.len()] {
        let input = &source[..length];
        let full = render(&mut plan, input, 0, 23);
        for start in 0..=length {
            for end in start..=length {
                assert_eq!(
                    preview(&mut plan, input, &(start..end), 7),
                    full[start..end]
                );
            }
        }
    }
}
