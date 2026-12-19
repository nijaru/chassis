# Current task — prepared delay compensation

Evaluate the [active milestone](roadmap.md#active-milestone--prepared-delay-compensation) for two callers: the dry path of a prepared parallel merge and a caller aligning independent sources. The latter currently activates a complete gain/delay component solely to hold back a faster signal. Determine whether a smaller shared fixed-delay operation can replace that work without losing timing, reset or failure guarantees.

Read [architecture](architecture.md#realtime-and-failure-boundaries), [runtime](design/runtime.md) and [composition](design/composition.md). Inspect `crates/chassis-runtime/src/composition/parallel.rs` and the `aligned_inputs` and `support/source_tails` examples. Distinguish processor latency from intentional placement and audible repeats.

- Trace setup allocation, zero delay, in-place and separate samples, exact lengths, advancement across arbitrary partitions, silent drain and reset. Preserve preflight rejection without advancing history, bounded callback work and off-callback reclamation. Do not add a required DSP dependency to the runtime.
- If the same execution contract fits both uses, share it and migrate the callers. Otherwise document the specific mismatch. Do not add a mixer, timeline, variable delay effect or automatic routing policy.
- Verify impulses and unequal tails, independent channels, wraparound and reset, no processing heap activity, and existing merge replacement and failure tests. Keep the serial-chain timing evidence even if the example no longer needs a compensation component.

Record the decision and evidence, run applicable workspace checks and advance the roadmap and this file.
