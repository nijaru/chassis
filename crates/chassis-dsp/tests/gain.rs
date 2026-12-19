//! Ordered gain evaluation, random access and setup rejection.
#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::gain::{GainEnvelope, GainError, GainPoint};

fn point(frame: u64, db: f64) -> GainPoint {
    GainPoint { frame, db }
}

#[test]
fn empty_single_and_endpoint_holds_include_trim() {
    let mut trim = GainEnvelope::<GainPoint>::new(-20., &[]).unwrap();
    let one = [point(9, 20.)];
    let mut constant = GainEnvelope::new(-20., &one).unwrap();
    for frame in [0, 9, u64::MAX] {
        assert!((trim.at(frame) - 0.1).abs() < 1e-15);
        assert_eq!(constant.at(frame).to_bits(), 1_f64.to_bits());
    }
    let points = [point(3, -14.), point(7, 6.), point(8, -14.)];
    let mut curve = GainEnvelope::new(-6., &points).unwrap();
    for (frame, db) in [
        (0, -20.),
        (3, -20.),
        (5, -10.),
        (7, 0.),
        (8, -20.),
        (99, -20.),
    ] {
        let reference = (db * core::f64::consts::LN_10 / 20.).exp();
        assert!((curve.at(frame) - reference).abs() < 1e-15);
    }
}

#[test]
fn partitions_and_out_of_order_crops_match_original_coordinates() {
    let points: Vec<_> = (0..513_u32)
        .map(|i| point(u64::from(i * 13 + 5), f64::from((i / 3) % 17) - 8.))
        .collect();
    let reference: Vec<_> = (0..6700_u32)
        .map(|t| {
            let db = if t < 5 {
                -8.
            } else {
                let k = ((t - 5) / 13).min(512);
                let a = f64::from((k / 3) % 17) - 8.;
                let b = f64::from(((k + 1).min(512) / 3) % 17) - 8.;
                a + (b - a) * f64::from((t - 5) % 13) / 13.
            };
            10_f64.powf((db - 2.5) / 20.)
        })
        .collect();
    let probe = heap::HeapProbe::start();
    let mut curve = GainEnvelope::new(-2.5, &points).unwrap();
    for range in [0..6700, 6441..6700, 19..300, 0..5, 2001..2124, 17..20] {
        let mut start = range.start;
        for chunk in reference[range].chunks(37) {
            for &expected in chunk {
                assert_eq!(curve.at(start as u64).to_bits(), expected.to_bits());
                start += 1;
            }
        }
    }
    probe.assert_empty();
}

#[test]
fn late_coordinates_preserve_short_ramps_and_exact_anchors() {
    let end = u64::MAX;
    let points = [point(0, -40.), point(end - 2, -20.), point(end, 0.)];
    let mut gain = GainEnvelope::new(0., &points).unwrap();
    assert_eq!(gain.at(end).to_bits(), 1_f64.to_bits());
    assert!((gain.at(end - 1) - 0.1_f64.sqrt()).abs() < 1e-15);
    assert!((gain.at(end - 2) - 0.1).abs() < 1e-15);
    assert!((gain.at(0) - 0.01).abs() < 1e-15);
}

#[test]
fn invalid_order_and_unrepresentable_levels_fail_at_setup() {
    for frame in [4, 5] {
        assert_eq!(
            GainEnvelope::new(0., &[point(5, 0.), point(frame, 0.)]).unwrap_err(),
            GainError::Order
        );
    }
    for db in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -7000., 7000.] {
        assert_eq!(
            GainEnvelope::<GainPoint>::new(db, &[]).unwrap_err(),
            GainError::Level
        );
        assert_eq!(
            GainEnvelope::new(0., &[point(0, 0.), point(1, db)]).unwrap_err(),
            GainError::Level
        );
    }
    assert_eq!(
        GainEnvelope::new(4000., &[point(0, 3000.)]).unwrap_err(),
        GainError::Level
    );
}
