# Current task — qualify standalone sample peak and RMS

[Milestone](roadmap.md#active-milestone--standalone-metering) · [Measurement contract](design/measurement.md) · [Qualification policy](design/validation.md#standalone-dsp-qualification)

Establish a baseline for applications that meter caller-owned audio without a component or analyzer pipeline.

1. Review the [meters](../crates/chassis-dsp/src/meter.rs) and existing tests against the sample peak and RMS contracts. Verify independent analytical cases, uneven partitions, silence, extreme magnitudes, reset and continuation for f32 and f64 inputs. Document any numerical limits before proposing changes.
2. Check heap activity separately from timing. Measure small-block and sustained observation costs with results consumed, distinguishing observation from reading the meter. Reuse the standalone benchmark harness where it fits.
3. Record reproducible commands and scoped evidence. Keep only correctness checks in CI. Leave inter-sample peak, loudness, SIMD and new APIs outside this baseline.
