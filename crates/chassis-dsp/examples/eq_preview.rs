//! Render two mono paths and replay their history for an exact preview.

use chassis_dsp::eq::{EqError, PeakingEq};

fn mix(a: &mut [f64], b: &mut [f64], block: usize) -> Result<(), EqError> {
    assert_eq!(a.len(), b.len());
    let mut low = PeakingEq::new(48_000., 250., 0.7, -4.)?;
    let mut high = PeakingEq::new(48_000., 4_000., 2., 3.)?;
    for (left, right) in a.chunks_mut(block).zip(b.chunks_mut(block)) {
        low.process(left);
        high.process(right);
        for (out, &other) in left.iter_mut().zip(right.iter()) {
            *out += other;
        }
    }
    Ok(())
}

fn main() -> Result<(), EqError> {
    let mut a = [0.; 256];
    let mut b = [0.; 256];
    a[62] = 0.5;
    b[63] = -0.25;
    b[130] = 0.125;
    let mut full = a;
    let mut other = b;
    mix(&mut full, &mut other, 256)?;

    // The impulses before the selection still contribute to its first sample.
    let selection = 64..191;
    mix(&mut a[..selection.end], &mut b[..selection.end], 17)?;
    assert!(full[selection.start].abs() > 1e-6);
    assert_eq!(&a[selection.clone()], &full[selection]);
    println!("Replayed EQ preview matches the full mix crop.");
    Ok(())
}
