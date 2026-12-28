//! Finite-stream framing, energy and reconstruction references.
#![cfg(feature = "spectral")]

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::spectral::{
    Analyzer, ChannelAnalyzer, Complex64, OutputError, Preview, Spectrum, Transform, VisitCounts,
    WindowTiming,
};

#[test]
fn window_support_and_edit_positions_include_partial_and_final_hops() {
    let mut analysis = Analyzer::new(8).unwrap();
    let mut transform = Transform::new(8).unwrap();
    for len in 0..=21_u64 {
        let input = vec![0.; usize::try_from(len).unwrap()];
        let mut frames = Vec::new();
        let mut edits = Vec::new();
        let whole = analysis.visits(input.len()).unwrap();
        for block in input.chunks(3) {
            let predicted = analysis.visits(block.len()).unwrap();
            let before = frames.len();
            analysis.push(block, |s| {
                assert!(!s.timing().requires_finish());
                frames.push(s.timing());
            });
            assert_eq!(frames.len() - before, predicted.push);
            assert_eq!(analysis.visits(0).unwrap().finish, predicted.finish);
            transform.push(block, |t, _| edits.push(t), |_| {});
        }
        assert_eq!(frames.len(), whole.push);
        analysis.finish(|s| {
            assert!(s.timing().requires_finish());
            frames.push(s.timing());
        });
        assert_eq!(frames.len() - whole.push, whole.finish);
        assert_eq!(analysis.visits(0), Some(VisitCounts { push: 0, finish: 0 }));
        analysis.finish(|_| panic!("duplicate finish"));
        transform.finish(|t, _| edits.push(t), |_| {});
        assert_eq!(frames, edits);
        assert_eq!(frames.len() as u64, len.div_ceil(4) + u64::from(len != 0));
        for (j, t) in frames.into_iter().enumerate() {
            let center = j as u64 * 4;
            assert_eq!(t.center(), center);
            assert_eq!(t.frame_index(), j as u64);
            assert_eq!(t.window(), i128::from(center) - 4..i128::from(center) + 4);
            assert_eq!(t.input(), center.saturating_sub(4)..len.min(center + 4));
            assert_eq!(t.requires_finish(), center + 4 > len);
        }
    }
}

#[test]
fn short_feature_destination_can_retry_before_consuming_partial_history() {
    fn store(plan: &mut Analyzer, input: &[f64], slots: &mut [f64]) -> Result<(), VisitCounts> {
        let count = plan.visits(input.len()).unwrap();
        if count.push + count.finish > slots.len() {
            return Err(count);
        }
        let mut remaining = slots.iter_mut();
        let mut record = |s: Spectrum<'_>| *remaining.next().unwrap() = s.energies().sum();
        plan.push(input, &mut record);
        plan.finish(record);
        Ok(())
    }

    let mut plan = Analyzer::new(8).unwrap();
    let input = [1., 2., 3., 4., 5., 6., 7., 8., 9.];
    let mut features = [-1.; 4];
    let probe = heap::HeapProbe::start();
    plan.push(&input[..3], |_| panic!("early frame"));
    assert_eq!(
        store(&mut plan, &input[3..], &mut features[..3]),
        Err(VisitCounts { push: 2, finish: 2 })
    );
    assert!(features.iter().all(|&x| x < 0.));
    store(&mut plan, &input[3..], &mut features).unwrap();
    assert!((features.iter().sum::<f64>() - 285.).abs() < 1e-12);
    probe.assert_empty();
}

#[test]
fn visit_counts_respect_both_storage_and_remaining_clock_limits() {
    let mut single = Analyzer::new(2).unwrap();
    let mut partial = Analyzer::new(8).unwrap();
    let probe = heap::HeapProbe::start();
    assert_eq!(single.visits(usize::MAX), None);
    assert_eq!(
        single.visits(usize::MAX - 1),
        Some(VisitCounts {
            push: usize::MAX - 1,
            finish: 1
        })
    );
    single.push(&[1.], |_| {});
    partial.push(&[1.; 3], |_| panic!("early frame"));
    #[cfg(target_pointer_width = "64")]
    {
        assert_eq!(single.visits(usize::MAX - 1), None);
        assert!(single.visits(usize::MAX - 2).is_some());
        let limit = (usize::MAX / 4 - 1) * 4;
        assert_eq!(partial.visits(limit - 3).unwrap().finish, 1);
        assert_eq!(partial.visits(limit - 2), None);
        assert_eq!(partial.visits(usize::MAX), None);
    }
    #[cfg(target_pointer_width = "32")]
    assert_eq!(partial.visits(usize::MAX).unwrap().push, usize::MAX / 4 + 1);
    assert_eq!(partial.visits(1), Some(VisitCounts { push: 1, finish: 1 }));
    probe.assert_empty();
}

