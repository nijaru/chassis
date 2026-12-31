# Direct FIR filtering

[`fir::Fir`](../../crates/chassis-dsp/src/fir.rs) applies a short, fixed impulse response to one f64 stream. Pass a borrowed coefficient slice to `Fir::new` to share it across independent channels, or move a `Vec<f64>` into the filter to retain it without copying. `coefficients()` returns the original sequence in processing order. Setup rejects empty and non-finite sequences. A single coefficient applies a gain; an all-zero sequence is a valid mute.

## Fixed parallel mixes

Use [`fir::mix_parallel(first, second, [a, b], &mut output)`](../../crates/chassis-dsp/src/fir.rs) for two fixed filters driven by the same input. Supply exactly as many output slots as the longer response. Tap k is a × first[k] + b × second[k], with zero after either response ends. The drain is the longer drain, even if the last taps cancel. A [cascade](#fixed-fir-cascades) instead feeds one filter into the other and adds their drain lengths.

Age zero is the current sample on both paths. To mix dry audio with [0.25, 0.5, 0.25] at half gain each, use [1] for undelayed dry or [0, 1] to match the filter’s one-sample delay. The first mix gives [0.625, 0.25, 0.125], the second [0.125, 0.75, 0.125]. The caller chooses alignment. Use [fixed band mixes](#fixed-band-mixes) instead when one response is the aligned complement of the other: that operation needs only the original taps and updates them in place.

The complex responses add with the same weights, including their phases. Inspect the [sample peak gain](#sample-peak-gain) of the result rather than relying on cancellation at one frequency. A [crossfade gain pair](gain.md#crossfade-gains) describes one fixed position. For moving gains or independent inputs, render both paths and mix the signals instead.

Both responses must be nonempty and finite even at zero gain. Gains must be finite. A wrong output length returns `FirError::MixLength`; a non-finite result returns `FirError::MixOverflow`. All errors preserve output. A validation pass and a write pass take linear work and constant extra space without allocation.

The calculation uses fused multiply-add to recover the rounding residual of one product. If both products overflow separately, it scales the factors by powers of two before summing and restores the scale afterward. This permits cancellation even at extreme gains. Underflow and rounding still apply. Mixing separately rounded renders need not give bitwise identical results. See [parallel mix checks](validation.md#fixed-parallel-mixes).

## Fixed FIR cascades

Use [`fir::cascade(first, second, &mut output)`](../../crates/chassis-dsp/src/fir.rs) when two fixed filters run in series with no intervening processing. For N and M taps supply exactly N + M − 1 output slots. Tap k sums first[i] × second[k − i] over valid index pairs. Leading and trailing zeros count. Pass the result to `Fir::new` for one history with a drain of (N − 1) + (M − 1) samples. To render separately, feed the first filter’s entire drain through the second before draining the second.

For example, a 65-tap [low-pass](#blackman-low-pass) followed by a [four-tap delay](#four-tap-lagrange-delay) gives 68 taps. The complex responses multiply, but the product of the [sample peak gains](#sample-peak-gain) is only an upper bound in exact arithmetic. Contributions can cancel at the same age. Measure the combined coefficients for output headroom and check the first filter separately if its output must fit an intermediate format. A combined response cannot model clipping, modulation or independent changes of state between stages.

Both inputs must be nonempty and finite. Even lengths and asymmetric responses are valid. A wrong output size returns `FirError::CascadeLength`. A non-finite computed coefficient returns `FirError::CascadeOverflow`, even if later cancellation could bring an overflowing partial sum back into range. All errors leave output unchanged. The operation checks each coefficient before repeating the convolution to write the result: O(NM) work, constant extra space and no heap allocation.

Compensated f64 summation reduces cancellation error but cannot recover underflowed products. Rounding the combined coefficients differs from rounding the intermediate audio, so serial and combined renders need not agree bit for bit. See [cascade checks](validation.md#fixed-fir-cascades).

## Four-tap Lagrange delay

Call [`fir::lagrange_delay(u)`](../../crates/chassis-dsp/src/fir.rs) for a fixed delay of 1 + u samples at DC. Pass the returned array by reference to `Fir::new`, [frequency response](measurement.md#frequency-response) or [sample peak gain](#sample-peak-gain). Design takes constant work with no history or heap allocation. Non-finite fractions and values outside 0..=1 return `DesignError::Fraction`.

The four taps weight x[n], x[n−1], x[n−2] and x[n−3] in that order. They evaluate the cubic interpolating those samples at age 1 + u, between the two inner samples. This reproduces polynomials through degree three in exact arithmetic. The minimum delay is one sample because the interpolant needs a newer neighbor. At u = 0 and 1 the taps select ages one and two exactly. A four-tap `Fir` still reports three samples to drain. Use an [integer delay](delay.md) for any extra whole frames.

At u = 0.5 the taps are [−1, 9, 9, −1]/16. They give 1.5 samples of [group delay](measurement.md#group-delay) below Nyquist. With c = cos(πf), magnitude is (3c − c³)/2, compared with c for a [linear tap](delay.md#linear-fractional-taps) at the same delay. At a quarter of the sample rate, loss falls from 3.01 dB to 1.07 dB. Both responses vanish at Nyquist. Other interior fractions generally have frequency-dependent group delay.

Negative outer taps increase the worst-case sample gain to 1 + u(1 − u). At the midpoint a bounded input can reach 1.25 times its peak, about 1.94 dB above it. Leave headroom when mixing. This is a fixed FIR approximation, not a sample-rate converter. See [polynomial, response and peak checks](validation.md#four-tap-lagrange-delay).

## Blackman low-pass

Use `blackman_low_pass(cutoff_hz / sample_rate, &mut taps)` to fill an odd-length f64 slice. The returned delay D = (N − 1)/2 is in samples. For a 65-tap filter at 48 kHz, a 6 kHz cutoff is 0.125 cycles per sample and the delay is 32 frames. Pass the taps to `Fir::new` and use a [delay line](delay.md) of 32 frames to align an unfiltered path. Draining the filter still takes 64 zero inputs.

The length must be odd from 5 through `u32::MAX`; a three-tap symmetric Blackman window would retain only its center. The cutoff must be finite and strictly between 0 and 0.5 cycles per sample. Invalid requests leave the slice untouched. Design takes linear work and constant extra storage without heap allocation. It evaluates trigonometric functions, so prepare outside sample processing.

For tap i, multiply sinc(2 cutoff × (i − D)) by the symmetric Blackman window 0.42 − 0.5 cos(θ) + 0.08 cos(2θ), where θ = 2πi/(N − 1) and sinc(x) = sin(πx)/(πx) with sinc(0) = 1. The implementation omits the common cutoff factor, evaluates one half, mirrors it and normalizes by a compensated sum for unity DC. Near zero cutoff the result approaches the normalized window.

Cutoff names the ideal low-pass edge, not a −3 dB point or a stopband guarantee. With a well-resolved transition the edge is near half amplitude (−6 dB). A longer window generally narrows the transition at the cost of more group delay, history and work per sample. Near DC or Nyquist the available transition can be too narrow for the chosen length. Measure the [actual response](measurement.md#frequency-response) at the frequencies that matter. See [design checks](validation.md#blackman-low-pass).

## Complementary bands

Prepare one [`ComplementaryFir`](../../crates/chassis-dsp/src/fir.rs) per channel with a borrowed or owned response. Use [`blackman_low_pass`](#blackman-low-pass) for a low/high split. The constructor checks for a nonempty, finite, odd-length, exactly symmetric sequence. It does not check frequency shape or normalize the supplied taps. A single coefficient g produces g x and (1 − g) x with zero delay. An ordinary `Fir` still accepts even or asymmetric responses.

For N taps and D = (N − 1)/2, `process_sample(x)` returns `[low, high]`. It reads x[n − D] before advancing the FIR, computes low by direct convolution and subtracts low from that aligned input to get high. This uses one N − 1 sample history and one convolution. The complementary impulse response is negative low-pass taps with one added to the center tap.

For blocks, `process(&mut low, &mut high)` takes input in the first slice, replaces it with low and overwrites the second slice with high. A length mismatch returns `BandLengthMismatch` before changing either buffer or the shared history. Empty pairs do nothing. `reset()` discards both bands’ history. A clone copies the current state. Feed `drain_samples()` (N − 1) zeros to drain both bands; `delay()` returns D, not the drain length.

Unmodified bands sum to the input delayed by D up to floating-point rounding. Near an equal split each band can have half the amplitude, so their separate powers need not sum to input power. Preserve headroom for the subtraction. Changes to either band can change the sum, phase or timing. See [reconstruction checks](validation.md#complementary-fir-bands).

## Fixed band mixes

Use `fir::mix_complementary(&mut taps, [low, high])` when the only band processing is constant linear gain followed by addition. It replaces the original response in place and returns the alignment delay D. Keep a copy of the original taps if you need other mixes. Prepare a single `Fir` from the result for rendering. This avoids writing separate band outputs; it does not reduce the number of convolutions relative to the split.

For original response h, each mixed tap is (low − high) × h[k], with high added at k = D. Equal gains therefore produce a scaled delay, [1, 0] retains h and [0, 1] isolates its complement. Negative gains invert polarity. The length and symmetry stay unchanged even for mute. D is the alignment index, not a promise of defined group delay at a null.

For example, mix [0.25, 0.5, 0.25] with gains [1, 0.5] to get [0.125, 0.75, 0.125]. Pass those taps to [`sample_peak_gain`](#sample-peak-gain) for the combined peak gain (one here) or [`response::from_impulse`](measurement.md#frequency-response) for complex gain at a chosen frequency. The two separate peak gains need not occur on the same input.

The operation takes linear work and constant space without heap allocation. It checks the same tap constraints as `ComplementaryFir`, requires finite gains and checks all distinct output coefficients before writing. A non-finite computed coefficient returns `FirError::MixOverflow`. If the gain difference overflows, the calculation halves both gains and doubles the result. The center calculation accounts for rounding in the difference before adding the aligned contribution.

Equivalence holds in exact arithmetic. Coefficient rounding, underflow and different summation order can change the rendered bits, particularly near cancellation. Finite coefficients alone do not ensure headroom for a given input. Use separate bands for automation or nonlinear processing. See [fixed mix checks](validation.md#fixed-fir-band-mixes).

## Sample peak gain

Call `fir::sample_peak_gain(&taps)` for a direct filter or `fir::complementary_sample_peak_gains(&taps)` for the `[low, high]` pair. Both operate on coefficient slices in linear time and constant space without preparing a filter. They use the same coefficient checks as the corresponding constructors. Direct analysis accepts asymmetric and even-length responses; complementary analysis needs an odd, exactly symmetric response.

For input samples bounded in magnitude by P, including all retained history, the exact output magnitude is at most P times the sum of absolute tap values. This bound is tight: to maximize output at n, choose x[n − k] = P times the sign of tap k. Positive and negative coefficients can cancel at DC but add on this input. For the high band, use the magnitudes of the negated taps except at the center, where the coefficient is 1 − h[D]. The two maxima generally require different inputs. Adding them can greatly overestimate the peak of a recombined signal.

For the 65-tap design at cutoff 0.125, the gains are about 1.5672 and 2.0672, while unchanged bands together have unit gain in exact arithmetic. These numbers describe sample magnitudes, not [sinusoidal response](measurement.md#frequency-response) or peaks between samples. The caller chooses any attenuation and safety margin.

The calculation uses compensated f64 sums, not directed rounding. A result can round down, and the high band’s final subtraction can introduce additional rounding during processing. A non-finite computed gain returns `FirError::GainOverflow`; a mathematical value slightly above `f64::MAX` may still round to that finite value. A failed unit-input gain calculation does not by itself prevent preparing a filter for smaller inputs. See [attainment and numerical checks](validation.md#fir-sample-peak-gain).

## Order and history

For N coefficients h, output sample n is the sum of `h[k] × x[n − k]` for k from 0 to N − 1. The first coefficient multiplies the current input. Earlier inputs start at zero. `process_sample` returns one output; `process` applies the same operation in place. Arbitrary partitions, including empty blocks, preserve history.

Feed `drain_samples()` zeros after the last input to collect the remaining output. This bound is N − 1 even if the last coefficients are zero. `reset()` discards pending output and restores silence. Cloning copies the current history and any owned coefficients; a clone of a running filter does not start at rest.

The drain bound is not a latency declaration. Leading zeros delay the first possible output. A nonzero symmetric N-tap response has group delay (N − 1)/2 samples away from nulls; arbitrary coefficients can have frequency-dependent delay. Use [frequency response](measurement.md#frequency-response) and [group delay](measurement.md#group-delay) directly on the coefficient slice.

## Priming a preview

Both `Fir::prime` and `ComplementaryFir::prime` [replace input history](delay.md#priming) without changing coefficients. To resume at input index n, pass `&source[..n]` and process from `source[n]` onward. Only the last N − 1 inputs matter. Supply each channel’s own history. Missing older inputs count as zeros, so a short slice matches continuous processing only when the omitted context is unnecessary or silent. One tap ignores history.

Priming does O(N) work without allocating or computing the N − 1 discarded convolutions of a full warm-up. It restores causal output at index n, not latency-compensated output. For example, with a 65-tap symmetric filter, output centered on source index 100 occurs at causal index 132. Prime with the 64 inputs at indices 68 through 131 and process input 132. Beyond the source, include zeros in both history and current input as needed. The full drain remains 64 samples. See [continuous-render comparisons](validation.md#finite-history-priming).

## Source-aligned selections

Run `cargo run --locked -p chassis-dsp --example fir_preview`. The [example](../../crates/chassis-dsp/examples/fir_preview.rs) renders both bands for a source range a..b using a prepared split with delay D. It returns the same frames as cropping causal output at (a + D)..(b + D). This requires D frames of lookahead, not zero-latency streaming.

Prime with the 2D inputs immediately before a + D, then process b − a samples starting there. Only source indices in [a − D, b + D) matter. Use silence outside the source, not outside the selection. If a + D exceeds the source length, the history already includes trailing silence. Both FIR types accept `prime_with_trailing_silence(preceding, silent)`. Pass the real inputs before a + D and the number of zero inputs already consumed beyond the source. The [delay line](delay.md#priming) restores both directly. This advances through silence without computing the skipped outputs. Reset would discard the remaining tail, while simply omitting the zeros would resume too early. The low output doubles as the input block.

The prepared split and two outputs of length b − a suffice. No separate history scratch is needed. The example performs one convolution per requested frame and O(D) setup regardless of the seek distance. It rejects reversed or out-of-source ranges and mismatched output sizes before changing buffers or history. A valid empty range preserves state. See [crop checks](validation.md#source-aligned-fir-previews) and [drain checks](validation.md#priming-with-trailing-silence).

## Cost and limits

Setup validates the taps and prepares a [delay line](delay.md) of N − 1 inputs, returning `FirError::Allocation` if reservation fails. Prepare, clone and destroy outside processing. Reset is linear in the history length. Processing takes N products per sample and compensated summation in tap order, with no heap traffic or FFT. The caller chooses N to fit the work budget.

Block processing computes four adjacent outputs together. At tap k, each accumulator sees the input k samples before its own output position. Shifting the input window by one per tap lets the four sums advance independently without reassociating any sum. The original inputs enter history before their block slots are overwritten. The last zero to three samples use scalar processing. The split stages aligned dry samples in the high destination before filtering low, then subtracts low in place. Blocks shorter than four frames use the scalar split directly. No extra caller storage or block latency is required. See [bitwise and timing comparisons](validation.md#adjacent-fir-outputs). For a few widely spaced echoes, use individual [delay taps](delay.md#tap-order) rather than evaluating every intervening zero.

There is no coefficient normalization, clipping or input repair. Supply finite audio with headroom for products and partial sums. Compensation reduces summation error but cannot restore underflowed products or prevent overflow. See [convolution and response checks](validation.md#direct-fir-filtering).
