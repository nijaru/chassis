# Current task — stop spectral analysis on a visitor error

[Milestone](roadmap.md#active-milestone--fallible-spectral-analysis) · [Spectral design](design/spectral.md) · [Fallible output](design/spectral.md#fallible-output)

The [offline feature history](../crates/chassis-dsp/examples/audio_visual.rs) collects every completed window. A bounded destination or fallible writer cannot currently stop [Analyzer or ChannelAnalyzer](../crates/chassis-dsp/src/spectral.rs) at the first rejected window. Recording an error in the closure still computes the rest of the block. Live latest-value selection is a different policy and must keep advancing audio.

1. Trace the shared history and transform failure paths. Give mono and sequential multichannel analysis a fallible visitor without adding storage or duplicating framing. Preserve existing infallible calls and keep the failure local to the affected history.
2. Exercise a bounded feature destination and inject failures during normal input, partial finalization and trailing overlap. Check error identity, no later visits, clean reuse at zero, unaffected interleaved channels, heap activity, and successful timing and bin equivalence across partitions. Specify caller side effects and replay limits.
3. Run release [spectral checks](../crates/chassis-dsp/tests/spectral.rs) with portable and SIMD features, doctests, relevant example and benchmark correctness checks, then workspace gates. Update contracts and evidence without making timing claims.
