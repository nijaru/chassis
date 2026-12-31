# Measurement foundations

These pre-alpha utilities in [`chassis-dsp`](../../crates/chassis-dsp) operate on caller-owned samples without a component or backend. They are outside the [qualified core](sdk-baseline.md).

For calibrated one-sided bin energy and finite selection boundaries, see [short-time spectral analysis](spectral.md#energy-and-phase). That path requires the optional `spectral` feature.

## Probe alignment

Call [`response::locate_probe(&probe, &capture)`](../../crates/chassis-dsp/src/response.rs) on one channel at a common sample rate. Use a distinctive, nonrepeating probe and include the full response to that probe in the recording. Pass a subslice to restrict the search. The returned `offset` is the **zero-based start within that slice**. For example, a match at 8 in `&recording[100..200]` starts at recording index 108.

For every full window y the size of the probe x, score the normalized dot product `sum(x y) / sqrt(sum(x²) sum(y²))`. There is no mean subtraction. Each nonzero window and the probe are independently peak-scaled before compensated summation. The reported `correlation` is clamped to [−1, 1] for roundoff. The largest magnitude wins; a negative sign suggests inverted polarity. Exact ties favor the earliest offset.

Compare `correlation.abs()` with `runner_up_magnitude`, the best magnitude at any other nonsilent offset, including adjacent windows. A tie or small gap indicates ambiguity. No runner-up means there was only one nonsilent window, not that the match is reliable. There is no acceptance threshold. DC, periodic content, drift, filtering or noise can make the strongest match misleading. This is a position estimate, not a fractional delay, [group delay](#group-delay) or a guarantee of processor latency.

An empty or silent probe, a shorter recording, any non-finite sample, or no nonzero correlation returns `None`. Silent windows are skipped. For P probe frames and N ≥ P capture frames, the offline search costs O(P × (N − P + 1)) work and constant storage without an FFT. See [alignment checks](validation.md#probe-alignment).

## Bounded lag search

Use [`response::estimate_lag(&x, &y, -32..=32, 1024)`](../../crates/chassis-dsp/src/response.rs) to compare two captures at the same sample rate when either might be late. At lag k, pair x[i] with y[i + k] for every index present in both slices. **Positive means y arrives later**: for +3, skip three samples of y; for −3, skip three of x. Take `hit.overlap` samples from both remaining slices for a [null test](#render-difference) or [gain fit](#constant-gain-fit). Lags are relative to the supplied slice starts.

Each lag uses [zero-lag correlation](#zero-lag-correlation) over its entire overlap, without padding. The largest absolute score wins; exact ties favor the smallest signed lag. The sign of `hit.correlation` indicates polarity, independent of lag direction. Unlike a [probe search](#probe-alignment), neither capture must fit inside the other and a best score of zero is reported. Zero gives no evidence for the chosen timing.

Choose a positive minimum overlap before comparing scores. A single nonzero pair always scores ±1. Shorter windows can exclude the very differences being investigated. A small gap between the winning magnitude and `runner_up_magnitude` means another lag scored nearly as well. A missing runner-up means only one lag qualified. Neither a large gap nor a unique candidate proves latency: the comparison depends on content, filtering and the selected range.

The search skips overlaps shorter than the minimum or silent on either side. It returns `None` for a zero minimum, no qualifying lag, any non-finite sample anywhere in either capture or an evaluated overlap beyond the meter limit. It clips the inclusive range to feasible lags before iteration. Offline work is linear in the input lengths plus all evaluated overlap lengths, with constant storage and no allocation. See [lag checks](validation.md#bounded-lag-search).

## Zero-lag correlation

Call [`response::correlation(&x, &y)`](../../crates/chassis-dsp/src/response.rs) for aligned, equal-length slices, or feed consecutive blocks to a [`CorrelationMeter`](../../crates/chassis-dsp/src/response.rs). Both compute the signed normalized dot product `sum(x y) / sqrt(sum(x^2) sum(y^2))` with no mean removal. Identical direction gives 1, inversion −1, and orthogonal nonsilent streams give `Some(0.0)`. A zero reading is defined; `None` means empty input, unequal lengths, a non-finite sample or a silent stream, where no direction is defined. This differs from [probe alignment](#probe-alignment), which searches offsets and reports no nonzero match.

Each stream is scaled by its own running peak during accumulation, so finite samples across the full `f64` range do not overflow merely from squaring. The meter accepts empty and silent pairs. Its reading stays undefined until both streams have energy. Unequal lengths, non-finite samples or a cumulative count beyond the smaller of usize::MAX and 2⁵³ reject the whole block without changing state; correct and retry it. Constant storage, linear work, no allocation. Correlation alone does not predict sample peak or mono level: the sum stream's energy also depends on each stream's own energy, and the [sample peak](fir.md#sample-peak-gain) is a worst case over inputs, not over this recording. See [correlation checks](validation.md#zero-lag-correlation).

## Render difference

Use [`meter::difference(&reference, &render)`](../../crates/chassis-dsp/src/meter.rs) for a null test without adjusting gain, polarity or delay. Supply aligned slices of equal length. Samples widen to f64 before subtraction. Unequal lengths, non-finite samples, a difference that overflows or more than 2⁵³ samples return `None`.

- `peak` is the largest absolute sample difference. `rms` is the [RMS](#rms) of all differences, including zeros. Both use linear amplitude units.
- `peak_index` is the zero-based index of the **first** largest nonzero difference within the supplied slices. Compare one channel at a time and add the selection start for a source frame. For interleaved data the index counts samples, not frames.
- A numerical null, including two empty slices, gives zero peak and RMS with `peak_index: None`. Use the peak or its index to detect a difference: a sparse subnormal error can have an RMS that rounds to zero. Signed zeros compare equal. Use separate bit comparisons when the representation matters.

The meter scans once with constant storage and no difference buffer. A polarity inversion can leave zero [fitted residual](#constant-gain-fit) but doubles the magnitude of each nonzero sample in this comparison. Callers decide what error is acceptable. See [render difference checks](validation.md#render-difference).

## Blockwise comparison

Use [`DifferenceMeter::new()`](../../crates/chassis-dsp/src/meter.rs) when aligned samples arrive in blocks. `observe(reference, render)` returns the cumulative [difference](#render-difference). The index counts sample pairs since construction or `reset()`. Equal peaks in later blocks keep the first index. An empty pair returns the current reading, as does `reading()` without supplying any samples.

Each block is accepted in full or rejected with `None`. Invalid pairs and counts beyond the smaller of usize::MAX and 2⁵³ leave the peak, index and RMS history unchanged. Correct and retry the rejected block. This bound keeps both the index and the [RMS count](#rms) exact.

Work is linear in the block length. The meter retains only fixed-size statistics. The caller supplies corresponding slices and handles latency, channel order and reference storage. The [streaming regression](../../crates/chassis-runtime/examples/support/aligned_stream.rs) keeps the offline reference but discards each compared streaming block. See [partition checks](validation.md#blockwise-comparison).

## Constant-gain fit

Call [`gain::fit(&input, &output)`](../../crates/chassis-dsp/src/gain.rs) on equal-length, [aligned](#probe-alignment) f32 or f64 slices. The model is y = g x with no offset. It includes DC. The result has two fields:

- `gain`: the signed linear multiplier g = Σ(x y) / Σ(x²). Negative means inversion. This minimizes squared error, giving louder input frames more influence than quieter ones.
- `residual_rms`: RMS of y − g x over **all** frames, in linear output units. A silent input frame contributes no information about gain but any output there still counts as error.

A silent output gives zero gain and zero error for nonsilent input. Empty, unequal, entirely silent input or non-finite data returns `None`, as does overflow of the gain or an individual residual. Very small terms can round to zero. Roundoff in the fitted multiplier can limit the smallest measurable residual.

Three linear passes use constant storage: validate and find independent peak scales on frames with nonzero input, accumulate normalized products with compensation, then measure the residual directly using fused multiply-add and a scaled RMS meter. Subtracting model energy from output energy can lose a [weak residual](validation.md#constant-gain-fit).

This tests how well **one multiplier** explains a window. It does not identify the source of a mismatch. For changing gain use [paired samples](#gain-reduction-from-audio); for complex frequency response at one bin use [paired tone captures](#paired-captures).

## Gain reduction from audio

Call [`gain::reduction_db(input, output)`](../../crates/chassis-dsp/src/gain.rs) on corresponding f32 or f64 samples from the same channel. The result is 20 log10(|input| / |output|) in dB. Attenuation is positive, boost negative. Equal magnitudes give zero even if polarity flips.

Align the samples for path delay first, for example with a [known probe](#probe-alignment). The ratio measures applied gain when the output is that input multiplied by a scalar. Filtering, additive signals, clipping or a timing mismatch can change the ratio without a gain change. A wet/dry mix measures the combined path, not the wet detector. For a frequency-specific complex ratio use [paired tone captures](#paired-captures).

Silent input or any non-finite sample gives `None`. Multiplying silence by any finite gain still gives silence, so no detector history can be recovered. Nonzero input and zero output give positive infinity, which can also result from rounding to zero. Use a nonzero probe with enough headroom and resolution. Do not drop missing readings to make a [crossing](#step-crossings) or [settling](#observed-settling) query succeed: that changes the time axis. Both queries require finite readings.

The [linked example](../../crates/chassis-dsp/examples/linked_compressor.rs) uses the left program channel, including when the right channel drives the detector. It takes the pre-edit reading from audio and uses a known 3 dB target. [Checks](validation.md#gain-reduction-from-audio) compare the resulting trajectory with independent detector readings.

## Step crossings

Call [`response::step_crossing(&readings_db, initial_db, target_db, fraction)`](../../crates/chassis-dsp/src/response.rs) with the value just before a step, its expected destination and a fraction in (0, 1]. Record one f32 or f64 reading **after** each frame. Do not prepend the initial value. The target need not occur in the capture.

The threshold is `initial + fraction × (target − initial)` in dB, not in linear amplitude. For a rise, count the first reading at or above the threshold; for a fall, at or below. The reading must move past the initial value in the requested direction even if the threshold rounds back to it. Comparisons use f64 without a tolerance. Equality and overshoot count, including a transient crossing followed by a reversal.

- `Some(StepCrossing::Reached(n))` means the first crossing was observed after n frames. An immediate change gives 1. Divide by the capture rate for seconds.
- `Some(StepCrossing::NotReached)` means no crossing was observed, including an empty capture.
- `None` means equal endpoints, an invalid fraction or any non-finite input, including readings after the first crossing. The measurement scans the whole valid capture once, using constant space.

For a [compressor](dynamics.md#timing-changes), use reduction readings rather than output levels when the program level also changes. A fraction of 1 − 1/e corresponds to one time constant only for an ideal first-order response in dB. This query neither interpolates between frames nor fits a time constant or tests settling. See [crossing checks](validation.md#step-crossings).

## Observed settling

Call [`response::settling(&readings_db, target_db, tolerance_db, min_frames)`](../../crates/chassis-dsp/src/response.rs) with one reading after each frame. A reading is in band when its absolute difference from the target in f64 is at most the tolerance. Zero tolerance requires an exact match. Every excursion discards the preceding run, even if it lasted longer than the requested minimum.

- `Some(Settling::FromFrame(n))` identifies the **start** of the final qualifying run, not the frame that completed the minimum window. Use `&readings_db[n - 1..]` for the observed in-band samples.
- `Some(Settling::NotObserved)` means the final run was too short or absent. This includes an empty capture.
- `None` means zero minimum frames, negative tolerance or any non-finite input. Even a short capture must contain only finite readings.

The query scans once with constant storage. A [first crossing](#step-crossings) can precede settling or occur without it. Neither measurement fits a time constant. Extending the capture may reveal another excursion and change the result. See [settling checks](validation.md#observed-settling).

## Coherent test tones

[`CoherentTone::new(frames, cycles, peak, phase_turns)`](../../crates/chassis-dsp/src/tone.rs) specifies a sine with an integer number of cycles per capture. For example, 10 cycles in 480 frames at 48 kHz gives 1 kHz. A quarter-turn phase starts at the positive peak. The peak is a nonnegative linear amplitude, not a dB value or the largest observed sample. Ideal RMS over any complete capture is peak/√2. Zero and above-unity peaks are allowed.

Both counts are u32. Require 0 < 2 × cycles < frames, so DC, Nyquist and captures shorter than three frames are excluded. Invalid counts, negative peak or non-finite settings return `None`. Only the fractional part of the supplied phase matters. Integer turns cannot restore precision already lost in a large floating-point argument.

Call `tone.fill(start, &mut samples)` to overwrite an f64 slice at an absolute u64 position. The generator reduces the start modulo the capture length before multiplying by the cycle count. It advances an integer residue, not a floating-point phase or absolute clock. A single call may span multiple captures or cross the largest u64 position. Empty output is a no-op. Generation uses constant space and no heap.

Warm up the processor separately, then measure complete captures without adding a taper. Integer cycles align the stimulus with a rectangular DFT bin. They do not remove transients, noise or harmonics from the output. See [tone checks](validation.md#coherent-test-tones) for gain and leakage measurements.

## Single-bin measurement

[`tone::bin(&capture, k)`](../../crates/chassis-dsp/src/tone.rs) measures a component at k cycles in N samples, or k × sample_rate / N Hz. Use the entire unwindowed f32 or f64 capture. No fundamental or generator is required. The result is the negative-exponent DFT coefficient scaled by 2/N for interior bins. For a cosine of peak A and phase φ at sample zero, the result is (A cos φ, A sin φ). A positive sine starting at zero therefore gives (0, −A).

Use `re.hypot(im)` for peak and `im.atan2(re)` for wrapped cosine phase in radians. Phase is undefined at zero and unreliable near cancellation. DC and even-length Nyquist use 1/N scaling and return a signed real coefficient with zero imaginary part. The highest bin of an odd-length capture still has a distinct negative-frequency partner and uses 2/N. This differs from the unscaled [windowed FFT](spectral.md#energy-and-phase) and from the [finite impulse sum](#frequency-response).

Require 1 ≤ N ≤ u32::MAX and 0 ≤ k ≤ floor(N/2). Invalid requests, non-finite samples and peak overflow return `None`. Silence returns zero. The measurement has no rejection floor for weak bins. Rounding, leakage, noise and aliases can hide or mimic a component. A bin alone cannot identify its origin.

One pass measures the scale and another projects the normalized samples using the same integer phase reduction and compensated sums as [THD](#harmonic-distortion). Work is linear per bin with constant space. THD uses relative magnitudes before absolute rescaling, so a harmonic can contribute to a valid ratio even if its absolute peak overflows. See [single-bin checks](validation.md#single-bin-measurement).

## Paired captures

Call [`tone::transfer(&input, &output, k)`](../../crates/chassis-dsp/src/tone.rs) for the complex output/input ratio at [bin k](#single-bin-measurement). Both captures must cover the same time interval at the same sample rate and contain the same nonzero number of frames, at most u32::MAX. Each can be f32 or f64. The caller aligns them and selects a settled, unwindowed interval. Keep any delay you want to measure. A delay of D frames contributes −2πkD/N radians before wrapping.

For a returned pair (re, im), `re.hypot(im)` is linear gain and `im.atan2(re)` is wrapped phase change in radians. DC and even-length Nyquist give signed real ratios. Phase is undefined at zero gain. This is an observation at one level and frequency. Other energy in the same bin, time variation or nonlinear processing can change the ratio. It does not by itself establish a linear transfer function.

Invalid lengths or bins, non-finite samples, gain overflow and missing references return `None`. The input DFT magnitude must exceed 16 ε Σ |input|, where ε is `f64::EPSILON`. Silent output with a usable reference returns zero. No floor is applied to the output. Near cancellation, leakage and rounding can dominate a component; tiny values can underflow.

Each capture takes a peak scan and a normalized projection. The common bin calibration cancels. Divide the normalized projections before restoring relative scale, so neither absolute peak needs to fit. Work is linear with constant space. See [paired checks](validation.md#paired-captures).

## Folded harmonics

Use [`tone::harmonic_bin(frames, cycles, order, highest)`](../../crates/chassis-dsp/src/tone.rs) to predict where one harmonic would appear in a real capture. Require 0 < 2 × cycles < frames and 1 ≤ order ≤ highest. All arguments are u32. Invalid requests return `None`. No audio is needed.

- `bin` is the nonnegative index for [single-bin measurement](#single-bin-measurement). Reduce order × cycles modulo N = frames to r, then take min(r, N − r). This handles repeated wraps and odd lengths.
- `aliased` means the original frequency was strictly above Nyquist. Exactly Nyquist is not above it. Both DC and Nyquist can be destinations; their observed amplitude depends on phase.
- `collision` is the lowest **other** positive order through highest with that same bin, or `None`. Order one is the carrier. A constant offset is not an order and can still contaminate DC.

For example, at 48 kHz with 48 samples the third harmonic of 10 kHz lands at bin 18. It is unique through order five but shares that bin with order 21. A third harmonic of 12 kHz lands on its carrier and cannot be isolated from it by a bin reading.

Orders coincide when equal up to sign modulo P = N / gcd(N, cycles). The query checks the first positive representatives and, at DC or Nyquist, the next repeat. It uses constant space and a Euclidean GCD rather than scanning orders. A unique placement does not exclude higher orders, noise or leakage. [THD](#harmonic-distortion) still rejects orders reaching Nyquist. See [folding checks](validation.md#folded-harmonics).

## Two-tone products

Use [`Im3Pair::new(frames, a, b)`](../../crates/chassis-dsp/src/tone.rs) before rendering two coherent tones. The carrier bins a and b count cycles over the entire capture. With N = 480 at 48 kHz, bins 180 and 190 are 18 and 19 kHz. `pair.bins()` returns (170, 200): the adjacent third-order products at 17 and 20 kHz.

Require 0 < 2a − b < a < b < 2b − a < N/2. The two targets must be directly observable, not folded. Reject either target if another second- or third-order line lands there. For each of 2a, 2b, b − a, a + b, 3a, 3b, 2a + b and a + 2b, reduce modulo N to r and compare min(r, N − r) with both targets. Collisions elsewhere are allowed. For example, with N = 64 and carriers 12 and 19, the second harmonic at 38 folds to the upper target at 26. Construction returns `None`.

After settling, call `pair.peaks(&capture)` on one unwindowed f32 or f64 capture of the planned length. It returns the lower and upper [linear peak amplitudes](#single-bin-measurement), not a percentage or a standardized IMD ratio. Length mismatch, non-finite samples or peak overflow return `None`. Silence gives two zeros. The measurement shares one scale scan across two bin projections, with constant storage and no FFT.

The caller chooses the drive, warmup and reference level. The check does not verify carrier presence or identify the source of energy at a target. Higher-order products, leakage, noise and unrelated signals can contribute. See [two-tone checks](validation.md#two-tone-products).

## Harmonic distortion

Call [`tone::harmonics(&capture, cycles, highest)`](../../crates/chassis-dsp/src/tone.rs) on a steady-state, unwindowed f32 or f64 capture. Supply the fundamental cycle count over **all** N samples: concatenating two identical periods doubles that count. A [coherent tone](#coherent-test-tones) is one possible source. No processor or generator state is required.

For order k, let Aₖ be 2/N times the magnitude of the unnormalized DFT at bin k × cycles. The result reports `fundamental_peak` = A₁ and `thd` = hypot(A₂, …, Aₕ)/A₁ through order h = `highest`. Multiply by 100 for percent. For example, 0.01 is 1% or −40 dB relative to the fundamental. The ratio can exceed one.

This is not THD+N. DC, unselected harmonics and unrelated bins are excluded. A selected bin can contain noise, leakage or folded energy. The measurement cannot determine its origin or verify coherence. Reject orders reaching Nyquist rather than folding or silently truncating the request.

Require N ≤ u32::MAX, cycles > 0, h ≥ 2 and 2 × h × cycles < N. Return `None` for invalid requests, non-finite samples, silence or a fundamental peak that rounds to zero or overflows. Reject fundamental DFT magnitudes at or below 16 ε Σ |sample|, with ε = `f64::EPSILON`. This guards against cancellation, not measurement noise. Near that floor the ratio can be unreliable.

One pass finds the peak for scaling. Each selected bin then takes one pass with integer phase reduction and compensated summation. Work is O(Nh), space is constant. This is an offline measurement for a limited number of orders, not a whole-spectrum FFT. See [harmonic checks](validation.md#coherent-harmonic-distortion).

## Full-band residual

Use [`tone::thd_plus_noise(&capture, cycles)`](../../crates/chassis-dsp/src/tone.rs) for the ratio of residual RMS to **fundamental RMS**, not total signal RMS. Multiply by 100 for percent. This unweighted THD+N measurement covers the entire sampled band through Nyquist, excluding DC and the fitted fundamental. It includes harmonics, unrelated tones, noise, leakage and transients. Energy at the fundamental cannot be separated from the fitted tone. Compare readings only at matching bandwidths and with the same denominator.

Supply a complete unwindowed coherent capture as for [THD](#harmonic-distortion). The same length, finite input, representable peak and relative cancellation checks apply. Only the fundamental must be strictly between DC and Nyquist. There is no harmonic order to select. A ratio above one is valid.

The first pass finds the scale. The second fits the mean and both fundamental quadratures. The last subtracts those components sample by sample and feeds the difference to the [RMS meter](#rms). Scaling cancels in the ratio. Direct subtraction keeps weak residuals that can disappear when subtracting nearly equal powers. The operation uses constant space and linear work. See [residual checks](validation.md#coherent-residual).

## Frequency response

Use [`response::from_impulse(&capture, hz / sample_rate)`](../../crates/chassis-dsp/src/response.rs) for offline spot checks of a linear time-invariant path. Start at rest, send a unit impulse followed by zeros and collect one output channel as f32 or f64. Keep leading silence to include delay. Compare the result with a known transfer function such as the [prepared EQ response](equalization.md#frequency-response). For a [direct FIR filter](fir.md), its coefficient slice already is the complete impulse response.

At frequency f in cycles per sample, the result is the real and imaginary parts of Σ h[n] exp(−i 2π f n), with the first sample at n = 0. Use `amplitude_to_db(re.hypot(im))` for magnitude in dB and `im.atan2(re)` for wrapped phase in radians. Phase is undefined at a null. There is no FFT grid, bin scaling, window or normalization. Empty input gives zero. Frequencies outside the finite interval 0..=0.5, non-finite samples and non-finite sums return `None`. Allow headroom for intermediate sums.

The measurement includes only the supplied samples. A short capture truncates ringing. Check convergence with longer captures before interpreting a mismatch. A nonlinear or time-varying processor’s impulse output does not describe its behavior at other levels or times.

Each frequency takes one pass and constant space. Phase reduction in turns precedes trigonometry; real and imaginary sums use separate compensation. Sample indices are converted to f64 (exact through 2⁵³). See [numerical checks](validation.md#finite-impulse-response-measurement).

## Group delay

[`response::group_delay(&capture, hz / sample_rate)`](../../crates/chassis-dsp/src/response.rs) returns delay in samples for the same [finite impulse](#frequency-response). Divide by sample rate for seconds. A pure delay of D samples measures D, including any leading silence. Frequency-dependent delay can be fractional or negative. It is not a processor’s reported scheduling latency.

With ω = 2πf, let H be the measured response and M the transform of n h[n]. Since H′ = −i M, the negative phase derivative is Re(M/H). This needs neither phase unwrapping nor a finite difference step. The first pass checks finite input and finds the peak and first nonzero tap. The second divides by the peak before time weighting and measures relative to that tap, adding its index back at the end. Both transforms share phase evaluation and use compensated sums. Storage is constant. Response-only calls still need just one pass.

Invalid frequencies, non-finite samples, empty captures and silence give `None`. So does |H| ≤ 16 ε Σ |h[n]|, where ε is `f64::EPSILON`. This relative floor rejects roundoff near cancellations without treating a quiet impulse as a null. It is not a noise estimate or an accuracy guarantee. A small denominator can amplify errors above the floor. Late taps carry extra weight in M, so check convergence with longer captures even when magnitude appears stable. See [delay checks](validation.md#impulse-group-delay).

## Sample peak

See the [sample peak and RMS baseline](validation.md#sample-peak-and-rms-baseline) for partition, heap and timing checks.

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
- **Work:** construct off the callback. The first constructor initializes a shared read-only table. Each meter holds a direct reference, 64 history samples and a peak accumulator. Each input shifts 63 values and evaluates seven 64-tap fractional phases alongside a zero lane. The shared table has 64 rows of eight f64 values (4,096 bytes). Non-finite inputs affect the peak directly but enter history as zero, so the extra lane always contributes zero magnitude. No allocation or synchronization in observation, reset or finalization. See the [production comparison](validation.md#production-inter-sample-peak-kernel) for measured costs, not a throughput guarantee.

### Method and evidence

[ITU-R BS.1770-5](https://www.itu.int/rec/R-REC-BS.1770/en), Annex 2, describes oversampling and peak detection. The [ebur128 library](https://docs.rs/ebur128/latest/ebur128/struct.EbuR128.html#method.true_peak) combines loudness and peak measurement and varies oversampling with rate. For a standalone channel with explicit finalization, Chassis uses its own normalized Blackman-windowed sinc phases, not external coefficient tables or a loudness dependency.

At 20 kHz and 44.1 kHz sampling, the ideal sinusoidal grid loss at 8× is about 0.1385 dB (`−20 log10(cos(π f / (8 fs)))`). A design sweep over 501 frequencies from DC to 20 kHz and seven phases found maximum magnitude errors of about 0.935, 0.072 and 0.003 dB at 32, 48 and 64 taps respectively. This motivated 64 taps; it is not a bound on arbitrary material.

`cargo test --release --locked -p chassis-dsp --test true_peak` checks [independently synthesized signals](../../crates/chassis-dsp/tests/true_peak.rs). Mono counterparts of [EBU Tech 3341](https://tech.ebu.ch/docs/tech/tech3341.pdf) cases 15–19 meet their −0.4/+0.2 dB tolerances. Selected high-frequency tones and short transients stay within 0.15 dB of analytic amplitudes or a direct 128× sinc reference. Tests also cover boundary impulses, lookahead, finalization, partitions, invalid input, channel isolation and heap activity. No official meter test suite was run. Workspace checks passed with 447 default and 463 all-feature tests, formatting, warning-denied Clippy and rustdoc, cargo-deny and cargo-machete.

## Completed stream check

A disposable 48 kHz stereo probe compared whole-buffer processing with every two-block split, including empty edge blocks. It tested 9, 33, 65 and 257 frames, before and after [cubic repair](repair.md) of one to four left-channel samples near the start, middle or end. A [linked compressor](dynamics.md) followed the edit. All 8,832 stereo comparisons matched bit for bit for output samples and per-channel peak, RMS and finalized true-peak estimates.

Two equal high samples at the right-channel end exercised delayed estimates. Reading the running peak instead of calling `finish_and_reset()` missed a higher estimate in 14,524 of 17,664 channel comparisons. Finish once per completed signal, not per input block. This checks stream handling, not estimator accuracy. All 48 edits also affected later compressed output: test repair locality before stateful processing.

## Integrated loudness

Sample peak, RMS and estimated true peak do not measure integrated loudness. Applications can feed a program meter directly with their chosen channels and range. Backend selection, handling a missing reading, normalization targets and output checks belong to the application. No loudness backend is required by this package.

## Mean and centered RMS

Call [`meter::centered_level(&samples)`](../../crates/chassis-dsp/src/meter/centered.rs) on one channel or use `meter::CenteredMeter` across successive blocks. Both return a `CenteredLevel` in linear sample units:

- `mean` is the signed arithmetic mean μ of all N samples, including zeros.
- `centered_rms` is √(Σ(x − μ)² / N). This is the population standard deviation, not an estimate with divisor N − 1. A single sample has zero centered RMS.

For example, let x alternate between ±0.125, with left = 1 + x and right = 1 − x. Their [correlation](#zero-lag-correlation) exceeds 0.96. The [mono average](stereo.md) has [RMS](#rms) one, but its centered RMS is zero: only the shared offset remains. A nonzero mean over part of a waveform need not indicate persistent DC. This measurement neither high-pass filters the signal nor estimates loudness.

`CenteredMeter::observe` accepts empty blocks. Non-finite input or a cumulative count above 2⁵³ returns `None` without accepting any of the block. Correct and retry it. `reading()` gives the cumulative result without consuming it, or `None` before any samples or after `reset()`. The one-shot form returns `None` for empty or rejected input. Both use one pass and constant storage without allocation. Block boundaries do not change the sample order or result.

Subtracting mean squared from total mean square loses small variations on large offsets. Instead, given n previous samples with sum S, each new x adds (n x − S)² / (n (n + 1)) to the sum of squared deviations for n > 0. The meter forms the residual with fused multiply-add and both parts of a compensated sum, before rounding the mean. It scales by powers of two as input grows and compensates the deviation sum as well. This keeps intermediate magnitudes bounded for finite f64 input. Terms tiny relative to the largest sample can still disappear, subnormal results have limited precision, and final overflow from rounding saturates at the finite limit. See [numerical checks](validation.md#mean-and-centered-rms).

## RMS

`chassis_dsp::meter::rms` measures one block; `RmsMeter` accumulates across blocks with no allocation.

- **Value:** square root of the mean squared sample value. Empty input returns `0.0`. RMS is computed over all observed samples, not separately per channel.
- **Accumulation:** exactly widened samples are normalized by the largest observed magnitude, and normalized squared contributions are accumulated in `f64` using compensated (Neumaier) summation; the sample count is held in `f64`. Scaling avoids directly squaring extreme samples. A tiny contribution relative to the maximum can still round away, and a final subnormal result has limited precision. The count advances exactly through 2⁵³ samples; beyond that, adding one no longer advances it. Observing arbitrary partial blocks in order matches `rms` over the concatenated samples.
- **Non-finite input:** NaN poisons the result until `reset`, even after an infinity; otherwise any infinity makes the result infinite. `reset` clears energy, count and non-finite state.
- **Exclusions:** RMS is not loudness (for example LUFS), frequency weighting or an envelope follower. Window length and time constants belong to the caller.
