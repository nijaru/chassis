# Current task — prime directly into a finite drain

[Milestone](roadmap.md#active-milestone--prime-directly-into-a-finite-drain) · [Delay history](design/delay.md#priming) · [Source-aligned preview](design/fir.md#source-aligned-selections)

The [FIR example](../crates/chassis-dsp/examples/fir_preview.rs) copies source history into scratch just to append silent inputs already consumed during drain. The prepared ring has room for the complete history.

1. Let delay and FIR callers restore a preceding input slice followed by a count of silent frames directly into prepared history. Bound work by history length even for very large counts. Preserve ordinary priming ergonomics and avoid discarded convolution.
2. Remove the preview’s scratch buffer and its error path. Compare against explicit silence through and beyond drain, including short sources, zero delay, one tap, stale state and extreme counts. Keep the full-render crop and heap checks.
3. Run focused release and workspace checks. Document the storage change and distinguish silent input from resetting or skipping output without advancing time.
