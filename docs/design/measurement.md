# Measurement foundations

These pre-alpha utilities in [`chassis-dsp`](../../crates/chassis-dsp) operate on caller-owned samples without a component or backend. They are outside the [qualified core](sdk-baseline.md).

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

## RMS

`chassis_dsp::meter::rms` measures one block; `RmsMeter` accumulates across blocks with no allocation.

- **Value:** square root of the mean squared sample value. Empty input returns `0.0`. RMS is computed over all observed samples, not separately per channel.
- **Accumulation:** exactly widened samples are normalized by the largest observed magnitude, and normalized squared contributions are accumulated in `f64` using compensated (Neumaier) summation; the sample count is held in `f64`. This avoids overflow and underflow from squaring finite samples across the `f64` range. Observing arbitrary partial blocks in order matches `rms` over the concatenated samples.
- **Non-finite input:** NaN poisons the result until `reset`, even after an infinity; otherwise any infinity makes the result infinite. `reset` clears energy, count and non-finite state.
- **Exclusions:** RMS is not loudness (for example LUFS), frequency weighting or an envelope follower. Window length and time constants belong to the caller.
