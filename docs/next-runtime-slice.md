# Current task — inspect the compressor’s static curve

[Milestone](roadmap.md#active-milestone--inspect-the-compressors-static-curve) · [Dynamics](design/dynamics.md)

[`Compressor::gain_reduction_db`](../crates/chassis-dsp/src/dynamics.rs) reads the detector’s smoothed state. To plot or verify the current hard-knee curve a caller also needs the target reduction at a specified level without advancing the detector, reimplementing its slope or maintaining another settings copy.

1. Expose a read-only target reduction query. Define level units, silence, invalid inputs and extreme levels. Share the actual static curve with the processing path without imposing new checks on every sample or disturbing release through silence and unity ratio.
2. Check known levels below, at and above threshold against independent references, instantaneous processing and active attack/release. Verify threshold and ratio edits take effect without changing current reduction, and compare uninterrupted clones.
3. Check heap behavior, focused release builds, compressor benchmark correctness preflights and workspace gates. Document the distinction between static target, observed reduction and final mixed audio.
