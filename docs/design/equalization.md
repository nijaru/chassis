# Fixed peaking EQ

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
