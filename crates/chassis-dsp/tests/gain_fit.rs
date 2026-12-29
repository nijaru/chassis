//! Aligned gain estimates and direct residual measurements.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    gain::{GainFit, fit},
    response::locate_probe,
};
use heap::HeapProbe;

#[test]
fn delayed_inverted_probe_recovers_signed_gain_and_orthogonal_noise() {
    let probe = [1_f32, -0.5, 0., 1., 0.25, -1., -0.5, 0.];
    let guard = HeapProbe::start();
    for gain in [-2., 0.25, 1.] {
        for noise in [0., 0.125, 2_f64.powi(-42)] {
            let mut capture = [0.; 23];
            for (i, &x) in probe.iter().enumerate() {
                capture[i + 7] = gain * f64::from(x);
            }
            // Opposite errors on equal inputs cancel in the dot product.
            capture[7] += noise;
            capture[10] -= noise;
            let hit = locate_probe(&probe, &capture).unwrap();
            assert_eq!(hit.offset, 7);
            let aligned = &capture[hit.offset..hit.offset + probe.len()];
            let result = fit(&probe, aligned).unwrap();
            assert!((result.gain - gain).abs() < 1e-15);
            // Two errors in eight frames. The weak case disappears if
            // computed by subtracting the model energy from output energy.
            assert!((result.residual_rms - noise / 2.).abs() <= noise * 1e-6);
        }
    }
    guard.assert_empty();
}

#[test]
fn least_squares_weights_louder_frames_and_keeps_silent_frame_errors() {
    let guard = HeapProbe::start();
    // [1, 2] -> [3, 1] has gain 1 and residual [2, -1]. Including
    // the zero input gives RMS sqrt((4 + 1 + 1) / 3), not a mean ratio.
    let result = fit(&[1., 2., 0.], &[3_f32, 1., 1.]).unwrap();
    assert!((result.gain - 1.).abs() < 1e-15);
    assert!((result.residual_rms - 2_f64.sqrt()).abs() < 1e-15);
    let result = fit(&[1., 0.], &[0., 2.]).unwrap();
    assert_eq!(result.gain.to_bits(), 0);
    assert!((result.residual_rms - 2_f64.sqrt()).abs() < 1e-15);
    let tiny = f64::from_bits(1);
    let result = fit(&[tiny, 0.], &[tiny, f64::MAX]).unwrap();
    assert_eq!(result.gain.to_bits(), 1_f64.to_bits());
    assert!((result.residual_rms / f64::MAX - 0.5_f64.sqrt()).abs() < 1e-15);
    guard.assert_empty();
}

#[test]
fn extreme_levels_preserve_representable_fits() {
    let guard = HeapProbe::start();
    let tiny = f64::from_bits(1);
    for scale in [tiny, f64::MIN_POSITIVE, 1e-160, 1e160, f64::MAX] {
        let x = [scale, 0., -scale];
        assert_eq!(
            fit(&x, &[-scale, 0., scale]),
            Some(GainFit {
                gain: -1.,
                residual_rms: 0.
            })
        );
    }
    // The peak ratio overflows, but only half of it is correlated.
    let result = fit(&[0.5, 0.5], &[f64::MAX, 0.]).unwrap();
    assert_eq!(result.gain.to_bits(), f64::MAX.to_bits());
    assert_eq!(result.residual_rms.to_bits(), (f64::MAX / 2.).to_bits());
    // Peak ratio rounds to zero; the fitted multiplier rounds up.
    let result = fit(&[2., 1.], &[tiny, tiny]).unwrap();
    assert_eq!(result.gain.to_bits(), tiny.to_bits());
    // The predicted first output overflows if rounded before subtraction.
    let result = fit(&[2., 1.], &[f64::MAX; 2]).unwrap();
    assert!((result.gain / f64::MAX - 0.6).abs() < 1e-15);
    assert!((result.residual_rms / f64::MAX - 0.1_f64.sqrt()).abs() < 1e-15);
    guard.assert_empty();
}

#[test]
fn missing_reference_differs_from_a_muted_output() {
    let guard = HeapProbe::start();
    assert_eq!(fit::<f64, f64>(&[], &[]), None);
    assert_eq!(fit(&[1., 2.], &[1.]), None);
    assert_eq!(fit(&[0., -0.], &[1., 0.]), None);
    assert_eq!(
        fit(&[1., -1.], &[0., 0.]),
        Some(GainFit {
            gain: 0.,
            residual_rms: 0.
        })
    );
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(fit(&[1., bad], &[0., 0.]), None);
        assert_eq!(fit(&[1., 0.], &[1., bad]), None);
    }
    assert_eq!(fit(&[0.5], &[f64::MAX]), None);
    assert_eq!(fit(&[1., 1., 1., -1.], &[f64::MAX; 4]), None);
    guard.assert_empty();
}
