# Current task — measure harmonic distortion in a coherent capture

[Milestone](roadmap.md#active-milestone--measure-harmonic-distortion-in-a-coherent-capture) · [Coherent tones](design/measurement.md#coherent-test-tones)

The [settled EQ check](../crates/chassis-dsp/tests/tone.rs) measures gain from total RMS. That works for a clean sine through a linear filter but cannot separate the fundamental from harmonics.

1. Measure fundamental amplitude and THD relative to the fundamental through a specified highest harmonic in a complete coherent capture. Keep it standalone and allocation-free. Document the cost for selected bins. Avoid a mandatory FFT or a general measurement framework.
2. Define invalid orders, Nyquist and alias limits, weak or missing fundamentals, non-finite input and level scaling. Distinguish THD from THD+N. Do not infer that a measured bin proves the origin of its energy.
3. Check against closed-form quadratic and cubic distortion, phase shifts, DC and unrelated bins, a clean sine and scaled captures. Retain independent references, check heap behavior, run focused release and workspace gates and record numerical limits.

## Queued — evaluate a linear ramp from authored endpoints

[Milestone](roadmap.md#queued--evaluate-linear-automation-from-authored-endpoints) · [Projected ramps](design/composition.md#projected-ramp-events) · [Automation](design/parameters-state.md)

The [range renderer](../crates/chassis-runtime/examples/support/range_render.rs) and [compressor ramp](../crates/chassis-runtime/examples/support/compressor_ramp.rs) implement their own interpolation for a straight line. Naively subtracting opposite extreme finite values can overflow. Converting absolute frame positions to floating point before subtraction loses short ramps late in a timeline.

1. Provide a small way to evaluate and project an authored linear segment from positions and values in the selected plain or normalized domain. Keep arbitrary source evaluators available. Share the [cursor’s interpolation arithmetic](../crates/chassis-runtime/src/automation.rs) where semantics agree. Define endpoint, degenerate segment and invalid value behavior without taking over parameter admission.
2. Use it in an existing renderer. Preserve original source coordinates, exact anchors, bounded evaluation and direct slice delivery. Keep independent references, including the [fractional ramp checks](../crates/chassis-runtime/examples/support/ramp_precision.rs).
3. Check rising and falling segments, opposite extremes, late frames, irregular partitions, seeks, padding, heap behavior and both interpolation domains. Run focused release checks, workspace gates and affected consumers. Record the numerical limits separately from replay equivalence.
