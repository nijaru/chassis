# Current task — isolate small-block execution costs

[Milestone](roadmap.md#active-milestone--mixed-audio-execution) · [Baseline](design/validation.md#mixed-execution-baseline) · [Harness](../crates/chassis-runtime/examples/support/mixed_measure.rs)

The routed path consistently cost more than fused direct DSP, including with no edits. The comparison changed both control handling and audio loop structure. Find out which differences matter before optimizing.

1. Start with no edits and a non-unity held gain. Compare fused direct processing, separate direct compression and gain passes, manual managed processing with empty contexts, and the actual routed path. Match scratch, publication, inputs, gain and detector history. Keep setup and validation boundaries explicit.
2. Reuse the baseline's frame counts, preflights and timing controls. Interleave the variants, report paired differences and variability, and check whether the same explanation holds for sparse edits if the result warrants it. Do not infer a specific runtime hot spot from a whole-stage comparison.
3. Decide whether a targeted optimization merits a separate change. Preserve rejection, completed controls, output atomicity and realtime bounds. Run focused release and composition regressions. No public API, live device, DAW or CI timing threshold required.
