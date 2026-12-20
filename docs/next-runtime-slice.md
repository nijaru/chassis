# Current task — automation across processing schedules

[Milestone](roadmap.md) · [Block delivery](design/composition.md#block-delivery) · [Existing ramp example](../crates/chassis-runtime/examples/support/compressor_ramp.rs)

The existing compressor ramp rises from zero to one over 64 intervals. Compare less convenient ramps with an independent sample-domain reference before generalizing the exact agreement seen there.

- Use non-power-of-two durations, rising and falling segments, held regions and a selection beginning inside a ramp. Compare realtime projection and sequential offline delivery under single-frame, irregular and maximum-size calls.
- Check event positions, endpoints and completed values separately from interpolated values and audio. Quantify rounding against the reference; do not mask missing anchors or shifted controls with a broad tolerance.
- Reuse the prepared insert and heap probes. Correct any demonstrated contract defect and document the numerical limits. Do not introduce a new timeline or automation service.

Record checks and advance this task.
