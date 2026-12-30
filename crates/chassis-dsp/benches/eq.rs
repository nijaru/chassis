//! Standalone f64 EQ. Run `cargo bench -p chassis-dsp --bench eq -- --verify-only` first.

use chassis_dsp::eq::PeakingEq;
mod support;
use support::{FRAMES, Window, measure};
const LATE: usize = 393_216;

impl Window<PeakingEq, f64> {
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

    fn check(&self, _: &PeakingEq, output: &[f64]) {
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

fn main() {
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
    measure(&windows, PeakingEq::process, Window::check, |_, _, _| {});
}
