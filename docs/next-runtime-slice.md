# Current task — project absolute parameter steps into bounded blocks

[Milestone](roadmap.md#active-milestone--bounded-step-projection) · [Block delivery](design/composition.md#block-delivery) · [Ordered mixed steps](design/composition.md#ordered-mixed-steps)

The [embedded compressor](../crates/chassis-runtime/examples/embedded_compressor.rs) scans all wet edits per block. The [export](../crates/chassis-runtime/examples/support/source_tails.rs) consumes prepared gain points and fills a fixed array. Both translate absolute frame positions into parameter sets. `RenderBlock::offset` handles one point and `Ramp::project` handles one segment; neither selects an ordered batch or checks destination capacity.

1. Trace both callers and identify the smallest reusable operation for ordered plain sets in `chassis-runtime`. Compare a borrowed window of prepared points with a consuming cursor. Avoid repeatedly scanning the whole timeline and avoid callback allocation. Preserve source order at equal offsets. Keep seek restoration, coalescing, parameter semantics and routing with callers.
2. Cover half-open boundaries, nonzero origins, adjacent blocks, empty input and drains, position overflow and insufficient scratch. Specify what changes on rejection and how to retry without losing or duplicating points. Do not assume downstream DSP failure can be retried.
3. Migrate both callers if the shared operation simplifies them. Check rendered samples, held values, partition independence and heap behavior, including rejection. Keep existing ramp and mixed-destination ordering contracts. If the callers need incompatible semantics, document the evidence rather than imposing a scheduler.
4. Run focused release tests, the isolated offline consumer and workspace gates. Record the user-visible result and remaining limits before advancing the task.
