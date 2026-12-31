# Current task — mix fixed parallel FIR paths

[Milestone](roadmap.md#active-milestone--mix-fixed-parallel-fir-paths) · [Fixed band mixes](design/fir.md#fixed-band-mixes) · [Crossfade gains](design/gain.md#crossfade-gains)

Two fixed filters on the same input can be mixed by weighting and adding their responses at equal sample ages. A caller may want a dry impulse, a delayed impulse or another filtered path. The mix must preserve the chosen timing rather than infer alignment.

1. Combine two nonempty finite responses and two fixed linear gains in caller storage without heap allocation. Allow unequal lengths, interpreting absent taps as zero. Define failure and rounding behavior. Compare the design with the existing complementary mix before adding an API.
2. Check against independent parallel renders through the longer drain and the weighted sum of complex responses. Include dry/wet paths, exact cancellation, unequal delays, extreme gains, invalid requests, sample headroom and heap activity.
3. Run focused release and workspace checks. Document explicit alignment, differences from serial filtering and why moving crossfades still need separate paths.
