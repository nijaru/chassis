# Current task — measure mixed execution overhead

[Milestone](roadmap.md#active-milestone--mixed-audio-execution) · [Ordered steps](design/composition.md#ordered-mixed-steps) · [Measurement policy](design/validation.md#standalone-dsp-qualification)

The fixed mixed path passed audio, timing, failure and heap checks. Measure the cost of routing and managed gain before deciding whether to extract any reusable execution code.

1. Compare the actual caller-owned compressor and managed gain path with direct linked compression and multiplication. Reuse the example logic rather than timing a second implementation. Match planar f64 input, bounded steps, completed controls and output publication. Explain differences in failure guarantees and storage.
2. Test small and full blocks with no edits, sparse changes and full event budgets. Verify both channels, continued history and completed values before timing. Keep setup and input generation outside measurements, consume output, vary run order and record observer overhead and dispersion.
3. Run focused release and composition regressions. Record reproducible checks separately from host-specific timings. Decide whether to retain the caller-owned approach or investigate a measured bottleneck. No public API expansion, timing threshold in CI, live device or DAW required.
