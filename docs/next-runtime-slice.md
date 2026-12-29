# Current task — measure the residual after a coherent tone

[Milestone](roadmap.md#active-milestone--measure-the-residual-after-a-coherent-tone) · [Harmonic distortion](design/measurement.md#harmonic-distortion)

The [harmonic tests](../crates/chassis-dsp/tests/harmonics.rs) deliberately exclude a louder unrelated tone. A caller checking total contamination needs a separate full-band THD+N measurement.

1. Measure residual RMS relative to fundamental RMS after removing DC and the coherent fundamental from a complete capture. State the denominator and bandwidth explicitly. No mandatory FFT, window, filter, allocation or selected-order scan.
2. Preserve weak residuals by measuring the difference signal rather than subtracting nearly equal powers. Share coherent bin arithmetic and fundamental admission with THD where applicable. Keep the existing selected-order measurement independent.
3. Check clean signals, phase and scale changes, DC, weak and loud unrelated bins, harmonics, Nyquist energy, invalid settings and missing fundamentals. Compare against analytical mixtures and distinguish numerical limits from instrument accuracy. Run focused release and workspace checks and record evidence.

## Queued — evaluate a linear ramp from authored endpoints

[Milestone](roadmap.md#queued--evaluate-linear-automation-from-authored-endpoints) · [Projected ramps](design/composition.md#projected-ramp-events) · [Automation](design/parameters-state.md)

The [range renderer](../crates/chassis-runtime/examples/support/range_render.rs) and [compressor ramp](../crates/chassis-runtime/examples/support/compressor_ramp.rs) implement their own interpolation for a straight line. Naively subtracting opposite extreme finite values can overflow. Converting absolute frame positions to floating point before subtraction loses short ramps late in a timeline.

1. Provide a small way to evaluate and project an authored linear segment from positions and values in the selected plain or normalized domain. Keep arbitrary source evaluators available. Share the [cursor’s interpolation arithmetic](../crates/chassis-runtime/src/automation.rs) where semantics agree. Define endpoint, degenerate segment and invalid value behavior without taking over parameter admission.
2. Use it in an existing renderer. Preserve original source coordinates, exact anchors, bounded evaluation and direct slice delivery. Keep independent references, including the [fractional ramp checks](../crates/chassis-runtime/examples/support/ramp_precision.rs).
3. Check rising and falling segments, opposite extremes, late frames, irregular partitions, seeks, padding, heap behavior and both interpolation domains. Run focused release checks, workspace gates and affected consumers. Record the numerical limits separately from replay equivalence.
