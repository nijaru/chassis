# Current task — align a delayed mixed path

[Milestone](roadmap.md#active-milestone--mixed-audio-execution) · [First trial](design/composition.md#caller-owned-mixed-path) · [Compensation](design/composition.md#fixed-stereo-compensation)

The first mixed path has no latency or output tail. Test a dry/wet application where the wet branch combines standalone compression with the existing [managed delay](../crates/chassis-runtime/examples/support/stereo.rs). Keep the experiment local to examples and tests.

1. Use the delay's reported latency and `StereoCompensation` to align dry audio. Compare the mix with a direct frame reference across uneven realtime-mode and offline partitions, including an impulse near the end and enough silence to drain. Check the complete tail without counting latency twice.
2. Keep source edits on source frames. Verify reset clears delayed audio, block rejection is retryable, and wet failure neither publishes output nor advances dry history. Preserve the first trial's rule against retry after wet history advances. Probe heap activity and identify the owner of each buffer and its teardown.
3. Compare the caller's work with [parallel stereo merge](design/composition.md#parallel-stereo-merge). Identify any repeated behavior worth sharing before changing public interfaces. Run focused release, compensation, serial and parallel regressions and record the result.
