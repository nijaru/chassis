# Current task — standalone linked compressor baseline

[Milestone](roadmap.md#active-milestone--standalone-dsp-foundations) · [Compressor contract](design/dynamics.md) · [Qualification policy](design/validation.md#standalone-dsp-qualification)

Measure the existing f64 linked stereo compressor without changing its detector, precision or public API. The [EQ baseline](design/validation.md#standalone-eq-baseline) established a partition preflight and separate batch and individual call measurements. Share benchmark machinery where the second workload demonstrates duplication. Keep adapter dependencies out.

1. Exercise the public stereo block API at 32, 128, 512 and 2,048 frames. Include asymmetric transients alternating the dominant channel, sustained above- and below-threshold input, release into silence and unity-ratio bypass. Preserve history across blocks and identify the actual release interval.
2. Before timing, compare partitioned output with a continuous frame-by-frame reference and verify both lanes. Retain the independent curve, time-constant, history and heap checks in `cargo test --release --locked -p chassis-dsp --test dynamics`. Keep setup, signal generation, verification and input refill outside measurements.
3. Add a correctness-only CI preflight. Repeat matched release measurements and record commands, revision, conditions, spread and limits in [validation](design/validation.md). Distinguish measured input-dependent costs from hypotheses about logarithms or powers. Do not gate CI on speed.

Reproduce any correctness defect before optimizing. Otherwise advance to streaming spectral analysis. No live device, DAW or deployment changes are needed.
