# Current task — plan bounded spectral previews on the original grid

[Milestone](roadmap.md#active-milestone--bounded-spectral-previews) · [Bounded previews](design/spectral.md#bounded-previews) · [Window positions](design/spectral.md#window-positions)

The [preview example](../crates/chassis-dsp/examples/spectral_preview.rs) duplicates the transform’s hop size and calculates the input range, frame origin and local crop separately. Restarting the frame count or omitting either neighboring transient changes the result.

1. Add a small checked planning operation to [standalone spectral DSP](../crates/chassis-dsp/src/spectral.rs) for frame-local edits. Derive the grid from the prepared transform, keep planning independent of mutable history, and let callers own input, output and edit policy. Do not imply that a stateful edit can skip replay.
2. Reject reversed and out-of-source ranges. Cover empty selections, both edges, partial hops, FFT size two, and arithmetic near the frame-index limit. Check bounded work and storage without allocating a long source.
3. Migrate the example and retain its independent full-render comparisons, negative controls and short-source coverage. Verify portable and SIMD release tests, examples, doctests and benchmark correctness checks, then workspace gates. Record the contract and limits.
