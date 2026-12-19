# Measurement foundations

These pre-alpha utilities in [`chassis-dsp`](../../crates/chassis-dsp) operate on caller-owned samples without a component or backend. They are outside the [qualified core](sdk-baseline.md).

For calibrated one-sided bin energy and finite selection boundaries, see [short-time spectral analysis](spectral.md#energy-and-phase). That path requires the optional `spectral` feature.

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

## Inter-sample peak estimate

Use [`TruePeakMeter`](../../crates/chassis-dsp/src/meter/true_peak.rs) per mono channel. `estimated_true_peak` measures a complete slice. Both return linear amplitude, not decibels; values can exceed 1. For full-scale reference 1, callers can report `20 log10(peak)` as an **estimated** dBTP value. Silence and empty input return zero. This is neither a limiter nor a claim of standards conformance.

- **Input:** consecutive f32 or f64 samples, accumulated in f64. Do not interleave channels in one meter. NaN dominates infinity until reset; otherwise either infinity yields positive infinity. Use finite PCM with headroom for interpolation. The design targets rates of at least 44.1 kHz and content through 20 kHz. It takes no rate argument: the grid is always eight times the source rate. Accuracy near Nyquist is not guaranteed.
- **Timing:** `peak()` includes all original samples immediately. The seven fractional points between n and n+1 need input through n+32. At the true stream boundaries assume silence, including the full filter response outside the source. `finish_and_reset()` processes 63 zeros, returns the completed maximum and clears history. `reset()` discards pending results. Never finalize between contiguous blocks. Measuring an isolated selection with zero edges can differ from measuring it in context.
- **Work:** construct off the callback. The first constructor initializes a shared read-only table. Each meter holds a direct reference, 64 history samples and a peak accumulator. Each input shifts 63 values and evaluates seven 64-tap dot products. No allocation or synchronization in observation, reset or finalization. This is a work bound, not a throughput guarantee.

### Method and evidence

[ITU-R BS.1770-5](https://www.itu.int/rec/R-REC-BS.1770/en), Annex 2, describes oversampling and peak detection. The [ebur128 library](https://docs.rs/ebur128/latest/ebur128/struct.EbuR128.html#method.true_peak) combines loudness and peak measurement and varies oversampling with rate. For a standalone channel with explicit finalization, Chassis uses its own normalized Blackman-windowed sinc phases, not external coefficient tables or a loudness dependency.

At 20 kHz and 44.1 kHz sampling, the ideal sinusoidal grid loss at 8× is about 0.1385 dB (`−20 log10(cos(π f / (8 fs)))`). A design sweep over 501 frequencies from DC to 20 kHz and seven phases found maximum magnitude errors of about 0.935, 0.072 and 0.003 dB at 32, 48 and 64 taps respectively. This motivated 64 taps; it is not a bound on arbitrary material.

`cargo test --release --locked -p chassis-dsp --test true_peak` checks [independently synthesized signals](../../crates/chassis-dsp/tests/true_peak.rs). Mono counterparts of [EBU Tech 3341](https://tech.ebu.ch/docs/tech/tech3341.pdf) cases 15–19 meet their −0.4/+0.2 dB tolerances. Selected high-frequency tones and short transients stay within 0.15 dB of analytic amplitudes or a direct 128× sinc reference. Tests also cover boundary impulses, lookahead, finalization, partitions, invalid input, channel isolation and heap activity. No official meter test suite was run. Workspace checks passed with 447 default and 463 all-feature tests, formatting, warning-denied Clippy and rustdoc, cargo-deny and cargo-machete.

## Integrated loudness

For completed mono and stereo programs, use [ebur128 0.1.11](https://docs.rs/ebur128/0.1.11/ebur128/struct.EbuR128.html) directly in the application. Its streaming input, per-program history and final query already match both headless rendering and workstation analysis. Chassis adds no dependency or duplicate interface. Revisit this if multiple callers need a shared contract the library cannot provide.

### Input and result

- Construct one `EbuR128` per program with the actual channel count, sample rate and `Mode::I`. Feed consecutive complete interleaved frames with `add_frames_f32` or `add_frames_f64`. Reject non-finite input before processing and propagate backend errors. Do not normalize, pad or reset between blocks.
- Query `loudness_global()` after the last frame. Keep negative infinity separate from finite LUFS: it means no qualifying block, not a −70 LUFS measurement. Silence, below-gate material and programs shorter than 400 ms have no measurable integrated loudness. A caller can use duration to distinguish short input. Do not compute a gain from a missing result.
- [BS.1770-5, Annex 1](https://www.itu.int/rec/R-REC-BS.1770/en) applies K-weighting (shelf then high-pass) independently per channel. Sum the mean squares with unit weights for mono or left/right. Duplicating mono into stereo adds about 3.01 LU; do not duplicate unless that is the intended program. Use complete 400 ms blocks every 100 ms. Apply the −70 LUFS absolute gate, then also gate at 10 LU below the loudness of the absolute-gated mean energy. Average retained energies, not decibel readings. Ignore incomplete trailing blocks.
- This is an offline recommendation. Ordinary integrated mode retains block energies (up to ten more per second); ingestion can allocate and the final query scans history. Histogram mode trades precision for bounded history and was not tested. Neither callback suitability nor certification is claimed.

### Evaluation

A disposable Rust driver generated 1 kHz f64 sine waves at 44.1, 48 and 96 kHz with per-channel peak `10^(dBFS/20)`. One submission and chunks of 997 frames including the remainder agreed within 1e−9 LU or both returned negative infinity. At 48 kHz, FFmpeg 9.1's `ebur128` filter read the same raw f64le samples with the appropriate channel count. Results below are LUFS, stereo with identical channels unless noted.

| Input | Rust | FFmpeg |
| --- | ---: | ---: |
| 3 s at −23 dBFS, mono | −26.004 | −26.0 |
| 3 s at −23 dBFS | −22.993 | −23.0 |
| 10 s at −36 dBFS alone | −35.993 | −36.0 |
| 10 s at −23 then 10 s at −36 dBFS | −23.056 | −23.1 |
| 10 s at −23 then 10 s at −30 dBFS | −25.213 | −25.2 |
| 10/60/10 s at −36/−23/−36 dBFS | −23.014 | −23.0 |
| 400 ms at −23 dBFS, with or without another 4,799 frames at 0 dBFS | −22.994 | −23.0 |
| One frame short of 400 ms, or 1 s at −1000 dBFS | −∞ | −70.0 |

The −36 dBFS passage qualifies alone but its steady blocks fall below the relative gate after the louder passage. The −30 dBFS passage remains included. The 80 s sequence met [EBU Tech 3341](https://tech.ebu.ch/docs/tech/tech3341.pdf) case 3's −23 ±0.1 LUFS at all three rates. These checks do not cover surround layouts, arbitrary rates or the full EBU suite.

The screened Rust crate is MIT; the test build resolved bitflags 1.3.2, dasp_frame and dasp_sample 0.11.0 and smallvec 1.16.7 under MIT or Apache-2.0 terms. These permit both distribution models with applicable notices. The crate includes unsafe platform code (including x86 floating-point environment handling); this was not a safety audit. FFmpeg was an external reference only. Neither backend is distributed by Chassis.

## RMS

`chassis_dsp::meter::rms` measures one block; `RmsMeter` accumulates across blocks with no allocation.

- **Value:** square root of the mean squared sample value. Empty input returns `0.0`. RMS is computed over all observed samples, not separately per channel.
- **Accumulation:** exactly widened samples are normalized by the largest observed magnitude, and normalized squared contributions are accumulated in `f64` using compensated (Neumaier) summation; the sample count is held in `f64`. This avoids overflow and underflow from squaring finite samples across the `f64` range. Observing arbitrary partial blocks in order matches `rms` over the concatenated samples.
- **Non-finite input:** NaN poisons the result until `reset`, even after an infinity; otherwise any infinity makes the result infinite. `reset` clears energy, count and non-finite state.
- **Exclusions:** RMS is not loudness (for example LUFS), frequency weighting or an envelope follower. Window length and time constants belong to the caller.
