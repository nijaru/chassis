# Current task — reconstruct spectral edits into bounded slices

[Milestone](roadmap.md#active-milestone--spectral-reconstruction-into-caller-storage) · [Synthesis](design/spectral.md#synthesis-and-cost) · [Fallible output](design/spectral.md#fallible-output)

The [preview renderer](../crates/chassis-dsp/examples/spectral_preview.rs) appends every output hop to a vector and copies the crop. The [Transform sink example](../crates/chassis-dsp/src/spectral.rs) writes eight samples before discovering a ninth will not fit. A known-size destination can refuse a call before any mutation.

1. Provide a small direct-to-slice path for streaming push and finish. Derive the exact output length from existing history, including first-hop latency, prior pending samples, partial finalization and trailing overlap. Keep edit and overlap-add behavior shared with callback delivery. Avoid a second cursor or internal output allocation.
2. Reject short storage before invoking edits, writing samples or advancing history. Report required space, return the written prefix or count on success, and preserve unused capacity. Check corrected retries against uninterrupted callback output, including timing, sample bits, empty calls, reset, clock limits and heap behavior. Do not change the failure contract of fallible sinks.
3. Migrate the preview renderer where simpler. Retain independent full-render references and boundary checks. Run portable and SIMD release tests, examples, doctests, benchmark correctness checks and workspace gates. Record contracts and evidence.
