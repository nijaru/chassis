# Current task — evaluate held gain in the shared walkthrough

[Milestone](roadmap.md#active-milestone--mixed-audio-execution) · [Held-gain trial](design/validation.md#held-gain-trial) · [Walkthrough](../examples/stereo-gain/gain.rs)

The benchmark-only f64 variant saved 10–13% on 32- and 64-frame blocks with no or sparse edits and lost 0.7–1.6% at full event capacity. Test the actual dual-precision processor before adopting this trade-off. Keep runtime admission and public APIs unchanged.

1. Try resolving the effective coefficient once on positive-length, event-free blocks in the walkthrough's shared gain loop. Preserve f32 coefficient rounding before multiplication, f64 identity, zero-frame handling and cursor traversal for all edited blocks. Keep the per-frame reference in the benchmark so the two sides remain distinct.
2. Compare both precisions against the reference for held values, sparse steps, ramps returning to their starting value, rejection and completion. Rerun paired release measurements including full-budget fallback. Retain the change only if the benefit survives in the actual implementation and the example stays clear.
3. Trace the shared source into direct, CLAP and isolated VST3 consumers. Run affected headless checks and document the scope of evidence separately from live-host support. No new DAW session, device or publication.
