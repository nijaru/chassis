# Current task — dual-precision embedded compressor

[Milestone](roadmap.md#active-milestone--standalone-dsp-interfaces) · [Compressor contract](design/dynamics.md) · [Planar trial](design/validation.md#planar-stereo-chain)

The [gain walkthrough](../examples/stereo-gain/gain.rs) accepts f32 and f64. The [stateful compressor](../crates/chassis-runtime/examples/embedded_compressor.rs) accepts only f64. Use the existing frame API to support f32 caller buffers without a conversion buffer or a second detector implementation.

1. Widen f32 samples exactly. Keep linked detection, wet output and timed dry/wet mixing in f64; round once at the output. Preserve the f64 path and continue advancing history when fully dry. State the finite input and output headroom assumptions. Do not change gain's distinct coefficient-rounding policy.
2. Compare against direct processing of widened input. Include asymmetric peaks, a dry interval followed by wet release, a timed ramp and split blocks. Include a witness that detects premature rounding. Check both sample formats, reset, in-place and separate buffers, and heap traffic in the measured processing path.
3. Run the example and relevant release DSP and runtime tests. Record results and any repeated conversion or validation work that could justify a standalone helper. Keep the public DSP interface unchanged unless a separate consumer demonstrates the need.

No plug-in, DAW or device work is required. This tests caller precision, not an f32 recurrence or an inference about speed.
