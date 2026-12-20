# Current task — runnable stateful range rendering

[Milestone](roadmap.md) · [Embedded compressor](../crates/chassis-runtime/examples/embedded_compressor.rs) · [Block delivery](design/composition.md#block-delivery)

Make the tested seek and automation behavior usable from a runnable Rust example, not only test fixtures. Reuse the existing stereo insert and sequential renderer. Keep the application in charge of the range, source and sink.

- Stream a synthetic source longer than the scratch buffer. Render a selection beginning inside a ramp after an earlier loud transient. Reconstruct history without retaining the entire prefix and emit only selected samples.
- Compare against a continuous pass using a different partition schedule. Check selected length, first and last samples, and the documented rounding limits. Demonstrate why cold-starting the range is different.
- Keep the invocation and explanation short. Prefer sharing example code over duplicating test drivers. No codec, project model or new public abstraction is required.

Record checks and advance this task.
