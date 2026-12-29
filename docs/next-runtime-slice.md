# Current task — evaluate a linear ramp from authored endpoints

[Milestone](roadmap.md#active-milestone--evaluate-linear-automation-from-authored-endpoints) · [Projected ramps](design/composition.md#projected-ramp-events) · [Automation](design/parameters-state.md)

The [range renderer](../crates/chassis-runtime/examples/support/range_render.rs) and [compressor ramp](../crates/chassis-runtime/examples/support/compressor_ramp.rs) implement their own interpolation for a straight line. Naively subtracting opposite extreme finite values can overflow. Converting absolute frame positions to floating point before subtraction loses short ramps late in a timeline.

1. Provide a small way to evaluate and project an authored linear segment from positions and values in the selected plain or normalized domain. Keep arbitrary source evaluators available. Share the [cursor’s interpolation arithmetic](../crates/chassis-runtime/src/automation.rs) where semantics agree. Define endpoint, degenerate segment and invalid value behavior without taking over parameter admission.
2. Use it in an existing renderer. Preserve original source coordinates, exact anchors, bounded evaluation and direct slice delivery. Keep independent references, including the [fractional ramp checks](../crates/chassis-runtime/examples/support/ramp_precision.rs).
3. Check rising and falling segments, opposite extremes, late frames, irregular partitions, seeks, padding, heap behavior and both interpolation domains. Run focused release checks, workspace gates and affected consumers. Record the numerical limits separately from replay equivalence.