#[test]
fn preview_bounds_use_the_prepared_grid_without_disturbing_history() {
    let mut plan = Transform::new(8).unwrap();
    let probe = heap::HeapProbe::start();
    plan.push(
        &[1., 2., 3.],
        |_, _| panic!("early frame"),
        |_| panic!("early hop"),
    );
    for (selection, input, crop, first_frame) in [
        (0..0, 0..0, 0..0, 0),
        (0..1, 0..8, 0..1, 0),
        (7..9, 0..16, 7..9, 0),
        (8..12, 4..16, 4..8, 1),
        (12..13, 8..19, 4..5, 2),
        (18..19, 12..19, 6..7, 3),
        (19..19, 19..19, 0..0, 4),
    ] {
        assert_eq!(
            plan.preview(selection, 19),
            Some(Preview {
                input,
                crop,
                first_frame
            })
        );
    }
    assert!(plan.preview(0..0, 0).unwrap().input.is_empty());
    assert!(plan.preview(20..20, 19).is_none());
    assert!(plan.preview(0..20, 19).is_none());
    assert!(
        plan.preview(std::ops::Range { start: 2, end: 1 }, 19)
            .is_none()
    );
    let mut frames = [0, 4].into_iter();
    let mut output = [0.; 3];
    plan.finish(
        |t, _| assert_eq!(frames.next(), Some(t.center())),
        |hop| output.copy_from_slice(hop),
    );
    assert!(frames.next().is_none());
    for (actual, expected) in output.into_iter().zip([1., 2., 3.]) {
        assert!((actual - expected).abs() < 1e-12);
    }
    probe.assert_empty();
}

#[test]
fn preview_near_the_position_limit_uses_a_local_clock() {
    let end = usize::MAX;
    for hop in [1, 4, 32_768] {
        let mut plan = Transform::new(2 * hop).unwrap();
        let probe = heap::HeapProbe::start();
        let tail = plan.preview(end - 1..end, end).unwrap();
        assert_eq!(tail.input.end, end);
        assert_eq!(tail.input.start % hop, 0);
        assert_eq!(tail.crop, tail.input.len() - 1..tail.input.len());
        assert!(tail.input.len() <= 2 * hop);
        assert_eq!(tail.first_frame, (end.div_ceil(hop) - 2) as u64);
        #[cfg(target_pointer_width = "64")]
        {
            let limit = (end / hop - 1) * hop;
            assert!(plan.preview(0..limit, limit).is_some());
            assert!(plan.preview(0..limit + 1, limit + 1).is_none());
        }
        if hop == 1 {
            let mut absolute = [end as u64 - 2, end as u64 - 1, end as u64].into_iter();
            let mut edit = |time: WindowTiming, _: &mut [Complex64]| {
                assert_eq!(absolute.next(), Some(tail.first_frame + time.frame_index()));
            };
            plan.push(&[0.5, 1.], &mut edit, |_| {});
            plan.finish(edit, |_| {});
            assert!(absolute.next().is_none());
        }
        probe.assert_empty();
    }
}

