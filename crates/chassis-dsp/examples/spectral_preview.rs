//! Preview a frame-local spectral edit on the original source grid.
//! Run with `cargo run -p chassis-dsp --features spectral --example spectral_preview`.

use chassis_dsp::spectral::{Complex64, Transform, WindowTiming};
use std::ops::Range;

const SIZE: usize = 64;
const HOP: usize = SIZE / 2;

fn render(plan: &mut Transform, input: &[f64], first_frame: u64, chunk: usize) -> Vec<f64> {
    let mut output = vec![0.; input.len()];
    let mut written = 0;
    let mut attenuate = |timing: WindowTiming, bins: &mut [Complex64]| {
        let frame = first_frame + timing.frame_index();
        // The gain depends only on absolute frame identity, not earlier edits.
        let gain = [0.1, 0.35, 0.7, 0.2, 0.55][usize::try_from(frame % 5).unwrap()];
        for bin in &mut bins[2..=8] {
            *bin *= gain;
        }
    };
    for block in input.chunks(chunk) {
        written += plan
            .push_into(block, &mut attenuate, &mut output[written..])
            .unwrap();
    }
    written += plan.finish_into(attenuate, &mut output[written..]).unwrap();
    assert_eq!(written, input.len());
    output
}

fn preview(
    plan: &mut Transform,
    source: &[f64],
    selection: &Range<usize>,
    chunk: usize,
) -> Vec<f64> {
    let preview = plan.preview(selection.clone(), source.len()).unwrap();
    let mut audio = render(plan, &source[preview.input], preview.first_frame, chunk);
    audio.copy_within(preview.crop, 0);
    audio.truncate(selection.len());
    audio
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
    let original = plan.preview(selection.clone(), source.len()).unwrap();
    let renumbered = render(&mut plan, &source[original.input.clone()], 0, 17);
    assert_ne!(&renumbered[original.crop.clone()], expected);
    for index in [selection.start - 1, selection.end] {
        let mut missing = source.clone();
        missing[index] = 0.;
        assert_ne!(preview(&mut plan, &missing, &selection, 17), expected);
    }
    // Moving the same selection deeper into a larger source changes only the
    // absolute frame offset. The number of samples fed to the FFT stays fixed.
    for shift in [0, 10_000 * HOP, 1_000_000 * HOP] {
        let moved = selection.start + shift..selection.end + shift;
        let shifted = plan.preview(moved, source.len() + shift).unwrap();
        assert_eq!(shifted.input.len(), original.input.len());
        assert_eq!(shifted.crop, original.crop);
        assert_eq!(
            shifted.first_frame,
            original.first_frame + (shift / HOP) as u64
        );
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
