//! Linked f64 stereo compressor. Use `--verify-only` to check partitions without timing.

mod support;

use chassis_dsp::dynamics::Compressor;
use support::{FRAMES, Window, measure};

type Frame = [f64; 2];
type Stream = Window<Compressor, Frame>;
const LOUD: Frame = [1., -0.25];
const QUIET: Frame = [0.0625, -0.03125];
const SILENCE: Frame = [0.; 2];

fn stream(name: &'static str, start: &Compressor, dry: Vec<Frame>) -> Stream {
    let mut reference = start.clone();
    let reference = dry
        .iter()
        .map(|&frame| reference.process_stereo(frame))
        .collect();
    Window {
        name,
        start: start.clone(),
        dry,
        reference,
    }
}

// A silent output alone cannot distinguish a running detector from a frozen one.
// Probe the next frame on a copy so these observations never advance the stream.
fn probe(processor: &Compressor) -> Frame {
    processor.clone().process_stereo(QUIET)
}

fn check_history(shadow: &mut Compressor, actual: &Compressor, dry: &[Frame]) {
    for &frame in dry {
        shadow.process_stereo(frame);
    }
    assert_eq!(
        probe(actual).map(f64::to_bits),
        probe(shadow).map(f64::to_bits)
    );
}

fn check(window: &Stream, _: &Compressor, output: &[Frame]) {
    for (i, (&actual, &expected)) in output.iter().zip(&window.reference).enumerate() {
        assert!(actual.into_iter().all(f64::is_finite));
        assert_eq!(
            actual.map(f64::to_bits),
            expected.map(f64::to_bits),
            "{} frame {i}",
            window.name
        );
    }
}

fn main() {
    let compressor = Compressor::new(48_000., -18., 4., 5., 100.).unwrap();
    let bypass = Compressor::new(48_000., -18., 1., 5., 100.).unwrap();
    let mut primed = compressor.clone();
    for _ in 0..48_000 {
        primed.process_stereo(LOUD);
    }
    let mut decay = primed.clone();
    for i in 0..=FRAMES {
        if matches!(i, 0 | 4800 | FRAMES) {
            let gain = probe(&decay)[0] / QUIET[0];
            println!("after {i} silent frames: next-frame gain={gain:.12}");
        }
        if i < FRAMES {
            decay.process_stereo(SILENCE);
        }
    }
    assert!(probe(&primed)[0] < probe(&decay)[0] && probe(&decay)[0] < QUIET[0]);

    // Burst boundaries move relative to all four power-of-two block sizes.
    let bursts: Vec<_> = (0..FRAMES)
        .map(|i| match i % 1994 {
            0..=95 => LOUD,
            997..=1092 => [0.25, -1.],
            _ => QUIET,
        })
        .collect();
    let windows = [
        stream("bursts", &compressor, bursts.clone()),
        stream("above", &primed, vec![LOUD; FRAMES]),
        stream("below", &compressor, vec![QUIET; FRAMES]),
        stream("release", &primed, vec![SILENCE; FRAMES]),
        stream("silence", &compressor, vec![SILENCE; FRAMES]),
        stream("bypass", &bypass, bursts),
    ];
    measure(
        &windows,
        Compressor::process_stereo_block,
        check,
        check_history,
    );
}