#[test]
fn serial_workspace_preserves_independent_frames_without_reallocation() {
    assert!(ChannelAnalyzer::new(8, 0).is_none());
    assert!(ChannelAnalyzer::new(7, 2).is_none());
    for size in [2, 8, 512, 65_536] {
        let inputs = [
            (0..size + 3)
                .map(|i| (f64::from(u32::try_from(i).unwrap()) * 0.3).sin())
                .collect::<Vec<_>>(),
            vec![-0.25; size / 2 + 1],
        ];
        let expected = inputs.each_ref().map(|samples| {
            let mut frames = Vec::new();
            let mut mono = Analyzer::new(size).unwrap();
            let mut save =
                |frame: Spectrum<'_>| frames.push((frame.timing(), frame.bins().to_vec()));
            mono.push(samples, &mut save);
            mono.finish(save);
            frames
        });
        let mut streams = ChannelAnalyzer::new(size, 2).unwrap();
        let mut indices = [0; 2];
        let probe = heap::HeapProbe::start();
        let mut check = |ch: usize, s: Spectrum<'_>| {
            assert_eq!(s.timing(), expected[ch][indices[ch]].0);
            assert_eq!(s.bins(), expected[ch][indices[ch]].1);
            indices[ch] += 1;
        };
        streams.push(0, &inputs[0][..size - 1], |s| check(0, s));
        streams.push(1, &inputs[0], |_| {});
        let retained = streams.visits(0, inputs[0].len() - (size - 1)).unwrap();
        streams.reset(1);
        assert_eq!(
            streams.visits(1, 0),
            Some(VisitCounts { push: 0, finish: 0 })
        );
        assert_eq!(
            streams.visits(0, inputs[0].len() - (size - 1)),
            Some(retained)
        );
        for block in inputs[1].chunks(37) {
            streams.push(1, block, |s| check(1, s));
        }
        streams.finish(1, |s| check(1, s));
        assert_eq!(streams.visits(1, 0).unwrap().finish, 0);
        streams.finish(1, |_| panic!("duplicate drain"));
        streams.push(0, &inputs[0][size - 1..], |s| check(0, s));
        assert_eq!(streams.visits(0, 0).unwrap().finish, retained.finish);
        streams.finish(0, |s| check(0, s));
        probe.assert_empty();
        assert_eq!(indices, expected.each_ref().map(Vec::len));
    }
}

fn render(
    input: &[f64],
    size: usize,
    chunk: usize,
    mut edit: impl FnMut(&mut [Complex64]),
) -> Vec<f64> {
    let mut plan = Transform::new(size).unwrap();
    let mut output = Vec::new();
    let mut collect = |x: &[f64]| output.extend_from_slice(x);
    for block in input.chunks(chunk) {
        plan.push(block, |_, bins| edit(bins), &mut collect);
    }
    plan.finish(|_, bins| edit(bins), collect);
    assert_eq!(input.len(), output.len());
    output
}

fn check(input: &[f64], size: usize) {
    let mut plan = Analyzer::new(size).unwrap();
    let mut count = 0;
    let mut energy = 0.;
    let mut visit = |frame: Spectrum<'_>| {
        assert_eq!(frame.bins().len(), size / 2 + 1);
        count += 1;
        energy += frame.energies().sum::<f64>();
    };
    for block in input.chunks(7) {
        plan.push(block, &mut visit);
    }
    plan.finish(visit);
    assert_eq!(
        count,
        input.len().div_ceil(size / 2) + usize::from(!input.is_empty())
    );
    let reference = input.iter().map(|x| x * x).sum::<f64>();
    assert!((energy - reference).abs() < 1e-12 * reference.max(1.));
    let output = render(input, size, 13, |_| {});
    assert_eq!(output, render(input, size, usize::MAX, |_| {}));
    for (x, y) in input.iter().zip(output) {
        assert!((x - y).abs() < 1e-12);
    }
}

#[test]
fn identity_and_parseval_include_both_edges() {
    for size in [2, 8, 64, 256] {
        for len in [0, 1, 2, 31, 32, 33, 64, 97, 513] {
            let mut samples = vec![0.; len];
            check(&samples, size);
            if len != 0 {
                samples[0] = 1.;
                check(&samples, size);
                samples[0] = 0.;
                samples[len - 1] = -1.;
                check(&samples, size);
            }
            for omega in [0., 0.37, std::f64::consts::PI] {
                for (x, k) in samples.iter_mut().zip(0..) {
                    *x = (f64::from(k) * omega).cos();
                }
                check(&samples, size);
            }
        }
    }
}

#[test]
fn impulse_energy_counts_dc_and_nyquist_once() {
    let mut plan = Analyzer::new(8).unwrap();
    let mut energies = [0.; 5];
    plan.push(&[1.], |_| panic!("incomplete first frame"));
    plan.finish(|frame| {
        for (sum, contribution) in energies.iter_mut().zip(frame.energies()) {
            *sum += contribution;
        }
    });
    for (actual, expected) in energies.into_iter().zip([0.125, 0.25, 0.25, 0.25, 0.125]) {
        assert!((actual - expected).abs() < 1e-12);
    }
}

