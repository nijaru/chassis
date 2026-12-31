# Linked peak compressor

[`Compressor`](../../crates/chassis-dsp/src/dynamics.rs) processes finite `f64` PCM without a component runtime. Use one instance per independent detector. `process_sample` and `process` advance mono history. `process_stereo` and `process_stereo_block` advance the same state once per complete `[left, right]` frame. Do not process a linked pair as two mono calls. Empty blocks leave history unchanged. Cloning copies history; `reset` restores unity gain.

## Signal path

`new(sample_rate, threshold_db, ratio, attack_ms, release_ms)` accepts 1,000–768,000 Hz (including fractional rates), −120 to +24 dBFS, ratios from 1:1 to 100:1 and times from 0 to 60,000 ms inclusive. Reject non-finite and out-of-range settings. Unit magnitude is 0 dBFS under the shared [amplitude conversions](gain.md#amplitude-conversions). There is no lookahead, added latency, clipping or makeup gain. A nonzero attack can pass transients; this is not a limiter.

These bounds cover low-rate streams and oversampled audio. They are a tested operating range, not a runtime or device restriction. The detector uses the rate only to convert a time constant into a per-frame step. It shares that calculation with [live control smoothing](gain.md#live-control-smoothing), but owns the choice between attack and release and the return to unity. At 768 kHz even the longest time spans just 46,080,000 frames: `-expm1(-1 / 46_080_000)` is about 2.17 × 10⁻⁸. Short times approach an immediate step. No resampling, rounding of the rate or rate-dependent storage is needed.

For each frame, take the absolute mono input or the larger of the two stereo magnitudes. Compute target reduction in dB from the input, not the output:

```text
target = max(0, 20 log10(peak) − threshold_db) × (1 − 1/ratio)
```

Silence targets zero. The knee is hard. A 4:1 ratio leaves 3 dB above threshold for a steady input 12 dB above it. A 1:1 ratio targets zero even on loud input. Use attack when target reduction exceeds current reduction and release otherwise. A zero time reaches the target immediately; for a constant target the remaining distance in dB decays as `exp(−elapsed/time)`. Release to zero clears residual reduction below machine epsilon. Apply `10^(−reduction/20)` **after** updating, identically to both stereo samples. This preserves balance even when only one side triggers compression.

[JUCE's compressor](https://docs.juce.com/master/classjuce_1_1dsp_1_1Compressor.html) exposes the same four controls. [FFmpeg's acompressor](https://ffmpeg.org/ffmpeg-filters.html#acompressor) also offers RMS detection and average linking. Here peak detection, maximum linking and dB smoothing are fixed; equal knob settings do not imply matching other processors. The implementation uses no external code or dependency.

## Planar stereo

For separate channels, call [`process_stereo_planar(left, right)`](../../crates/chassis-dsp/src/dynamics.rs) with two mutable `f64` slices. It advances the same linked detector once per pair, in order, without packing or allocating scratch. Two empty slices succeed without changing history. Unequal lengths return the shared [stereo error](stereo.md#planar-blocks) `stereo::LengthMismatch { first, second }` with the left and right sample counts respectively before any audio or history changes. [Retry the same block](validation.md#planar-compressor-blocks) with matching lengths.

This check covers only the compressor call. If earlier processors must also remain untouched, validate both lengths before the chain as in the [layout benchmark](../../crates/chassis-dsp/benches/stereo_layout.rs). The [offline insert](../../crates/chassis-runtime/examples/support/source_tails.rs) passes the same range of each channel, splitting at the checkpoint before processing the rest. For packed frames keep using `process_stereo_block`; for fused edits or wet/dry mixing use `process_stereo` per frame.

## External detection

Call `next_gain(key)` with a finite signed mono sample or `next_stereo_gain([left, right])` with a finite stereo frame. Each advances the detector once and returns the **linear amplitude multiplier** for that frame. A mono key uses its absolute value; stereo uses the larger magnitude, not a sum or average. Multiply every linked program sample by that one result. The key layout does not constrain the program layout.

The [standalone example](../../crates/chassis-dsp/examples/linked_compressor.rs) uses a separate stereo key. The caller aligns the key and program at the detector rate and decides which channels share gain. Keep stepping the key even when the program is silent. A silent key releases toward unity even over loud program audio.

Self-detection uses the same steps internally. Switch sources at frame boundaries without resetting history. Calling a gain step **and** a self-detecting process method for one frame advances twice. Use the readout below to inspect the last step without advancing.

## Static curve

Call `target_reduction_db(level_dbfs)` on the prepared compressor to evaluate its hard knee without advancing or reading the envelope. The argument is a **detector level in dBFS**, not a signed sample. Use [`amplitude_to_db`](gain.md#amplitude-conversions) on the absolute mono key or larger stereo magnitude. Any finite level is valid, independently of the threshold setting limits. Negative infinity means silence and returns zero reduction. NaN and positive infinity return `None`.

For a self-keyed static transfer plot, subtract the result from the input dBFS level. At −24 dBFS threshold and 4:1, an input of −12 dBFS targets 9 dB reduction, giving −21 dBFS out. With an external key, apply the reduction to the program level instead. Neither calculation includes a wet/dry mix.

Threshold and ratio edits affect the query immediately. Attack, release, sample rate and previous peaks do not. After switching to 1:1 the target is zero even while [observed reduction](#gain-reduction) is still releasing. The [standalone example](../../crates/chassis-dsp/examples/linked_compressor.rs) compares both readings after a threshold edit. See [static curve checks](validation.md#compressor-static-curve).

## Gain reduction

`gain_reduction_db()` reads the nonnegative smoothed reduction from the most recent detector update, whether self-detected or externally keyed. After a block this is the last frame’s value, not a maximum. It starts at zero and returns to zero on reset. At 1:1 it can still show release from an earlier ratio. Reading copies one scalar without advancing history. Empty blocks, threshold edits and ratio edits leave it unchanged. Clones initially agree and then evolve independently.

The reading describes the compressor before any wet/dry mix. It follows release through processed silence even though both output samples are zero. The [standalone example](../../crates/chassis-dsp/examples/linked_compressor.rs) compares every reading with [reduction measured from aligned audio](measurement.md#gain-reduction-from-audio), then follows the detector alone through silence.

## Threshold changes

Call `set_threshold_db(db)` immediately before the affected detector step. For a block, split the slices at the edit and process the two parts with the same instance. The setter checks the same inclusive −120 to +24 dBFS range as construction, then writes one scalar. Invalid or non-finite edits return `CompressorError::Threshold` without changing settings or history. The last accepted edit before processing wins. A threshold edit leaves the sample rate and time constants unchanged.

Changing threshold preserves the current reduction in dB. The next frame computes a new target and applies the usual attack or release before returning or applying the multiplier. There is no threshold interpolation or click-free guarantee: zero attack or release can make gain step. Clones carry their own settings and history; reset clears reduction but keeps the edited threshold. Reconstructing the compressor instead would discard the release from earlier peaks.

## Ratio changes

Call `set_ratio(ratio)` before the next detector frame. Construction and edits accept finite ratios from 1 through 100 inclusive. Invalid edits return `CompressorError::Ratio` without changing the active ratio or detector history. Threshold and ratio edits can be made in either order before the frame. Each setter changes only its own setting. Reset clears the reduction but keeps both settings.

Changing ratio preserves the current reduction. At 1:1 no input causes new compression, but existing reduction releases toward zero on each processed frame. Zero release reaches unity on the next frame. A fresh or fully released detector at 1:1 returns exactly unity. If the ratio changes again during release, attack or release starts from the [remaining reduction](validation.md#compressor-ratio-edits), not from silence or the value at the previous edit.

## Timing changes

Call `set_attack_ms(ms)` or `set_release_ms(ms)` before the affected frame. Each accepts the same finite 0–60,000 ms range as construction. Invalid values return `CompressorError::Attack` or `CompressorError::Release` without mutation. These are independent edits, not a transaction: if the second fails, the first still applies.

The current reduction and [static target](#static-curve) do not move at edit time. The next increase in reduction uses the current attack, and the next decrease uses the current release. A zero time reaches the target on that step, not in the setter. Split a block at the edit for frame-accurate timing. Reset retains both settings; clones can be edited independently.

The compressor retains the original f64 sample rate, including fractional rates. Each positive time edit computes one coefficient using `exp_m1`; zero stores a unit step. No coefficient preparation runs during ordinary sample processing. Account for edits separately when budgeting automation work. See [timing checks](validation.md#compressor-timing-edits).

To [measure a step](measurement.md#step-crossings), read `gain_reduction_db()` immediately before the edit and again after each processed frame. Supply the new static target for a held key. The [linked example](../../crates/chassis-dsp/examples/linked_compressor.rs) measures release toward 3 dB after a threshold edit, starting from the reduction remaining at the edit. The reduction first closes half the gap at frame 333. It [stays within 1.25 dB](measurement.md#observed-settling) of the target from frame 431 through the last observed frame, 480.

## Evidence

`cargo test --release --locked -p chassis-dsp --test dynamics` checks the static curve, attack and release at both rate bounds, 1,234.5678 Hz and 44.1/48/96 kHz, the longest time constants at both extremes, silence, bypass, invalid settings, partitions, reset and asymmetric stereo input. The [preview regression](../../crates/chassis-dsp/tests/dynamics.rs) puts a transient one frame before selection: replay matches the full crop exactly; a cold start does not. Applications own history replay and selection.

Each frame advances one scalar state with bounded arithmetic, at most one logarithm and one power evaluation, no heap storage or locks. A heap probe covers linked processing and reset. The [standalone benchmark](validation.md#standalone-linked-compressor-baseline) measures throughput and individual calls separately, not callback deadlines.
