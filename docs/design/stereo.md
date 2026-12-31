# Stereo transforms

## Mid/side stereo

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

## Mono sends

Call [`stereo::add_mono(&mut left, &mut right, source, [a, b])`](../../crates/chassis-dsp/src/stereo.rs) to add one aligned mono block to a stereo bus. For each sample x the outputs become L + ax and R + bx. Start with zeroed destinations for a fresh mix, then call once per source without clearing between calls. Negative gains invert the contribution. In contrast, [mixing two sources into one block](gain.md#audio-block-mixing) weights both the destination and the incoming audio.

For moving gains use `add_mono_per_frame(&mut left, &mut right, source, pairs)`. Each pair contains left and right linear gains for the same mono sample. Generate one pair per frame with [`Crossfade::gains`](gain.md#crossfade-gains) for a pan from 0 (hard left) to 1 (hard right). For a sweep including both endpoints, read a [linear ramp](gain.md#live-linear-ramps) at its initial position before advancing. Keep that ramp across blocks and reuse the pair storage.

With a silent bus, linear center sends half the amplitude to each channel, so the sum of squared outputs is half the squared input. Equal-power center sends 1/√2 to each and preserves that sum. Neither law limits the bus: two identical unit sources at equal-power center reach √2 on each channel.

All slice lengths must match, including the gain schedule when present. An empty send succeeds. On mismatch, `BusLengthMismatch` reports the supplied counts and neither destination changes. The operation makes one pass without allocation or a second copy of the source. Only lengths are checked. Supply finite audio and gains with room for each product and running sum. Ordinary f64 arithmetic applies, so accumulation order can affect rounding and zero gain does not suppress NaN. See [mono send checks](validation.md#mono-sends).

## Fixed stereo matrices

Use [`stereo::apply_matrix([left, right], rows)`](../../crates/chassis-dsp/src/stereo.rs) for a frame or `apply_matrix_planar(&mut left, &mut right, rows)` for a block. Each row gives the linear gains from left and right to one output. With rows [[a, b], [c, d]], the outputs are aL + bR and cL + dR. Both use the original frame. Two successive [mono mixes](gain.md#audio-block-mixing) can overwrite L before the second row reads it.

| Operation | Left row | Right row |
| --- | --- | --- |
| Swap channels | [0, 1] | [1, 0] |
| Invert left | [−1, 0] | [0, 1] |
| Send mono average to both | [0.5, 0.5] | [0.5, 0.5] |
| Keep mid, halve side | [0.75, 0.25] | [0.25, 0.75] |

For mid gain m and side gain s, expand mM ± sS using the [mid/side convention](#midside-stereo). Each output takes (m + s)/2 of its own input and (m − s)/2 of the opposite input. With m = 1, s = 0 collapses to mono, s = 1 keeps the original width and s = −1 swaps channels. At s = 2, opposite inputs can double in amplitude.

For unit-bounded inputs, a row [a, b] can reach |a| + |b| by matching the signs of its gains. Allow headroom for both products and the sum. The matrix uses ordinary f64 arithmetic without validating, normalizing or clipping values. A zero gain does not suppress NaN. Use the dedicated encoder for midpoint arithmetic: separately halving two minimum subnormals can lose both before addition.

The planar operation uses the same [length checks](#planar-blocks) and single allocation-free pass as the encoder. The matrix stays fixed for the block. Use the frame operation for varying gains. See [matrix checks](validation.md#fixed-stereo-matrices).

## Numerical limits

Encoding uses f64 midpoints so finite inputs stay finite even when the unscaled sum or difference would overflow. Rounding can erase a small channel next to a large one, or a half-subnormal value. A round trip is not bitwise reversible. Decoding uses ordinary addition and subtraction without clipping. Allow for |M| + |S| after edits; finite inputs can decode to infinity. Non-finite samples follow floating-point arithmetic and do not reject the block. See [stereo checks](validation.md#mid-side-stereo).
