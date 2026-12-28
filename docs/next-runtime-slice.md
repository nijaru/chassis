# Current task — process linked stereo slices directly

[Milestone](roadmap.md#active-milestone--process-linked-stereo-slices-directly) · [Compressor](design/dynamics.md) · [Layout study](design/validation.md#planar-stereo-chain)

The [direct layout benchmark](../crates/chassis-dsp/benches/stereo_layout.rs) zips two slices after a length check. The [offline checkpoint insert](../crates/chassis-runtime/examples/support/source_tails.rs) indexes both lanes per frame. A standalone caller using zip alone can silently leave a suffix unprocessed. Packing to use the existing stereo block method requires extra storage.

1. Add a checked in-place compressor operation for two mutable f64 slices. Reject unequal lengths before writes or detector steps. Advance once per linked frame using existing arithmetic. No packing, new buffer type or mixing policy.
2. Migrate the direct loop and checkpoint insert where simpler. Preserve whole-chain checks before EQ and exact checkpoint boundaries. Keep fused traversal, dry/wet mixing and independent frame references where appropriate.
3. Compare sample bits and state against existing frame and packed paths through empty and irregular blocks, settings edits and corrected retries for both mismatch directions. Check heap activity, release tests, layout and compressor preflights, offline export, isolated consumers and workspace gates. Record evidence separately from timing.
