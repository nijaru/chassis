# Current task — convert between linear amplitude and decibels

[Milestone](roadmap.md#active-milestone--convert-amplitude-and-decibels) · [Gain](design/gain.md) · [EQ response](design/equalization.md#frequency-response)

The [gain envelope](../crates/chassis-dsp/src/gain.rs) has a private dB-to-amplitude conversion. The [compressor](../crates/chassis-dsp/src/dynamics.rs) repeats it and converts peaks back to dB. A caller inspecting EQ gain must also supply the conversion.

1. Expose small standalone amplitude-ratio conversions in default DSP. Distinguish magnitude from signed PCM and power. Define silence, negative input, nonfinite values and representability limits. Keep display floors, reference levels and parameter validation with callers.
2. Share the arithmetic where semantics agree, including the EQ usage example. Preserve independent test references, existing envelope rejection and compressor silence and release behavior. Do not change the EQ design’s 40 dB exponent convention.
3. Check known ratios, numerical boundaries and round trips. Run focused release tests, doctests, relevant processing preflights and workspace gates. Record contracts and results.
