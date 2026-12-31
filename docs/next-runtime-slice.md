# Current task — crossfade two aligned signals

[Milestone](roadmap.md#active-milestone--crossfade-two-aligned-signals) · [Live ramps](design/gain.md#live-linear-ramps) · [Correlation](design/measurement.md#zero-lag-correlation)

When switching between two aligned paths, a caller can drive both gains from one position. Identical paths and unrelated sources need different gain laws. Neither law guarantees peak headroom or handles misalignment.

1. Provide allocation-free standalone gain pairs for linear and sine/cosine equal-power crossfades at a caller-supplied position from zero to one. Define exact endpoints, order, midpoint and invalid positions. Keep scheduling, channel linking, delay compensation and law selection with callers. Do not change runtime mixing or bypass policy.
2. Verify gain and squared-gain sums, swapped positions, endpoint-adjacent values and invalid inputs. Drive a linked stereo transition with the live ramp across arbitrary partitions. Compare measured energy for identical, inverted and orthogonal equal-level inputs and check heap behavior.
3. Run focused release and workspace checks. Document how correlation affects the midpoint, where extra headroom is needed and why equal power is not a loudness guarantee.
