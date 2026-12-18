# Measurement foundations

Measurements operate on caller-owned samples in [`chassis-dsp`](../../crates/chassis-dsp) and require no component, runtime, deployment format or backend.

## Sample peak

`chassis_dsp::meter::sample_peak` measures one block; `PeakMeter` accumulates across blocks with no allocation.

- **Value:** maximum absolute sample magnitude observed. The result for no samples is `0.0`.
- **Channels:** one maximum across every observed sample. It does not separate channels, frames or labeled layouts; keep one meter per channel when channel-specific peaks are needed.
- **Partitions:** observing arbitrary partial blocks in order equals `sample_peak` over their concatenated samples.
- **Precision:** accepts `f32` and `f64`. An `f32` sample is widened to `f64` exactly before comparison.
- **Non-finite input:** any NaN makes `PeakMeter::peak` return NaN until `reset`; infinities contribute an infinite peak. A meter can therefore expose invalid input rather than silently dropping it.
- **Reset:** `reset` discards both the peak and NaN state.
- **Exclusions:** sample peak is not inter-sample true peak, loudness, RMS or a channel-layout operation. Decibel conversion and display cadence belong to the caller.

`cargo test -p chassis-dsp --locked` runs the independent value, padding/partition, reset, precision and non-finite checks.
