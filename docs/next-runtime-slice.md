# Current task — measure inter-sample peak cost

[Milestone](roadmap.md#active-milestone--inter-sample-peak-cost) · [Estimator contract](design/measurement.md#inter-sample-peak-estimate) · [Qualification policy](design/validation.md#standalone-dsp-qualification)

The existing [reference tests](../crates/chassis-dsp/tests/true_peak.rs) check interpolation accuracy, lookahead and boundaries. Determine the cost of using the estimator on a stream and completing short selections.

1. Reuse the independent accuracy checks. Verify f32 and f64 streaming partitions, including a transient at the end that distinguishes the pending peak from the completed result. Check reuse after finalization.
2. Separate table initialization from steady observation. Measure small blocks and sustained throughput, then measure the 63-zero finalization and reset separately. Consume results and compare against whole-stream estimates before timing. Keep timing thresholds out of CI.
3. Record the reproducible baseline and decide whether a focused optimization trial is warranted. Do not change estimator coefficients, latency, public APIs or standards claims in this step.
