//! Serial FIR rendering and independent frequency-domain checks.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    fir::{Fir, FirError, blackman_low_pass, cascade, lagrange_delay, sample_peak_gain},
    response::from_impulse,
};
use heap::HeapProbe;

#[test]
fn impulse_order_length_and_cancellation() {
    let guard = HeapProbe::start();
    let h = [1., -2., 3., 0.];
    let mut out = [99.; 4];
    for (a, b) in [(&h[..], &[1.][..]), (&[1.][..], &h[..])] {
        cascade(a, b, &mut out).unwrap();
        assert_eq!(out.map(f64::to_bits), h.map(f64::to_bits));
    }
    cascade(&h, &[0.], &mut out).unwrap();
    assert!(out.iter().all(|x| x.abs() == 0.));
    cascade(&[0., 1.], &[2., -3., 0.], &mut out).unwrap();
    assert_eq!(
        out.map(f64::to_bits),
        [0_f64, 2., -3., 0.].map(f64::to_bits)
    );
    let mut wide = [0.; 5];
    cascade(&[1e30, 1., -1e30], &[1.; 3], &mut wide).unwrap();
    assert_eq!(wide[2].to_bits(), 1_f64.to_bits());
    guard.assert_empty();
}

#[test]
fn rejection_preserves_every_slot_even_on_last_product_overflow() {
    use FirError::{CascadeLength, CascadeOverflow, Empty, NonFinite};
    let guard = HeapProbe::start();
    let cases: &[(&[f64], &[f64], FirError)] = &[
        (&[], &[1.], Empty),
        (&[1.], &[], Empty),
        (&[f64::NAN], &[1.; 3], NonFinite),
        (&[1.; 3], &[f64::INFINITY], NonFinite),
        (&[1.], &[1.], CascadeLength),
        (&[1.; 3], &[1.; 2], CascadeLength),
        (&[1., f64::MAX], &[0., 2.], CascadeOverflow),
        (&[f64::MAX; 2], &[1., 1.], CascadeOverflow),
    ];
    let original = [f64::NAN, -0., 17.];
    let mut out = original;
    for &(a, b, error) in cases {
        assert_eq!(cascade(a, b, &mut out), Err(error));
        assert_eq!(out.map(f64::to_bits), original.map(f64::to_bits));
    }
    assert_eq!(cascade(&[1.], &[1.], &mut []), Err(CascadeLength));
    guard.assert_empty();
}

fn check_serial(a: &[f64], b: &[f64]) {
    let mut first = Fir::new(a).unwrap();
    let mut second = Fir::new(b).unwrap();
    let mut h = vec![0.; a.len() + b.len() - 1];
    cascade(a, b, &mut h).unwrap();
    let mut combined = Fir::new(&h).unwrap();
    assert_eq!(
        combined.drain_samples(),
        first.drain_samples() + second.drain_samples()
    );
    let mut serial: Vec<_> = (0..257)
        .map(|n| f64::from(n * 37 % 53 - 26) / 26.)
        .collect();
    let mut actual = serial.clone();
    serial.resize(serial.len() + first.drain_samples(), 0.);
    first.process(&mut serial);
    serial.resize(serial.len() + second.drain_samples(), 0.);
    second.process(&mut serial);
    actual.resize(serial.len(), 0.);
    for block in actual.chunks_mut(11) {
        combined.process(block);
    }
    for (x, y) in actual.into_iter().zip(serial) {
        assert!((x - y).abs() < 2e-15);
    }
    for i in 0..=256 {
        let f = f64::from(i) / 512.;
        let (ar, ai) = from_impulse(a, f).unwrap();
        let (br, bi) = from_impulse(b, f).unwrap();
        let (re, im) = from_impulse(&h, f).unwrap();
        assert!((re - (ar * br - ai * bi)).hypot(im - (ar * bi + ai * br)) < 2e-15);
    }
}

#[test]
fn complete_drains_and_complex_products_in_both_orders() {
    let mut low = [0.; 65];
    blackman_low_pass(0.125, &mut low).unwrap();
    let delay = lagrange_delay(0.25).unwrap();
    check_serial(&low, &delay);
    check_serial(&delay, &low);
    check_serial(&[0.5, -0.25], &[1., 0., -1., 0.125]);
    check_serial(&[2.], &[-0.5]);
}

#[test]
fn sign_matched_input_reaches_combined_peak_below_product_bound() {
    let mut low = [0.; 65];
    blackman_low_pass(0.125, &mut low).unwrap();
    let delay = lagrange_delay(0.5).unwrap();
    let mut h = [0.; 68];
    let guard = HeapProbe::start();
    cascade(&low, &delay, &mut h).unwrap();
    let gain = sample_peak_gain(&h).unwrap();
    let bound = sample_peak_gain(&low).unwrap() * sample_peak_gain(&delay).unwrap();
    guard.assert_empty();
    let mut input = h.map(f64::signum);
    input.reverse();
    let mut serial = input;
    Fir::new(&low).unwrap().process(&mut serial);
    Fir::new(&delay).unwrap().process(&mut serial);
    Fir::new(&h).unwrap().process(&mut input);
    assert!((serial[67] - gain).abs() < 1e-15);
    assert!((input[67] - gain).abs() < 1e-15);
    assert!(gain < bound);
    assert!((gain - 1.615_694_79).abs() < 1e-8);
    assert!((bound - 1.958_985_49).abs() < 1e-8);
}
