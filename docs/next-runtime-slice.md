# Current task — serial chain reuse across resets

Evaluate the [active milestone](roadmap.md#active-milestone--serial-chain-reuse-across-resets) with two independent renders over the same prepared serial effects. Today the caller must drop the chain to reset its borrowed stages, then rebuild scratch and routing. Compare that reference with reusing the prepared path. Reset discards history; it is not a seek, a checkpoint or a return to initial parameter defaults.

Read [architecture](architecture.md#realtime-and-failure-boundaries), [runtime](design/runtime.md) and [composition](design/composition.md). Trace the sealed stage interface, lifecycle checks, route storage and poison guard in `crates/chassis-runtime/src/composition.rs`, plus serial, routing and realtime tests.

- If reuse avoids reconstruction safely, expose an explicit caller-requested reset without changing active ownership or implicitly resetting on block boundaries. Preserve completed controls, routing, sample rate and latency. Refresh tail bounds from completed resets.
- Verify delayed histories against a fresh reference with matching controls, including routed events and uneven blocks. Check heap activity separately. Bound work by the prepared path and stage reset contracts.
- Reject failed paths. Distinguish preflight errors from a partial reset or hook panic; never advertise a partially reset chain as usable. Do not promise rollback or reactivate stages automatically.

Record evidence and the decision in the owning design document, run applicable workspace checks and advance the roadmap and this task file.
