# Mid/side stereo

Use [`chassis_dsp::stereo`](../../crates/chassis-dsp/src/stereo.rs) on aligned f64 channels. Pass one frame to `encode_mid_side([left, right])` or `decode_mid_side([mid, side])`. The order and polarity are fixed:

| Direction | First output | Second output |
| --- | --- | --- |
| Encode | M = (L + R)/2 | S = (L − R)/2 |
| Decode | L = M + S | R = M − S |

Mid is the mono average. Identical inputs keep their level in mid and give zero side. Opposite inputs cancel in mid. A left-only signal splits equally into mid and side; a right-only signal gives negative side relative to mid. Muting side before decoding sends the mono average to both outputs. Negating side swaps left and right.

This convention preserves the level of a centered signal. It is not the power-preserving transform with a divisor of √2: in exact arithmetic M² + S² = (L² + R²)/2. Measure the actual mid samples with [sample peak](measurement.md#sample-peak) or [RMS](measurement.md#rms). [Correlation](measurement.md#zero-lag-correlation) alone does not give either level.

## Planar blocks

`encode_mid_side_planar(&mut left, &mut right)` overwrites left with mid and right with side. `decode_mid_side_planar` restores left and right in that order. Both process frames independently in linear time with no allocation or history. Empty blocks succeed. Unequal lengths return `stereo::LengthMismatch { first, second }` with the supplied sample counts in argument order before changing either slice. The [planar compressor](dynamics.md#planar-stereo) uses the same error and traversal.

If processing only one path adds delay, align the other path before decoding. For example, match an odd symmetric [FIR](fir.md#complementary-bands) on side with an [integer delay](delay.md) of (N − 1)/2 on mid. The caller chooses the filters, headroom and routing.

## Numerical limits

Encoding uses f64 midpoints so finite inputs stay finite even when the unscaled sum or difference would overflow. Rounding can erase a small channel next to a large one, or a half-subnormal value. A round trip is not bitwise reversible. Decoding uses ordinary addition and subtraction without clipping. Allow for |M| + |S| after edits; finite inputs can decode to infinity. Non-finite samples follow floating-point arithmetic and do not reject the block. See [stereo checks](validation.md#mid-side-stereo).
