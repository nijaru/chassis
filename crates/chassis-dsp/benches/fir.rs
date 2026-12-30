//! Prepared mono f64 processing. Run `cargo bench -p chassis-dsp --bench fir -- --verify-only` first.

mod support;

use chassis_dsp::fir::{ComplementaryFir, Fir, blackman_low_pass};
use support::{FRAMES, Window, measure};

#[derive(Clone)]
enum Kernel<'a> {
    Direct(Fir<'a>),
    Split {
        filter: ComplementaryFir<'a>,
        high: Vec<f64>,
        written: usize,
    },
}

impl Kernel<'_> {
    fn process(&mut self, low: &mut [f64]) {
        match self {
            Self::Direct(filter) => filter.process(low),
            Self::Split {
                filter,
                high,
                written,
            } => {
                let end = *written + low.len();
                filter.process(low, &mut high[*written..end]).unwrap();
                *written = end;
            }
        }
    }
}

// Scatter each weighted input forward, wrapping the tail into the start.
// The timed stream starts with the same period's suffix in its history.
fn reference(dry: &[f64], taps: &[f64]) -> Vec<f64> {
    let mut out = vec![0.; FRAMES];
    for (k, &tap) in taps.iter().enumerate() {
        let (head, rest) = out.split_at_mut(k);
        for (y, x) in rest.iter_mut().chain(head).zip(dry) {
            *y += tap * x;
        }
    }
    out
}

fn check(window: &Window<Kernel<'_>, f64>, kernel: &Kernel<'_>, low: &[f64]) {
    for (i, (&actual, &expected)) in low.iter().zip(&window.reference).enumerate() {
        assert!((actual - expected).abs() < 3e-15, "{} low {i}", window.name);
    }
    if let Kernel::Split {
        filter,
        high,
        written,
    } = kernel
    {
        assert_eq!(*written, FRAMES);
        let delay = filter.delay();
        for (i, &actual) in high.iter().enumerate() {
            let aligned = window.dry[(FRAMES + i - delay) % FRAMES];
            let expected = aligned - window.reference[i];
            assert!(
                (actual - expected).abs() < 3e-15,
                "{} high {i}",
                window.name
            );
        }
    }
}

fn main() {
    let mut seed = 0x1234_5678_u32;
    let dry: Vec<_> = (0..FRAMES)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            f64::from(seed) / f64::from(u32::MAX) - 0.5
        })
        .collect();
    let mut windows = Vec::new();
    for (n, direct_name, split_name) in [
        (33, "direct-33", "split-33"),
        (65, "direct-65", "split-65"),
        (129, "direct-129", "split-129"),
    ] {
        let mut taps = vec![0.; n];
        blackman_low_pass(0.125, &mut taps).unwrap();
        let expected = reference(&dry, &taps);
        let mut direct = Fir::new(taps.clone()).unwrap();
        let mut split = ComplementaryFir::new(taps).unwrap();
        assert_eq!(split.delay(), n / 2);
        direct.prime(&dry);
        split.prime(&dry);
        windows.push(Window {
            name: direct_name,
            start: Kernel::Direct(direct),
            dry: dry.clone(),
            reference: expected.clone(),
        });
        windows.push(Window {
            name: split_name,
            start: Kernel::Split {
                filter: split,
                high: vec![f64::NAN; FRAMES],
                written: 0,
            },
            dry: dry.clone(),
            reference: expected,
        });
    }
    measure(&windows, Kernel::process, check, |_, _, _| {});
}
