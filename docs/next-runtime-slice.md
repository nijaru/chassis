# Current task — compare inter-sample peak phase layouts

[Milestone](roadmap.md#active-milestone--inter-sample-peak-layout-trial) · [Baseline](design/validation.md#inter-sample-peak-baseline) · [Estimator contract](design/measurement.md#inter-sample-peak-estimate)

Test whether padding each seven-coefficient row to eight f64 lanes improves throughput enough to justify the additional storage. This is a benchmark-only hypothesis, not a change to the interpolation grid.

1. Match the existing seven-phase kernel against a padded variant with one unused lane. Hold coefficient values, tap order, history movement, non-finite handling, latency and completion constant. Do not add a public API, unsafe code or target-specific requirements.
2. Check both against the production meter on f32 and f64 streams, including interior and trailing crests, uneven partitions, silence, reset and reuse. Compare individual fractional outputs between trial layouts so a shared maximum cannot hide a difference.
3. Interleave matched runs. Report observation and completion costs, variation and table size. Check generated code before attributing differences to vectorization. Retain the existing implementation unless a repeatable benefit warrants a separate production change.
