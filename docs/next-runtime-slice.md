# Current task — interrupted range renders

[Milestone](roadmap.md) · [Range example](../crates/chassis-runtime/examples/support/range_render.rs) · [Block delivery](design/composition.md#block-delivery)

Extend the range example's tests to cancel at a block boundary inside the wet ramp. Check the render status, consumed and written counts, and the exact prefix delivered to the sink.

Resume at the first unwritten source frame on the same active insert. Compare the joined result against uninterrupted playback under a different schedule. Also cancel during discarded replay: no selected samples should reach the sink. Keep the zero-latency, zero-tail constraint explicit. Do not assume a stopped processor, a failed sink or a drained effect can resume the same way.

Run the release example tests and workspace checks, record evidence and advance this task.
