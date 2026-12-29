//! Ordered gain evaluation, random access and setup rejection.
#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::gain::{
    GainEnvelope, GainError, GainPoint, amplitude_to_db, db_to_amplitude, reduction_db,
};

#[test]
fn paired_samples_measure_magnitude_not_polarity() {
    let probe = heap::HeapProbe::start();
    for input in [-0.5_f32, 0.5] {
        for sign in [-1., 1.] {
            assert_eq!(reduction_db(input, sign * 0.5).unwrap().to_bits(), 0);
            for (output, expected) in [
                (0.05, 20.),
                (5., -20.),
                (0.25, 20. * core::f64::consts::LOG10_2),
            ] {
                let db = reduction_db(input, sign * output).unwrap();
                assert!((db - expected).abs() < 1e-13);
                assert_eq!(reduction_db(sign * output, input), Some(-db));
            }
        }
    }
    probe.assert_empty();
}

#[test]
fn paired_samples_resolve_adjacent_values_and_unrepresentable_ratios() {
    let probe = heap::HeapProbe::start();
    // For a power of two, the next value is larger by a relative epsilon.
    // The omitted quadratic term in ln(1 + epsilon) is below 3e-32.
    let tiny_db = 20. * f64::EPSILON / core::f64::consts::LN_10;
    for base in [f64::MIN_POSITIVE, 1., 2_f64.powi(1023)] {
        let db = reduction_db(base.next_up(), base).unwrap();
        assert!((db - tiny_db).abs() < 1e-30);
        assert_eq!(reduction_db(base, base.next_up()), Some(-db));
    }
    let smallest = f64::from_bits(1);
    for (high, low, octaves) in [
        (f64::from_bits(2), smallest, 1.),
        (f64::MIN_POSITIVE, smallest, 52.),
        (1., smallest, 1074.),
        (2_f64.powi(1023), smallest, 2097.),
        // MAX is just below 2^1024; the dB difference rounds away here.
        (f64::MAX, smallest, 2098.),
    ] {
        let db = reduction_db(high, low).unwrap();
        assert!((db - octaves * 20. * core::f64::consts::LOG10_2).abs() < 1e-11);
        assert_eq!(reduction_db(low, high), Some(-db));
    }
    probe.assert_empty();
}

#[test]
fn silent_input_is_unobservable_and_muted_output_has_no_floor() {
    let probe = heap::HeapProbe::start();
    for zero in [0., -0.] {
        assert_eq!(reduction_db(zero, 0.), None);
        assert_eq!(reduction_db(zero, -1.), None);
        assert_eq!(reduction_db(-1., zero), Some(f64::INFINITY));
    }
    for bad in [f64::NAN, f64::NEG_INFINITY, f64::INFINITY] {
        assert_eq!(reduction_db(bad, 0.), None);
        assert_eq!(reduction_db(bad, 1.), None);
        assert_eq!(reduction_db(1., bad), None);
    }
    probe.assert_empty();
}

#[test]
fn amplitude_ratios_use_twenty_decibels_per_decade() {
    let probe = heap::HeapProbe::start();
    for (ratio, db) in [
        (0.001, -60.),
        (0.1, -20.),
        (0.5, -20. * core::f64::consts::LOG10_2),
        (1., 0.),
        (2., 20. * core::f64::consts::LOG10_2),
        (10., 20.),
    ] {
        assert!((amplitude_to_db(ratio) - db).abs() < 1e-13);
        assert!((db_to_amplitude(db) / ratio - 1.).abs() < 1e-14);
    }
    for ratio in [f64::MIN_POSITIVE, 1e-150, 0.25, 1., 3., 1e150, 1e308] {
        let restored = db_to_amplitude(amplitude_to_db(ratio));
        assert!((restored / ratio - 1.).abs() < 5e-13);
    }
    probe.assert_empty();
}

#[test]
fn conversions_do_not_clamp_or_imply_a_display_floor() {
    for zero in [0., -0.] {
        assert_eq!(amplitude_to_db(zero).to_bits(), f64::NEG_INFINITY.to_bits());
    }
    for invalid in [-1., f64::NEG_INFINITY, f64::NAN] {
        assert!(amplitude_to_db(invalid).is_nan());
    }
    assert_eq!(
        amplitude_to_db(f64::INFINITY).to_bits(),
        f64::INFINITY.to_bits()
    );
    assert!(amplitude_to_db(f64::MAX).is_finite());
    let smallest_db = amplitude_to_db(f64::from_bits(1));
    assert!((smallest_db + 1074. * 20. * core::f64::consts::LOG10_2).abs() < 1e-10);
    assert!(db_to_amplitude(f64::NAN).is_nan());
    for db in [f64::NEG_INFINITY, -7000.] {
        assert_eq!(db_to_amplitude(db).to_bits(), 0);
    }
    for db in [f64::INFINITY, 7000.] {
        assert_eq!(db_to_amplitude(db).to_bits(), f64::INFINITY.to_bits());
    }
    assert!(db_to_amplitude(-6400.).is_subnormal());
}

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
