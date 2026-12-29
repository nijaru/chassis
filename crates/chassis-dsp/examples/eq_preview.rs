//! Render two mono paths and replay their history for an exact preview.

use chassis_dsp::eq::{EqError, PeakingEq};
use chassis_dsp::meter::difference;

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
    let expected = &full[selection.clone()];
    let mut cold = a;
    let mut cold_b = b;
    mix(
        &mut cold[selection.clone()],
        &mut cold_b[selection.clone()],
        17,
    )?;
    let error = difference(expected, &cold[selection.clone()]).unwrap();
    assert!(error.peak > 1e-6);
    println!(
        "Cold start: peak {:.6} at source frame {}, RMS {:.6}.",
        error.peak,
        selection.start + error.peak_index.unwrap(),
        error.rms
    );

    mix(&mut a[..selection.end], &mut b[..selection.end], 17)?;
    assert!(full[selection.start].abs() > 1e-6);
    let replay = &a[selection];
    assert_eq!(difference(expected, replay).unwrap().peak_index, None);
    assert_eq!(replay, expected);
    println!("Replayed EQ preview matches the full mix crop.");
    Ok(())
}
