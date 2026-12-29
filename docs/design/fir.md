# Direct FIR filtering

[`fir::Fir`](../../crates/chassis-dsp/src/fir.rs) applies a short, fixed impulse response to one f64 stream. Pass a borrowed coefficient slice to `Fir::new` to share it across independent channels, or move a `Vec<f64>` into the filter to retain it without copying. `coefficients()` returns the original sequence in processing order. Setup rejects empty and non-finite sequences. A single coefficient applies a gain; an all-zero sequence is a valid mute.

## Order and history

For N coefficients h, output sample n is the sum of `h[k] × x[n − k]` for k from 0 to N − 1. The first coefficient multiplies the current input. Earlier inputs start at zero. `process_sample` returns one output; `process` applies the same operation in place. Arbitrary partitions, including empty blocks, preserve history.

Feed `drain_samples()` zeros after the last input to collect the remaining output. This bound is N − 1 even if the last coefficients are zero. `reset()` discards pending output and restores silence. Cloning copies the current history and any owned coefficients; a clone of a running filter does not start at rest.

The drain bound is not a latency declaration. Leading zeros delay the first possible output. A nonzero symmetric N-tap response has group delay (N − 1)/2 samples away from nulls; arbitrary coefficients can have frequency-dependent delay. Use [frequency response](measurement.md#frequency-response) and [group delay](measurement.md#group-delay) directly on the coefficient slice.

## Cost and limits

Setup validates the taps and prepares a [delay line](delay.md) of N − 1 inputs, returning `FirError::Allocation` if reservation fails. Prepare, clone and destroy outside processing. Reset is linear in the history length. Processing takes N products per sample and compensated summation in tap order, with no heap traffic or FFT. The caller chooses N to fit the work budget. For a few widely spaced echoes, use individual [delay taps](delay.md#tap-order) rather than evaluating every intervening zero.

There is no coefficient normalization, clipping or input repair. Supply finite audio with headroom for products and partial sums. Compensation reduces summation error but cannot restore underflowed products or prevent overflow. See [convolution and response checks](validation.md#direct-fir-filtering).
