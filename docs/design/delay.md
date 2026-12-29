# Integer sample delay

[`DelayLine<S>`](../../crates/chassis-dsp/src/delay.rs) stores a fixed number of past inputs without a runtime or sample rate. Use `DelayLine::<f64>::new(d)` for a mono stream or `DelayLine::<[f32; 2]>::new(d)` for stereo frames that always advance together. One call to `process_sample` advances one value of `S`, so `d` counts frames in the second case. Independent streams need independent lines.

## Tap order

Before processing input `x[n]`, `tap(k)` reads `x[n − k]` for `1 ≤ k ≤ d`. Earlier history is silence. A tap does not advance or modify the line. Age zero and ages above `d` return `None`. The current input is already available to the caller.

`process_sample(x[n])` returns `x[n − d]` and retains the new input. At zero delay it returns the input unchanged and no tap is available. `process(&mut samples)` performs the same operation in place; empty blocks leave history unchanged. The line copies values without arithmetic, clipping or validation.

The [stereo example](../../crates/chassis-runtime/examples/support/stereo.rs) prepares one line per channel. A pure delay uses block processing. For latency L and an extra echo distance E > 0, the line holds L + E samples. Read `tap(L)` before advancing, then add half the returned oldest sample. The caller chooses the mix and reports L frames of latency and L + E frames of tail. The delay line itself does not schedule a drain, compensate other paths or infer component timing. See [fixed stereo compensation](composition.md#fixed-stereo-compensation).

## Storage and lifecycle

Construction reserves space for `d` values and initializes them with `S::default()`, which must represent silence. Reservation failure returns `TryReserveError`. Zero delay needs no heap storage. Prepare, clone and destroy lines outside audio processing. Clones copy the cursor and history, then evolve independently.

For fixed-size samples, one tap or advance takes constant work. Blocks take linear work in the number of inputs. Feed `d` silent values to emit the pending inputs and clear the line. `reset()` discards that audio instead, restoring silence in place in O(d) work. Neither path resizes storage. See [delay checks](validation.md#integer-sample-delay).
