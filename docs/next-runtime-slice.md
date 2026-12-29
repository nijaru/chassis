# Current task — identify two-tone intermodulation products

[Milestone](roadmap.md#active-milestone--identify-two-tone-intermodulation-products) · [Coherent bins](design/measurement.md#single-bin-measurement)

The [polynomial distortion checks](../crates/chassis-dsp/tests/harmonics.rs) cover a single drive tone. With two tones at bins a < b, cubic processing also creates nearby lines at 2a − b and 2b − a. Reading those bins without checking the pair can confuse harmonics or folded products with the intended lines.

1. Provide a small checked operation for measuring the two adjacent third-order product levels in a coherent capture. State the amplitude convention and scope. Do not label a custom ratio as a standardized IMD measurement.
2. Define bin ordering, DC, Nyquist, representability and collisions with the carriers and other products through third order, including folding. Reuse single-bin arithmetic. Leave stimulus levels, warmup and routing to the caller.
3. Verify against independent two-tone cubic expansion, clean signals, asymmetric amplitudes and invalid or ambiguous pairs. Check heap behavior, f32/f64, focused release builds and workspace gates. Record what the measured levels can establish.