#[test]
fn phases_match_scipy_short_time_fft() {
    // SciPy 1.18.1, ShortTimeFFT(sin(pi*(arange(64)+.5)/64), 32, 1,
    // phase_shift=None).stft(cos(arange(97)*.37))[3].
    let expected = [
        (-6.101_779_171_055_319, -5.628_088_405_072_988),
        (-8.099_702_592_068_496, 7.652_015_727_203_013),
        (-0.878_177_184_910_542_1, 11.046_714_887_696_42),
        (9.606_463_101_789_494, 1.097_852_611_998_278_8),
        (-0.014_024_967_646_591_965, 0.),
    ];
    let input: Vec<_> = (0..97).map(|k| (f64::from(k) * 0.37).cos()).collect();
    let mut plan = Analyzer::new(64).unwrap();
    let mut actual = Vec::new();
    plan.push(&input, |x| actual.push(x.bins()[3]));
    plan.finish(|x| actual.push(x.bins()[3]));
    assert_eq!(actual.len(), expected.len());
    for (bin, (re, im)) in actual.into_iter().zip(expected) {
        assert!((bin - Complex64::new(re, im)).norm() < 1e-12);
    }
}

#[test]
fn complementary_bin_edits_recombine() {
    let input: Vec<_> = (0..233).map(|k| (f64::from(k) * 0.37).cos()).collect();
    let kept = render(&input, 64, 5, |bins| {
        for x in &mut bins[2..6] {
            *x *= 0.25;
        }
    });
    let removed = render(&input, 64, 32, |bins| {
        for (i, x) in bins.iter_mut().enumerate() {
            *x *= if (2..6).contains(&i) { 0.75 } else { 0. };
        }
    });
    assert!(removed.iter().any(|x| x.abs() > 0.5));
    for ((x, a), b) in input.iter().zip(kept).zip(removed) {
        assert!((x - a - b).abs() < 1e-12);
    }
}

fn reference_frames(input: &[f64]) -> Vec<(WindowTiming, Vec<Complex64>)> {
    let mut reference = Analyzer::new(8).unwrap();
    let mut frames = Vec::new();
    let mut save = |s: Spectrum<'_>| frames.push((s.timing(), s.bins().to_vec()));
    reference.push(input, &mut save);
    reference.finish(save);
    frames
}

fn check_frame(s: &Spectrum<'_>, expected: &(WindowTiming, Vec<Complex64>)) {
    assert_eq!(s.timing(), expected.0);
    assert_eq!(s.bins().len(), expected.1.len());
    for (actual, reference) in s.bins().iter().zip(&expected.1) {
        assert_eq!(actual.re.to_bits(), reference.re.to_bits());
        assert_eq!(actual.im.to_bits(), reference.im.to_bits());
    }
}

#[test]
fn fallible_visits_preserve_timing_and_bins_across_partitions() {
    let input: Vec<_> = (0..19).map(|i| (f64::from(i) * 0.37).cos()).collect();
    let expected = reference_frames(&input);
    let mut mono = Analyzer::new(8).unwrap();
    let mut channels = ChannelAnalyzer::new(8, 2).unwrap();
    for chunk in [1, 3, 4, 19] {
        for serial in [false, true] {
            let mut frames = expected.iter();
            let mut check = |s: Spectrum<'_>| {
                check_frame(&s, frames.next().ok_or("extra frame")?);
                Ok::<_, &'static str>(())
            };
            let probe = heap::HeapProbe::start();
            for block in input.chunks(chunk) {
                if serial {
                    channels.try_push(1, block, &mut check).unwrap();
                } else {
                    mono.try_push(block, &mut check).unwrap();
                }
            }
            for _ in 0..2 {
                if serial {
                    channels.try_finish(1, &mut check).unwrap();
                } else {
                    mono.try_finish(&mut check).unwrap();
                }
            }
            probe.assert_empty();
            assert!(frames.next().is_none());
        }
    }
}

