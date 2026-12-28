# Current task — stop spectral synthesis on sink failure

[Milestone](roadmap.md#active-milestone--fallible-spectral-output) · [Spectral contract](design/spectral.md) · [Transform](../crates/chassis-dsp/src/spectral.rs)

A caller writing reconstructed PCM can hit a sink error in the middle of one `push` or during `finish`. Capturing the error in a closure cannot stop the remaining transforms or edit callbacks.

1. Give `Transform` a fallible output path for both input and finalization. Return the caller’s error without boxing, wrapping or requiring a file or runtime type. Keep ordinary infallible use simple and share the framing and synthesis logic.
2. Stop on the first error. No further edit or output callbacks for that operation. Input history advances before the visitor, and a sink may already have written part of a hop. Define how the caller discards the failed stream and starts fresh; do not imply rollback or safe retry of the same input.
3. Extend the [spectral tests](../crates/chassis-dsp/tests/spectral.rs) with a multi-hop input failure, a partial ending and a final-overlap failure. Check error identity, callback order, clean reuse, successful sample and timing equivalence across partitions, and bounded storage with a nonallocating sink. Keep analyzer behavior unchanged.
4. Run release checks with `spectral` and `spectral-simd`, default and all-feature workspace gates, and the existing spectral correctness checks. Update the contract and validation evidence, then advance the task.

Keep source seeking, output publication, cancellation policy and recovery of external writes with the caller. No new backend, dependency or example application is needed.
