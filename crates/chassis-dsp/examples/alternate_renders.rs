//! Compare a local repair and a source exclusion through a linked stereo bus.
//! Run with `cargo run -p chassis-dsp --example alternate_renders`.

use chassis_dsp::{dynamics::Compressor, repair::interpolate_cubic};

const FRAMES: usize = 521;
const DAMAGE: std::ops::Range<usize> = 173..175;
type Stereo = [f64; 2];

fn bus() -> Compressor {
    Compressor::new(48_000., -18., 4., 0., 100.).unwrap()
}

// The optional source contributes only to the left channel. Its first sample
// drives the detector, so its history matters even after that source ends.
fn mix(left: &[f64], source: &[f64]) -> Vec<Stereo> {
    left.iter()
        .enumerate()
        .map(|(i, &x)| [x + source.get(i).copied().unwrap_or(0.), -0.03125])
        .collect()
}

fn render(mut state: Compressor, input: &[Stereo], chunk: usize) -> Vec<Stereo> {
    let mut audio = input.to_vec();
    for block in audio.chunks_mut(chunk) {
        state.process_stereo_block(block);
    }
    audio
}

fn compare(first: &[Stereo], second: &[Stereo], fork: usize) -> [Vec<Stereo>; 2] {
    // Both branches start with identical settings. Only inputs strictly before
    // the first difference may contribute to the shared detector history.
    assert_eq!(&first[..fork], &second[..fork]);
    let mut shared = bus();
    let prefix: Vec<_> = first[..fork]
        .iter()
        .map(|&x| shared.process_stereo(x))
        .collect();
    let branch = |input: &[Stereo], chunk| {
        let mut audio = Vec::with_capacity(input.len());
        audio.extend_from_slice(&prefix);
        audio.extend_from_slice(&input[fork..]);
        let mut state = shared.clone();
        for block in audio[fork..].chunks_mut(chunk) {
            state.process_stereo_block(block);
        }
        audio
    };
    [branch(first, 13), branch(second, 64)]
}

#[allow(
    clippy::float_cmp,
    reason = "distinguish silence from retained history"
)]
fn verify() {
    let mut left = [0.0625; FRAMES];
    left[DAMAGE].copy_from_slice(&[2., -1.]);
    let mut source = [0.015_625; 61];
    source[0] = 1.;
    let original = mix(&left, &source);
    let mut patched = left;
    interpolate_cubic(&mut patched, DAMAGE).unwrap();
    let repaired = mix(&patched, &source);
    let excluded = mix(&left, &[]);
    let full = render(bus(), &original, 31);

    for (alternate, fork) in [(&repaired, DAMAGE.start), (&excluded, 0)] {
        let fresh = render(bus(), alternate, 19);
        let [a, b] = compare(&original, alternate, fork);
        let [reverse_b, reverse_a] = compare(alternate, &original, fork);
        assert_eq!(a, full);
        assert_eq!(b, fresh);
        assert_eq!(reverse_a, full);
        assert_eq!(reverse_b, fresh);
    }

    // The repair changes only two input samples. The louder original keeps
    // reducing both output channels after the two inputs become identical.
    for (i, (&before, &after)) in left.iter().zip(&patched).enumerate() {
        assert_eq!(before.to_bits() != after.to_bits(), DAMAGE.contains(&i));
    }
    let fixed = render(bus(), &repaired, 7);
    assert_eq!(&full[..DAMAGE.start], &fixed[..DAMAGE.start]);
    assert_eq!(&original[DAMAGE.end..], &repaired[DAMAGE.end..]);
    assert!(full[DAMAGE.end][1].abs() < fixed[DAMAGE.end][1].abs());
    let cold = render(bus(), &repaired[DAMAGE.start..], 7);
    assert_ne!(cold, fixed[DAMAGE.start..]);

    // With a linear gain, subtracting the equally scaled stem works exactly
    // for these dyadic samples. Even separately compressing the stem cannot
    // undo the detector's effect on the other channel.
    let stem: Vec<_> = (0..FRAMES)
        .map(|i| [source.get(i).copied().unwrap_or(0.), 0.])
        .collect();
    let isolated = render(bus(), &stem, 23);
    let without = render(bus(), &excluded, 17);
    for i in 0..FRAMES {
        for c in 0..2 {
            assert_eq!(
                (0.5 * original[i][c] - 0.5 * stem[i][c]).to_bits(),
                (0.5 * excluded[i][c]).to_bits()
            );
        }
    }
    let end = source.len();
    assert_eq!(isolated[end], [0.; 2]);
    assert_ne!(
        (full[end][1] - isolated[end][1]).to_bits(),
        without[end][1].to_bits()
    );
    let mut stale = bus();
    for &frame in &original[..end] {
        stale.process_stereo(frame);
    }
    assert_ne!(stale.process_stereo(excluded[end]), without[end]);
    assert_eq!(original, mix(&left, &source));
}

fn main() {
    verify();
    println!("Both alternates match fresh renders; post-bus subtraction does not.");
}

#[test]
fn branch_order_and_history_match_independent_renders() {
    verify();
}
