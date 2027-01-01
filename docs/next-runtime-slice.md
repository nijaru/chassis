# Current task — map modulation to a control range

[Milestone](roadmap.md#active-milestone--map-modulation-to-a-control-range) · [Triangle sweeps](design/phase.md#triangle-sweeps) · [Live ramps](design/gain.md#live-linear-ramps)

A caller may want the same bipolar modulation source to sweep pan between 0.25 and 0.75 and gain between 1 and 0.5. The mapping should preserve the specified endpoints without coupling the waveform to a particular destination.

1. Provide a standalone allocation-free linear mapping from a bipolar value to two finite endpoints. Support reversed and constant ranges, define invalid input behavior and avoid overflow at extreme endpoints. Compare existing interpolation arithmetic before introducing a new abstraction.
2. Check endpoints, midpoint, symmetry, monotonicity, small offsets, finite extremes and rejection against independent references. Exercise a shared modulation source driving two different ranges across block partitions and check heap behavior.
3. Run focused release and workspace checks. Document how the choice of units affects the sweep and where rounding can hide small changes. Keep smoothing, clipping, routing and parameter metadata outside the mapping.
