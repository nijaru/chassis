# Current task — standalone DSP in a managed audio path

[Milestone](roadmap.md#active-milestone--mixed-audio-execution) · [Serial chain](design/composition.md#serial-chain) · [Threshold edits](design/dynamics.md#threshold-changes)

The [serial example](../crates/chassis-runtime/examples/serial_chain.rs) chains managed stereo instances. Test what an application needs to put a standalone linked compressor before a managed gain stage without declaring a compressor component or duplicating its algorithm.

1. Build a caller-owned, fixed stereo path with prepared scratch. Use the existing DSP and runtime APIs. Compare it with a direct frame reference through asymmetric peaks, a threshold edit during release and a timed gain change. Check split realtime and offline blocks, completed controls, timing and reset.
2. Preserve caller audio if the later stage fails. Distinguish preflight rejection from failure after history advances. Demonstrate explicit recovery rather than silently replaying a partially processed block. Probe heap activity and identify storage and cleanup owners.
3. Compare the caller's work with the existing chain. Record what, if anything, needs a reusable execution interface. Keep public APIs unchanged for this experiment; do not unseal stages or introduce a graph, scheduler or new dependency.

Run focused release tests and relevant composition regressions. No device, DAW or adapter changes required.
