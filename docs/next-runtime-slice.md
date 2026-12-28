# Current task — borrow projected ramp events directly

[Milestone](roadmap.md#active-milestone--deliver-a-projected-ramp-as-a-slice) · [Block delivery](design/composition.md#block-delivery)

[Range rendering](../crates/chassis-runtime/examples/support/range_render.rs) and [compressor ramps](../crates/chassis-runtime/examples/support/compressor_ramp.rs) repeat a two-element collection loop with placeholder parameter events just to pass a slice to ParameterEvents::new. Ramp::project already computes both endpoints before returning an iterator.

1. Let callers borrow the projected events as a slice from a fixed-storage result of Ramp::project and RenderBlock::ramp. Preserve allocation-free iteration for callers merging streams. Trace consumers before choosing the result type. Keep runtime admission separate.
2. Migrate callers where simpler. Preserve plain and normalized interpolation, source coordinates, padding, empty intersections, one-frame sets, anchor order and the two-evaluation bound. No unsafe code or dependency.
3. Check slice and iterator equivalence, heap behavior, near-limit positions and original-source replay. Run focused release and workspace checks, including independent consumers where affected. Record contract and evidence.
