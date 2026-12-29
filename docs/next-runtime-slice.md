# Current task — compare coherent input and output

[Milestone](roadmap.md#active-milestone--compare-coherent-input-and-output) · [Single-bin measurement](design/measurement.md#single-bin-measurement)

The [settled EQ check](../crates/chassis-dsp/tests/tone.rs) measures gain against the generator’s nominal peak but does not compare phase. A paired capture can retain the actual input level and phase. Naive complex division can overflow or underflow even at unity gain.

1. Return the complex output/input ratio at one coherent bin of equally sized captures. Use the existing phase convention. Define invalid bins, length mismatch, weak or missing references, silent output and scale limits. Keep absolute single-bin and impulse measurements independent.
2. Compare a settled EQ against its analytical complex response. Check phase offsets, pure delay, polarity, unrelated bins and matched extreme scales. Distinguish an observed ratio at one operating point from a system-wide transfer function.
3. Check heap behavior, f32/f64, independent numerical references, focused release builds and workspace gates. Record numerical limits and capture requirements.
