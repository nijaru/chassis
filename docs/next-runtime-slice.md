# Current task — verify the production inter-sample peak kernel

[Milestone](roadmap.md#active-milestone--verify-the-production-inter-sample-peak-kernel) · [Layout trial](design/validation.md#inter-sample-peak-phase-layout-trial) · [Estimator contract](design/measurement.md#inter-sample-peak-estimate)

Determine whether the full-row improvement survives in the public meter. Do not change the interpolation grid, coefficient values, arithmetic order, history, latency, API or standards claims.

1. Test eight f64 slots per row in the production kernel. Generate only seven fractional phases; the last slot must stay zero and participate in the peak reduction. Keep the original seven-lane reference available for differential checks without exposing private weights. Update the benchmark's private table access in the same change.
2. Verify bitwise equivalence, lookahead, non-finite handling, reset, completion, heap behavior and existing independent accuracy tests. Inspect the actual optimized production loop, not the phase trace.
3. Interleave old and candidate production runs using the ordinary true_peak benchmark, not --layout. Compare both precisions and completion. Retain only with a repeatable benefit and unchanged behavior. Document storage and target limits.

After the decision, review the SDK foundations against application needs rather than automatically selecting another micro-optimization.
