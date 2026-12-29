# Current task — isolate a component in a coherent capture

[Milestone](roadmap.md#active-milestone--isolate-a-component-in-a-coherent-capture) · [Harmonic distortion](design/measurement.md#harmonic-distortion) · [Full-band residual](design/measurement.md#full-band-residual)

The [mixed capture](../crates/chassis-dsp/tests/harmonics.rs) contains a fourth harmonic and a louder unrelated tone. THD and THD+N report aggregates. Measuring either contribution directly should not require callers to implement bin normalization, infer it by subtracting rounded powers or enable an FFT.

1. Expose a calibrated single-bin measurement on a complete rectangular capture. Define amplitude and phase conventions, DC, Nyquist, odd lengths, silence, invalid bins and scale limits. Keep the existing relative measurements independent of absolute bin representability where possible.
2. Share [coherent projection arithmetic](../crates/chassis-dsp/src/tone.rs) without requiring a strong fundamental. Check both components of the mixed capture, a weak spur next to a strong tone and known phases against independent references. Preserve current THD and THD+N behavior.
3. Check heap use, f32/f64, numerical limits, focused release builds and workspace gates. Document what an observed bin does and does not prove about its origin.
