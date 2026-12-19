# Fixed compressor

[`Compressor`](../../crates/chassis-dsp/src/dynamics.rs) processes finite `f64` PCM without a component runtime. Use one instance per mono stream or linked stereo pair. `process_sample` and `process` advance mono history. `process_stereo` and `process_stereo_block` advance the same state once per complete `[left, right]` frame. Do not process a linked pair as two mono calls. Empty blocks leave history unchanged. Cloning copies history; `reset` restores unity gain.

## Signal path

`new(sample_rate, threshold_db, ratio, attack_ms, release_ms)` accepts 8,000–384,000 Hz, −120 to +24 dBFS, ratios from 1:1 to 100:1 and times from 0 to 60,000 ms inclusive. Reject non-finite and out-of-range settings. Unit magnitude is 0 dBFS. There is no lookahead, added latency, clipping or makeup gain. A nonzero attack can pass transients; this is not a limiter.

For each frame, take the absolute mono input or the larger of the two stereo magnitudes. Compute target reduction in dB from the input, not the output:

```text
target = max(0, 20 log10(peak) − threshold_db) × (1 − 1/ratio)
```

Silence targets zero. The knee is hard. A 4:1 ratio leaves 3 dB above threshold for a steady input 12 dB above it. A 1:1 ratio bypasses compression. Use attack when target reduction exceeds current reduction and release otherwise. A zero time reaches the target immediately; for a constant target the remaining distance in dB decays as `exp(−elapsed/time)`. Release to zero clears residual reduction below machine epsilon. Apply `10^(−reduction/20)` **after** updating, identically to both stereo samples. This preserves balance even when only one side triggers compression.

[JUCE's compressor](https://docs.juce.com/master/classjuce_1_1dsp_1_1Compressor.html) exposes the same four controls. [FFmpeg's acompressor](https://ffmpeg.org/ffmpeg-filters.html#acompressor) also offers RMS detection and average linking. Here peak detection, maximum linking and dB smoothing are fixed; equal knob settings do not imply matching other processors. The implementation uses no external code or dependency.

## Evidence

`cargo test --release --locked -p chassis-dsp --test dynamics` checks the static curve, time constants at 44.1, 48 and 96 kHz, silence, bypass, invalid settings, partitions, reset and asymmetric stereo input. The [preview regression](../../crates/chassis-dsp/tests/dynamics.rs) puts a transient one frame before selection: replay matches the full crop exactly; a cold start does not. Applications own history replay and selection.

Each frame advances one scalar state with bounded arithmetic, at most one logarithm and one power evaluation, no heap storage or locks. A heap probe covers linked processing and reset, not throughput or a callback deadline. Workspace checks passed with 454 default and 470 all-feature tests, formatting, warning-denied Clippy and rustdoc, cargo-deny and cargo-machete.
