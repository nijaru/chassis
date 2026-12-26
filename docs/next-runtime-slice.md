# Current task — linked stereo processing

[Milestone](roadmap.md) · [Authoring design](design/effect-authoring.md#2-linked-compressor-work-in-frames) · [Buffer contract](design/process-buffers.md)

Prototype a borrowed stereo frame transform against the [embedded compressor](../crates/chassis-runtime/examples/embedded_compressor.rs). Compare it with the current endpoint reconstruction and another linked workload. Start with the existing processing and activation contracts, not a new effect lifecycle.

- Resolve the main pair by role and accepted layout. Cover in-place, separate, split, mixed and reordered channels, zero frames, wrong topology and failure partway through a block. Define what remains written on error. Do not assume iterator order or silently ignore an auxiliary bus.
- Compare detector history, timed wet changes and reset with standalone DSP. Verify bounded scratch and no callback allocation or release independently of audio agreement. Preserve the explicit channel views for custom layouts.
- Promote only if the helper removes routing work without weakening validation, aliasing or failure guarantees. Record the comparison even if rejected. Update affected contracts, migrate applicable callers, run the release example tests and workspace checks, then advance to topology and control declarations.
