# Integer sample delay

[`DelayLine<S>`](../../crates/chassis-dsp/src/delay.rs) stores a fixed number of past inputs without a runtime or sample rate. Use `DelayLine::<f64>::new(d)` for a mono stream or `DelayLine::<[f32; 2]>::new(d)` for stereo frames that always advance together. One call to `process_sample` advances one value of `S`, so `d` counts frames in the second case. Independent streams need independent lines.

## Tap order

Before processing input `x[n]`, `tap(k)` reads `x[n − k]` for `1 ≤ k ≤ d`. Earlier history is silence. A tap does not advance or modify the line. Age zero and ages above `d` return `None`. The current input is already available to the caller.

`process_sample(x[n])` returns `x[n − d]` and retains the new input. At zero delay it returns the input unchanged and no tap is available. `process(&mut samples)` performs the same operation in place; empty blocks leave history unchanged. The line copies values without arithmetic, clipping or validation.

The [stereo example](../../crates/chassis-runtime/examples/support/stereo.rs) prepares one line per channel. A pure delay uses block processing. For latency L and an extra echo distance E > 0, the line holds L + E samples. Read `tap(L)` before advancing, then add half the returned oldest sample. The caller chooses the mix and reports L frames of latency and L + E frames of tail. The delay line itself does not schedule a drain, compensate other paths or infer component timing. See [fixed stereo compensation](composition.md#fixed-stereo-compensation).

## Priming

Before processing source frame n, call `line.prime(&source[..n])` to replace all prior state. The slice ends just before the next input and runs oldest to newest. A line of length d reads only the last d entries, so passing just that suffix is equivalent. Shorter slices put silence before the supplied frames, never stale history. An empty slice resets the line; zero delay ignores the slice.

Use `prime_with_trailing_silence(preceding, silent)` when the last real input was followed by silent frames. It replaces history as if those frames had advanced the stream, without emitting their output. A zero count is ordinary priming. A count below d can leave pending audio; at least d silent frames leave the line at rest. For example, a three-frame line primed with [1, 2, 3, 4] and one silent frame retains [3, 4, 0]. The count can be as large as `usize::MAX`: the line subtracts it from d with saturation before selecting the source suffix. See [drain checks](validation.md#priming-with-trailing-silence).

The line writes d slots in chronological order and makes the first slot the next output. This takes O(d) work without allocation, traversal of the skipped prefix or generation of discarded output. Supply the values actually fed to the line: for a feedback loop, raw source samples alone may not contain those values. See [priming checks](validation.md#finite-history-priming).

## Storage and lifecycle

Construction reserves space for `d` values and initializes them with `S::default()`, which must represent silence. Reservation failure returns `TryReserveError`. Zero delay needs no heap storage. Prepare, clone and destroy lines outside audio processing. Clones copy the cursor and history, then evolve independently.

For fixed-size samples, one tap or advance takes constant work. Blocks take linear work in the number of inputs. Feed `d` silent values to emit the pending inputs and clear the line. `reset()` discards that audio instead, restoring silence in place in O(d) work. Neither path resizes storage. See [delay checks](validation.md#integer-sample-delay).
