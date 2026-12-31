# Sample delay

[`DelayLine<S>`](../../crates/chassis-dsp/src/delay.rs) stores a fixed number of past inputs without a runtime or sample rate. Use `DelayLine::<f64>::new(d)` for a mono stream or `DelayLine::<[f32; 2]>::new(d)` for stereo frames that always advance together. One call to `process_sample` advances one value of `S`, so `d` counts frames in the second case. Independent streams need independent lines.

## Tap order

Before processing input `x[n]`, `tap(k)` reads `x[n − k]` for `1 ≤ k ≤ d`. Earlier history is silence. A tap does not advance or modify the line. Age zero and ages above `d` return `None`. The current input is already available to the caller.

`process_sample(x[n])` returns `x[n − d]` and retains the new input. At zero delay it returns the input unchanged and no tap is available. `process(&mut samples)` performs the same operation in place; empty blocks leave history unchanged. The line copies values without arithmetic, clipping or validation.

The [stereo example](../../crates/chassis-runtime/examples/support/stereo.rs) prepares one line per channel. A pure delay uses block processing. For latency L and an extra echo distance E > 0, the line holds L + E samples. Read `tap(L)` before advancing, then add half the returned oldest sample. The caller chooses the mix and reports L frames of latency and L + E frames of tail. The delay line itself does not schedule a drain, compensate other paths or infer component timing. See [fixed stereo compensation](composition.md#fixed-stereo-compensation).

## Linear fractional taps

For `DelayLine<f64>`, call `line.tap_linear(current, age, fraction)` before advancing the line. The requested delay is the integer age k plus a fraction u in 0..=1. At frame n the result is

```text
(1 − u) x[n − k] + u x[n − k − 1].
```

Supply x[n] as `current` for age zero. The line never stores it during a read. Read as many taps as needed, then call `line.process_sample(current)` exactly once, using the original input, not the interpolated output. For a delay of 1.5 frames, prepare at least two frames of history and read `tap_linear(current, 1, 0.5)`. The line’s own output still uses its full integer delay.

At fraction zero or one, the selected sample is copied bit for bit. A zero-length line supports only age zero with fraction zero. At the oldest retained age only fraction zero is valid. An unavailable sample or a non-finite or out-of-range fraction returns `None`. Each read takes constant work and no allocation. Supply finite audio for interior fractions. The midpoint avoids overflow from adding two large samples before halving.

At a fixed position this is a two-tap FIR, not a transparent delay. At u = 0.5, magnitude is cos(πf) for f in 0..=0.5 cycles per sample, about −3.01 dB at 0.25 and zero at Nyquist. [Group delay](measurement.md#group-delay) is k + 0.5 except at the null. Other interior fractions generally have frequency-dependent group delay. The caller chooses whether the loss is acceptable on a parallel path. Changing the tap over time can also change pitch. This operation neither converts sample rates nor aligns other paths automatically. For a fixed delay between one and two samples, a [four-tap Lagrange FIR](fir.md#four-tap-lagrange-delay) reduces passband loss at the cost of possible overshoot. See [fractional tap checks](validation.md#linear-fractional-delay-taps).

## Priming

Before processing source frame n, call `line.prime(&source[..n])` to replace all prior state. The slice ends just before the next input and runs oldest to newest. A line of length d reads only the last d entries, so passing just that suffix is equivalent. Shorter slices put silence before the supplied frames, never stale history. An empty slice resets the line; zero delay ignores the slice.

Use `prime_with_trailing_silence(preceding, silent)` when the last real input was followed by silent frames. It replaces history as if those frames had advanced the stream, without emitting their output. A zero count is ordinary priming. A count below d can leave pending audio; at least d silent frames leave the line at rest. For example, a three-frame line primed with [1, 2, 3, 4] and one silent frame retains [3, 4, 0]. The count can be as large as `usize::MAX`: the line subtracts it from d with saturation before selecting the source suffix. See [drain checks](validation.md#priming-with-trailing-silence).

The line writes d slots in chronological order and makes the first slot the next output. This takes O(d) work without allocation, traversal of the skipped prefix or generation of discarded output. Supply the values actually fed to the line: for a feedback loop, raw source samples alone may not contain those values. See [priming checks](validation.md#finite-history-priming).

## Storage and lifecycle

Construction reserves space for `d` values and initializes them with `S::default()`, which must represent silence. Reservation failure returns `TryReserveError`. Zero delay needs no heap storage. Prepare, clone and destroy lines outside audio processing. Clones copy the cursor and history, then evolve independently.

For fixed-size samples, one tap or advance takes constant work. Blocks take linear work in the number of inputs. Feed `d` silent values to emit the pending inputs and clear the line. `reset()` discards that audio instead, restoring silence in place in O(d) work. Neither path resizes storage. See [delay checks](validation.md#integer-sample-delay).
