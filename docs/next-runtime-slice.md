# Current task — measure group delay from an impulse

[Milestone](roadmap.md#active-milestone--measure-group-delay-from-an-impulse) · [Frequency response](design/measurement.md#frequency-response)

1. Let a caller measure group delay in samples from a finite impulse at one frequency without choosing a difference step or unwrapping phase. Consider the ratio of the time-weighted transform to the ordinary transform. Keep the existing response-only path inexpensive.
2. Define behavior at response zeros, near cancellations, invalid samples and extreme scales. Preserve delay from leading silence. Keep the operation standalone, allocation-free and independent of the optional FFT.
3. Check pure delays across phase wraps, symmetric filters, a notch and an asymmetric reference. Distinguish finite capture effects from numerical error. Run focused release checks and workspace gates and record evidence.

## Queued — evaluate a linear ramp from authored endpoints

[Milestone](roadmap.md#queued--evaluate-linear-automation-from-authored-endpoints) · [Projected ramps](design/composition.md#projected-ramp-events) · [Automation](design/parameters-state.md)

The [range renderer](../crates/chassis-runtime/examples/support/range_render.rs) and [compressor ramp](../crates/chassis-runtime/examples/support/compressor_ramp.rs) implement their own interpolation for a straight line. Naively subtracting opposite extreme finite values can overflow. Converting absolute frame positions to floating point before subtraction loses short ramps late in a timeline.

1. Provide a small way to evaluate and project an authored linear segment from positions and values in the selected plain or normalized domain. Keep arbitrary source evaluators available. Share the [cursor’s interpolation arithmetic](../crates/chassis-runtime/src/automation.rs) where semantics agree. Define endpoint, degenerate segment and invalid value behavior without taking over parameter admission.
2. Use it in an existing renderer. Preserve original source coordinates, exact anchors, bounded evaluation and direct slice delivery. Keep independent references, including the [fractional ramp checks](../crates/chassis-runtime/examples/support/ramp_precision.rs).
3. Check rising and falling segments, opposite extremes, late frames, irregular partitions, seeks, padding, heap behavior and both interpolation domains. Run focused release checks, workspace gates and affected consumers. Record the numerical limits separately from replay equivalence.
