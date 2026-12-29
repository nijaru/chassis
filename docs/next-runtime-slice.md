# Current task — compare renders block by block

[Milestone](roadmap.md#active-milestone--compare-renders-block-by-block) · [Render difference](design/measurement.md#render-difference)

The [aligned stream regression](../crates/chassis-runtime/examples/support/aligned_stream.rs) retains both full outputs to compare streaming and offline execution. A caller with an existing reference should be able to check each aligned output block and discard it.

1. Accumulate the same peak, first peak index and RMS as the one-shot comparison across arbitrary aligned block pairs. Share the arithmetic. Define reset, empty blocks, cumulative index bounds and rejection without corrupting prior results.
2. Verify partition equivalence, ties across boundaries, errors and retry, reset and heap behavior. Exercise the delayed streaming case against its offline reference, preserving latency, tail and exact sample checks. Keep alignment and scheduling with the caller.
3. Run focused release and workspace checks. Document the index origin and storage requirements, distinguishing meter storage from the caller's reference.