#[test]
fn full_feature_storage_stops_at_each_window_and_resets_only_that_stream() {
    // Four complete hops, one partial hop and one trailing overlap.
    let other = [1., -2., 3., 0., 0.5, 1., 0., 3., -1.];
    let reference = reference_frames(&other);
    let failure = String::from("feature storage full");
    for capacity in 0..6 {
        for serial in [false, true] {
            let mut mono = Analyzer::new(8).unwrap();
            let mut channels = ChannelAnalyzer::new(8, 2).unwrap();
            let mut expected = reference.iter();
            let mut check_other = |s: Spectrum<'_>| check_frame(&s, expected.next().unwrap());
            let mut features = [0.; 5];
            let mut slots = features[..capacity].iter_mut();
            let mut calls = 0;
            let mut record = |s: Spectrum<'_>| -> Result<(), &String> {
                assert_eq!(s.timing().center(), calls * 4);
                calls += 1;
                *slots.next().ok_or(&failure)? = s.energies().sum();
                Ok(())
            };
            let probe = heap::HeapProbe::start();
            // Leave both a previous hop and pending input in the other channel.
            channels.push(0, &other[..6], &mut check_other);
            let result = if serial {
                channels.try_push(1, &[1.; 19], &mut record)
            } else {
                mono.try_push(&[1.; 19], &mut record)
            };
            let error = if capacity < 4 {
                result.unwrap_err()
            } else {
                result.unwrap();
                if serial {
                    channels.try_finish(1, record).unwrap_err()
                } else {
                    mono.try_finish(record).unwrap_err()
                }
            };
            assert!(std::ptr::eq(error, &raw const failure));
            assert_eq!(calls, capacity as u64 + 1);
            let reset = if serial {
                channels.visits(1, 0)
            } else {
                mono.visits(0)
            };
            assert_eq!(reset, Some(VisitCounts { push: 0, finish: 0 }));
            assert_eq!(
                channels.visits(0, 2),
                Some(VisitCounts { push: 1, finish: 1 })
            );
            assert!(features[..capacity].iter().all(|&energy| energy > 0.));

            let mut centers = [0, 4].into_iter();
            let mut silent = |s: Spectrum<'_>| {
                assert_eq!(Some(s.timing().center()), centers.next());
                assert!(s.bins().iter().all(|bin| *bin == Complex64::default()));
            };
            if serial {
                channels.push(1, &[0.; 4], &mut silent);
                channels.finish(1, silent);
            } else {
                mono.push(&[0.; 4], &mut silent);
                mono.finish(silent);
            }
            assert!(centers.next().is_none());
            channels.push(0, &other[6..], &mut check_other);
            channels.finish(0, check_other);
            assert!(expected.next().is_none());
            probe.assert_empty();
        }
    }
}

#[test]
fn fallible_output_preserves_edits_timing_and_samples_across_partitions() {
    let input: Vec<_> = (0..97).map(|k| (f64::from(k) * 0.37).cos()).collect();
    let mut reference = Transform::new(64).unwrap();
    let mut windows = Vec::new();
    let mut hops = Vec::new();
    let mut edit = |time, bins: &mut [Complex64]| {
        windows.push(time);
        bins[3] *= 0.25;
    };
    let mut collect = |hop: &[f64]| hops.push(hop.to_vec());
    reference.push(&input, &mut edit, &mut collect);
    reference.finish(edit, collect);

    let mut plan = Transform::new(64).unwrap();
    for chunk in [1, 17, 32, 97] {
        let mut times = windows.iter();
        let mut expected = hops.iter();
        let mut edit = |time, bins: &mut [Complex64]| {
            assert_eq!(times.next(), Some(&time));
            bins[3] *= 0.25;
        };
        let mut check = |hop: &[f64]| {
            let samples = expected.next().ok_or("extra hop")?;
            assert_eq!(hop.len(), samples.len());
            for (x, y) in hop.iter().zip(samples) {
                assert_eq!(x.to_bits(), y.to_bits());
            }
            Ok::<_, &'static str>(())
        };
        let probe = heap::HeapProbe::start();
        for block in input.chunks(chunk) {
            plan.try_push(block, &mut edit, &mut check).unwrap();
        }
        plan.try_finish(edit, check).unwrap();
        probe.assert_empty();
        assert!(times.next().is_none() && expected.next().is_none());
    }
}

