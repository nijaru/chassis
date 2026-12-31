# Fixed filters

## First-order high-pass

Call [`HighPass::new(cutoff_hz / sample_rate_hz)`](../../crates/chassis-dsp/src/eq.rs) for one channel of f64 audio. The argument is the half-power frequency in cycles per sample. Use `process_sample` or in-place `process` across successive blocks. Both advance the same history without allocating. Empty blocks are no-ops. Cloning copies the current history. Use a fresh instance per channel.

This filter rejects a constant input in steady state. It also attenuates low frequencies and changes phase. It does not subtract the [mean of a selection](measurement.md#mean-and-centered-rms). Resetting every block would turn a continuous offset into repeated transients.

For cutoff c, let t = tan(πc), p = (1 − t)/(1 + t) and g = (1 + p)/2. The recurrence is

```text
y[n] = g (x[n] − x[n−1]) + p y[n−1].
```

The zero at DC comes from differencing the input. At Nyquist the gain is 2g/(1 + p) = 1. At cutoff the ideal complex response is 0.5 + 0.5i, or −3.01 dB with a 45° phase lead. Above a quarter cycle per sample the design evaluates the tangent at 0.5 − c and negates the resulting pole. This keeps the tangent argument away from π/2. Non-finite cutoffs, values outside (0, 0.5) and poles rounding to magnitude one return `EqError::Cutoff`. A stable rounded pole can still shift the cutoff near an endpoint.

Construction and `reset()` set both previous samples to zero. A unit step therefore produces g pⁿ starting at n = 0. For negative p the sign alternates. Except for p = 0 there is no fixed finite drain. A floating-point tail can persist at subnormal levels. Leave headroom for input differences and output transients; a polarity reversal can approach twice the input peak. There is no limiter or sample validation. Overflow and non-finite samples can contaminate history until reset.

See [step, tone and capture checks](validation.md#first-order-high-pass) for the distinction between a truncated impulse measurement and steady-state rejection.

## Constant input priming

Call `filter.prime_constant(level)` if the input was already steady at a known finite level before the next sample. This replaces both history values: previous input = level, previous output = 0. It leaves the cutoff unchanged, takes constant work and allocates nothing. A non-finite level returns `EqError::NonFiniteLevel` without changing either value. Correct and retry before processing.

If the signal stays at that level, output is zero from the first sample. A step from A to B produces (B − A) g pⁿ. For example, a detector listening to a stream already resting at 0.25 should not see a new 0.25 step just because processing began. The [detector check](validation.md#high-pass-constant-input-priming) shows the difference at a low cutoff.

Use `reset()` instead if the signal actually starts from silence. Priming with the first sample would suppress that onset. The last input value alone cannot recover a recursive filter’s output history after varying audio. To reproduce a selection in that case, clone the filter at the boundary or replay the preceding audio.

## High-pass response

Call `filter.response(hz / sample_rate)` on a prepared [high-pass](#first-order-high-pass). As with the [peaking band](#frequency-response), the result is `Some((real, imaginary))` for frequencies in 0..=0.5 cycles per sample and `None` otherwise, including non-finite values. Use `real.hypot(imaginary)` for linear amplitude and `imaginary.atan2(real)` for phase in radians where gain is nonzero. DC returns (0, 0) with no defined phase. Nyquist returns (1, 0).

For stored feed g and pole p, multiply the numerator and denominator of g(1 − z⁻¹)/(1 − p z⁻¹) by exp(iπf). At frequency f the result is

```text
                  i 2g sin(πf)
H(f) = ──────────────────────────────────
       (1 − p) cos(πf) + i (1 + p) sin(πf)
```

Measuring the angle from the nearer endpoint avoids cancellation at DC and preserves the small cosine near Nyquist. The query uses fixed work and storage without allocating or touching channel history. It evaluates the coefficients actually stored: [pole rounding](validation.md#prepared-high-pass-response) can shift half power away from the requested cutoff. Very small components can underflow.

Use this response for steady-state gain and phase. A [finite impulse measurement](measurement.md#frequency-response) also depends on where the capture ends. Neither the query nor a unity passband gain bounds transient sample peaks. To reproduce a selection, carry or replay its filter history.

## Fixed peaking EQ

[`PeakingEq`](../../crates/chassis-dsp/src/eq.rs) processes one channel of `f64` PCM without a runtime. Construct it off the callback, then use `process_sample` or in-place `process` on any partition of that channel. Both advance the same two history values. Cloning copies history; clone before processing for independent channels. `reset` restores silence without changing settings. An empty block changes nothing.

## Numerical contract

`new(sample_rate, center, q, gain_db)` takes frequencies in Hz. The rate must be finite and positive, center/rate in `[0.00001, 0.49999]`, Q in `[0.05, 100]` and center gain in `[-48, 48]` dB. Reject invalid or non-finite settings rather than clamping. These are design limits, not suggested control ranges. Use finite samples with headroom. Output is not clipped; overflow or non-finite input can contaminate history until reset. Zero gain is a bit-preserving bypass.

Use the [Audio EQ Cookbook](https://www.w3.org/TR/audio-eq-cookbook/) peaking convention: with `A = 10^(gain_db/40)`, the pole Q of the analog prototype is `A × q`. Equal and opposite gains at the same center and Q are inverses. This is not an octave-bandwidth control.

The implementation adds a filtered correction to the input. Subtracting unity from the transfer function leaves a numerator proportional to `1 − z⁻²`. The transposed second-order recurrence needs only three coefficients. The limits keep the denominator away from degeneracy: with `d = sin(ω)/(2qA)`, `|a₂| = |(1−d)/(1+d)| < 1` and `1 + a₂ − |a₁| = 2(1−|cos(ω)|)/(1+d) > 0`. Both margins matter near DC and Nyquist. Settings are fixed; there is no coefficient interpolation, automatic smoothing or tail cutoff.

The [biquad filter API](https://docs.rs/biquad/latest/biquad/coefficients/enum.Type.html) supports a broader filter family, and [SciPy SOS filtering](https://docs.scipy.org/doc/scipy/reference/generated/scipy.signal.sosfilt.html) documents transposed sections. This single residual section needs neither a general filter backend nor a new dependency. Setup evaluates trigonometric and exponential functions; processing uses fixed arithmetic per sample, with no heap operations.

## Frequency response

Call `band.response(hz / sample_rate)` with the same rate used at setup. The argument is in cycles per sample, so the section need not store a rate. Finite values in `0..=0.5` return `Some((real, imaginary))`; other inputs return `None`, even in bypass. DC, Nyquist and bypass give exactly `(1, 0)`. Use [`gain::amplitude_to_db(real.hypot(imaginary))`](gain.md#amplitude-conversions) for dB and `imaginary.atan2(real)` for phase in radians.

This is the steady-state response of the stored coefficients, independent of channel history. It does not predict a transient or replace replay. At ω = 2πf, the correction to unity is

```text
i 2 feed sin(ω) / (a₁ + (1 + a₂) cos(ω) + i (1 − a₂) sin(ω)).
```

The evaluator uses a half angle measured from the nearer endpoint to avoid subtracting nearly equal cosine terms. Rounding at setup can still shift a narrow resonance near either endpoint. The [edge checks](validation.md#prepared-eq-response) distinguish that shift from evaluation error. The query uses fixed storage and trigonometry, with no FFT or changes to sample processing.

## Evidence

`cargo test --locked -p chassis-dsp --release --test eq` compares measured complex impulse responses with the independently evaluated prewarped analog prototype to `1e-10` absolute error at the tested frequencies. It also checks parameter corners, invalid settings, inverse pairs, bypass, reset, isolation, partition equivalence and heap activity. This is not a uniform error or throughput guarantee.

`cargo run --locked -p chassis-dsp --example eq_preview` checks two independently filtered signals. Replaying history before a selection reproduces the full mix crop. A [render comparison](measurement.md#render-difference) locates the largest cold-start error in source coordinates. The [standalone baseline](validation.md#standalone-eq-baseline) compares streaming calls and sustained processing, including a late impulse response with subnormal output.
