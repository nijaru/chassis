# Current task — parallel merge tail reporting

Implement the [active milestone](roadmap.md#active-milestone--parallel-merge-tail-reporting) for a fixed embedded merge and the live audio endpoint of a replaceable merge. Both expose latency today, but a caller cannot inspect the wet instance's completed tail. The embedded fixture currently infers the answer from a known pure delay.

Read [architecture](architecture.md#realtime-and-failure-boundaries), [runtime](design/runtime.md), [composition](design/composition.md) and `crates/chassis-runtime/tests/support/linked_composition/live_latency.rs`. Trace `InstanceRuntime::active_tail`, lifecycle failure and the publication/adoption boundary before choosing the API.

- Report the parallel maximum of the wet tail and the compensated dry delay, not their sum. Propagate infinity, distinguish missing or failed activations from silence and preserve the existing latency snapshot contract. Do not change publication or reclaim plan storage on audio.
- Replace the embedded fixture's inferred bound. Verify wet tails longer than latency, changing completed controls, zero delay, infinity, reset, failed processing and replacement. Check that pending or stale plans do not affect reported live timing. Check heap activity separately from ordinary correctness.
- Demonstrate finite drain with a delayed wet output beyond the dry signal. Avoid a countdown interpretation of repeated tail snapshots. Do not add general graph scheduling, mixer policy or new format claims.

Record evidence in the owning design document, run applicable workspace checks and advance the roadmap and this file.