#[test]
fn slice_rejections_retry_against_uninterrupted_callback_delivery() {
    let input: Vec<_> = (0..37).map(|k| (f64::from(k) * 0.37).cos()).collect();
    for size in [2, 8, 32] {
        let mut reference = Transform::new(size).unwrap();
        let mut plan = Transform::new(size).unwrap();
        for len in [0, 1, size / 2, size, size + 1, input.len()] {
            for chunk in [1, 3, size / 2, input.len()] {
                let mut written = 0;
                let blocks = input[..len].chunks(chunk).map(Some);
                for block in blocks.chain([Some(&[][..]), None, None]) {
                    let mut timings = Vec::new();
                    let mut expected = Vec::new();
                    let edit = |t, bins: &mut [Complex64]| {
                        timings.push(t);
                        bins[1] *= 0.25;
                    };
                    let collect = |hop: &[f64]| expected.extend_from_slice(hop);
                    if let Some(samples) = block {
                        reference.push(samples, edit, collect);
                    } else {
                        reference.finish(edit, collect);
                    }

                    let required = expected.len();
                    let mut storage = [f64::NAN; 40];
                    let probe = heap::HeapProbe::start();
                    if required > 0 {
                        let short = &mut storage[..required - 1];
                        let rejected = if let Some(samples) = block {
                            plan.push_into(samples, |_, _| panic!("premature edit"), short)
                        } else {
                            plan.finish_into(|_, _| panic!("premature edit"), short)
                        };
                        assert_eq!(rejected, Err(OutputError::InsufficientSpace { required }));
                        assert!(storage.iter().all(|x| x.is_nan()));
                    }
                    let mut times = timings.iter();
                    let edit = |t, bins: &mut [Complex64]| {
                        assert_eq!(times.next(), Some(&t));
                        bins[1] *= 0.25;
                    };
                    let dst = if chunk == 1 {
                        &mut storage[..required]
                    } else {
                        &mut storage[..]
                    };
                    let count = if let Some(samples) = block {
                        plan.push_into(samples, edit, dst).unwrap()
                    } else {
                        plan.finish_into(edit, dst).unwrap()
                    };
                    assert_eq!(count, required);
                    assert!(times.next().is_none());
                    assert!(storage[count..].iter().all(|x| x.is_nan()));
                    for (actual, sample) in storage.iter().zip(&expected) {
                        assert_eq!(actual.to_bits(), sample.to_bits());
                    }
                    written += count;
                    probe.assert_empty();
                }
                assert_eq!(written, len);
            }
        }
    }
}

#[test]
fn reset_discards_pending_slice_output() {
    let mut plan = Transform::new(8).unwrap();
    assert_eq!(plan.push_into(&[1.; 7], |_, _| {}, &mut []), Ok(0));
    plan.reset();
    assert_eq!(
        plan.finish_into(|_, _| panic!("stale edit"), &mut []),
        Ok(0)
    );
    let mut audio = [1.; 4];
    plan.push(&[0.; 4], |_, _| {}, |_| panic!("early output"));
    assert_eq!(plan.finish_into(|_, _| {}, &mut audio), Ok(4));
    assert!(audio.iter().all(|&x| x == 0.));
}

#[test]
fn sink_error_stops_at_each_hop_and_discards_the_stream() {
    // H = 4. Push emits three hops. The partial frame and final overlap
    // emit four and three samples respectively during finish.
    for fail_at in 1..=5 {
        let mut plan = Transform::new(8).unwrap();
        let failure = String::from("sink failed");
        let edits = std::cell::Cell::new(0);
        let mut outputs = 0;
        let mut edit = |time: WindowTiming, _: &mut [Complex64]| {
            assert_eq!(time.center(), edits.get() * 4);
            edits.set(edits.get() + 1);
        };
        let mut sink = |hop: &[f64]| {
            outputs += 1;
            assert_eq!(edits.get(), outputs + 1);
            assert_eq!(hop.len(), if outputs == 5 { 3 } else { 4 });
            if outputs == fail_at {
                Err(&failure)
            } else {
                Ok(())
            }
        };
        let probe = heap::HeapProbe::start();
        let pushed = plan.try_push(&[1.; 19], &mut edit, &mut sink);
        let error = if fail_at <= 3 {
            pushed.unwrap_err()
        } else {
            pushed.unwrap();
            plan.try_finish(edit, sink).unwrap_err()
        };
        assert!(std::ptr::eq(error, &raw const failure));
        assert_eq!(outputs, fail_at);
        assert_eq!(edits.get(), fail_at + 1);

        // Reuse directly, without a manual reset or an intervening drain.
        plan.push(
            &[0.; 4],
            |t, _| assert_eq!(t.center(), 0),
            |_| panic!("stale hop"),
        );
        plan.finish(
            |t, _| assert_eq!(t.center(), 4),
            |x| assert_eq!(x, &[0.; 4]),
        );
        probe.assert_empty();
    }
}

#[test]
fn completion_and_reset_do_not_leak_history() {
    for size in [0, 1, 3, 131_072] {
        assert!(Transform::new(size).is_none());
    }
    let mut plan = Transform::new(8).unwrap();
    plan.push(&[1.; 7], |_, _| {}, |_| panic!("early output"));
    plan.reset();
    for _ in 0..2 {
        plan.push(&[0.; 8], |_, _| {}, |x| assert_eq!(x, &[0.; 4]));
        plan.finish(|_, _| {}, |x| assert_eq!(x, &[0.; 4]));
        plan.finish(|_, _| panic!("extra frame"), |_| panic!("extra output"));
    }
}
