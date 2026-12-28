# Current task — preflight spectral visitor capacity

[Milestone](roadmap.md#active-milestone--spectral-visitor-capacity) · [Fallible analysis](design/spectral.md#fallible-analysis) · [Finite selections](design/spectral.md#finite-selections)

A [bounded feature writer](../crates/chassis-dsp/tests/spectral.rs) discovers insufficient storage after a window is computed. Returning an error discards that stream. A caller that can split input or drain its destination first needs a nonconsuming count. The [benchmark](../crates/chassis-dsp/benches/spectral.rs) currently derives counts from a separately tracked sample total and hop size.

1. Provide a small read-only operation on [Analyzer and ChannelAnalyzer](../crates/chassis-dsp/src/spectral.rs) to predict visits during a proposed push and separately during a subsequent finish. Use the selected channel’s current history, including partial input. Avoid allocating, running the FFT, or adding a second cursor.
2. Exercise insufficient capacity followed by corrected delivery without replay. Compare expected and actual visits across arbitrary partitions, exact and partial hops, empty streams, repeated finishes, independent channels, reset and visitor failure. Handle count and clock overflow explicitly without allocating long input.
3. Keep existing callback error semantics and independent numerical references. Run portable and SIMD release tests, examples, doctests and benchmark correctness checks, then workspace gates. Record the API and evidence.
