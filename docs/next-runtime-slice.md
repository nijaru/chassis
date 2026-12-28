# Current task — size float automation scratch before rendering

[Milestone](roadmap.md#active-milestone--size-float-automation-scratch-before-rendering) · [Block delivery](design/composition.md#block-delivery) · [Projection checks](design/validation.md#bounded-float-step-projection)

The [embedded compressor](../crates/chassis-runtime/examples/embedded_compressor.rs) reserves all four changes even though a 64-frame block can contain at most three. Scaling scratch with the whole timeline wastes memory. A per-frame bound is also unsafe when several sets share a frame.

1. Give [FloatSteps](../crates/chassis-runtime/src/render.rs) a read-only setup query for the maximum event count over any half-open input block up to a given frame limit. Count all ties. Specify empty input, zero width and the representable timeline end consistently with projection. Aim for linear setup work and constant extra space without duplicating the timeline.
2. Use the bound in the embedded compressor where it helps size event storage or check admission. Distinguish per-parameter scratch from a combined runtime event budget. Keep value validation and coalescing with callers.
3. Compare predictions against exhaustive small-window projections, tied and sparse long timelines, near-limit positions and corrected short-buffer retries. Check heap behavior, focused release tests, isolated consumers and workspace gates. Document the contract and evidence.
